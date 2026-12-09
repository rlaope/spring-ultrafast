//! Transaction-owned identity and dirty checking for generated, single-table entities.

use std::{
    collections::HashMap,
    fmt,
    future::Future,
    hash::Hash,
    pin::Pin,
    sync::{Arc, Mutex},
};

use ultrafast_tx::{TransactionError, TransactionTemplate, TxError, sync};

use crate::{
    MappedEntity, Repository, RepositorySql,
    jdbc::{
        ConnectionHolder, DataAccessError, DataSource, DataSourceTransactionManager, FromSql,
        JdbcTemplate, SqlValue,
    },
};

/// Generated entity hooks for a single-table persistence context. Versioned entities
/// supply a mapped integer version column and a setter for the in-memory version.
pub trait ContextEntity: MappedEntity {
    const VERSION_COLUMN: Option<&'static str> = None;
    fn assign_version(&mut self, _value: &SqlValue) -> Result<(), DataAccessError> {
        Err(DataAccessError::InvalidDataAccessApiUsage(
            "a versioned entity must assign its version".into(),
        ))
    }
}

#[derive(Debug)]
pub enum ContextError {
    DataAccess(DataAccessError),
    Transaction(TransactionError),
    OptimisticLock { table: &'static str, key: SqlValue },
    RollbackOnly,
}

impl fmt::Display for ContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataAccess(error) => error.fmt(f),
            Self::Transaction(error) => error.fmt(f),
            Self::OptimisticLock { table, key } => write!(
                f,
                "OptimisticLockException: stale version for {table} primary key {key:?}"
            ),
            Self::RollbackOnly => {
                f.write_str("persistence transaction is rollback-only after failed flush")
            }
        }
    }
}
impl std::error::Error for ContextError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DataAccess(error) => Some(error),
            Self::Transaction(error) => Some(error),
            _ => None,
        }
    }
}
impl From<DataAccessError> for ContextError {
    fn from(error: DataAccessError) -> Self {
        Self::DataAccess(error)
    }
}
fn invalid(detail: &str) -> ContextError {
    DataAccessError::InvalidDataAccessApiUsage(detail.into()).into()
}

/// An identity-preserving object handle. Once the transaction returns, the handle
/// is detached: changing it no longer affects the database.
#[derive(Debug)]
pub struct Managed<E>(Arc<Mutex<E>>);

impl<E> Clone for Managed<E> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}
impl<E> Managed<E> {
    fn new(entity: E) -> Self {
        Self(Arc::new(Mutex::new(entity)))
    }

    pub fn same_instance(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn read<T>(&self, f: impl FnOnce(&E) -> T) -> Result<T, ContextError> {
        let entity = self
            .0
            .lock()
            .map_err(|_| invalid("managed entity lock poisoned"))?;
        Ok(f(&entity))
    }
    pub fn mutate<T>(&self, f: impl FnOnce(&mut E) -> T) -> Result<T, ContextError> {
        let mut entity = self
            .0
            .lock()
            .map_err(|_| invalid("managed entity lock poisoned"))?;
        Ok(f(&mut entity))
    }
}

struct Entry<E: MappedEntity> {
    id: E::Id,
    object: Managed<E>,
    /// `None` represents a queued insert.
    snapshot: Option<Vec<SqlValue>>,
    removed: bool,
}

/// Callback future that borrows the persistence context for the transaction.
pub type ContextFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ContextError>> + Send + 'a>>;

/// A single-entity unit of work that owns a local transaction. JDBC statements
/// run on the same connection as the context's loads and flushes. The context
/// itself cannot escape the callback; only detached object handles can.
///
/// An EntityManager is not thread safe. Do not send its handles to other tasks
/// for mutation while the context is active. Explicit flushes and the final
/// commit flush provide no automatic query-space or relationship flushes.
pub struct PersistenceContext<E: MappedEntity> {
    jdbc: JdbcTemplate,
    connection: Arc<ConnectionHolder>,
    repository: Repository<E>,
    sql: RepositorySql,
    version: Option<(&'static str, usize)>,
    entries: Vec<Entry<E>>,
    identity: HashMap<E::Id, usize>,
    deletes: Vec<usize>,
    failed: bool,
}

impl<E> PersistenceContext<E>
where
    E: ContextEntity + Send + Sync,
    E::Id: Eq + Hash,
{
    /// Run a new local transaction and flush before commit. Joining an existing
    /// transaction must use its existing context, not create another identity map.
    pub async fn transaction<T>(
        data_source: &DataSource,
        callback: impl for<'a> FnOnce(&'a mut Self) -> ContextFuture<'a, T>,
    ) -> Result<T, ContextError> {
        if sync::has_resource(data_source.resource_key()) {
            return Err(invalid(
                "persistence context cannot start inside an active transaction on the same DataSource",
            ));
        }
        let jdbc = JdbcTemplate::new(data_source.clone());
        let sql =
            RepositorySql::for_dialect(E::MAPPING, crate::dialect::Dialect(data_source.driver()))?;
        let version = E::VERSION_COLUMN
            .map(|column| {
                E::MAPPING
                    .columns
                    .iter()
                    .position(|&c| c == column)
                    .filter(|&idx| idx != sql.id_index())
                    .map(|idx| (column, idx))
                    .ok_or_else(|| invalid("version must be a mapped non-key column"))
            })
            .transpose()?;
        let repository = Repository::new(jdbc.clone())?;
        let manager = TransactionTemplate::new(Arc::new(DataSourceTransactionManager::new(
            data_source.clone(),
        )));
        manager
            .execute(move |status| async move {
                let connection =
                    sync::get_resource_as::<ConnectionHolder>(data_source.resource_key())
                        .filter(|holder| holder.is_transaction_active())
                        .ok_or_else(|| {
                            invalid("persistence context requires an active local transaction")
                        })?;
                let mut context = Self {
                    jdbc,
                    connection,
                    repository,
                    sql,
                    version,
                    entries: Vec::new(),
                    identity: HashMap::new(),
                    deletes: Vec::new(),
                    failed: false,
                };
                let result = callback(&mut context).await?;
                if context.failed {
                    return Err(ContextError::RollbackOnly);
                }
                if !status.is_rollback_only() {
                    context.flush().await?;
                }
                Ok(result)
            })
            .await
            .map_err(|error| match error {
                TxError::Application(error) => error,
                TxError::Transaction(error) => ContextError::Transaction(error),
            })
    }

    fn ensure_active(&self) -> Result<(), ContextError> {
        if self.failed {
            return Err(ContextError::RollbackOnly);
        }
        let active =
            sync::get_resource_as::<ConnectionHolder>(self.jdbc.data_source().resource_key());
        if !active.is_some_and(|active| {
            Arc::ptr_eq(&active, &self.connection) && active.is_transaction_active()
        }) {
            return Err(invalid(
                "persistence context accessed outside its transaction",
            ));
        }
        Ok(())
    }

    fn add(&mut self, id: E::Id, entity: E, snapshot: Option<Vec<SqlValue>>) -> Managed<E> {
        let object = Managed::new(entity);
        self.identity.insert(id.clone(), self.entries.len());
        self.entries.push(Entry {
            id,
            object: object.clone(),
            snapshot,
            removed: false,
        });
        object
    }

    /// Loads by primary key or returns the existing managed instance, including its
    /// unflushed changes. A scheduled removal is invisible through this context.
    pub async fn find(&mut self, id: E::Id) -> Result<Option<Managed<E>>, ContextError> {
        self.ensure_active()?;
        if let Some(&index) = self.identity.get(&id) {
            let entry = &self.entries[index];
            return Ok((!entry.removed).then(|| entry.object.clone()));
        }
        let Some(entity) = self.repository.find_by_id(id.clone()).await? else {
            return Ok(None);
        };
        let snapshot = self.entity_values(&entity, &id)?;
        Ok(Some(self.add(id, entity, Some(snapshot))))
    }

    /// Queue a new row with an assigned identity. Database-generated identities
    /// are obtained immediately, as Hibernate's IDENTITY strategy does in a transaction.
    pub async fn persist(&mut self, mut entity: E) -> Result<Managed<E>, ContextError> {
        self.ensure_active()?;
        if E::MAPPING.generated {
            if entity.key().is_some() {
                return Err(invalid(
                    "persist cannot merge an entity with an assigned generated key",
                ));
            }
            let result = async {
                let id = E::Id::from_sql(self.repository.insert(&entity).await?)?;
                entity.set_id(id.clone());
                let snapshot = self.entity_values(&entity, &id)?;
                Ok(self.add(id, entity, Some(snapshot)))
            }
            .await;
            self.failed |= result.is_err();
            result
        } else {
            let id = entity
                .key()
                .ok_or_else(|| invalid("persist requires an assigned primary key"))?;
            if self.identity.contains_key(&id) {
                return Err(invalid(
                    "another instance with this primary key is already managed",
                ));
            }
            self.entity_values(&entity, &id)?;
            Ok(self.add(id, entity, None))
        }
    }

    pub async fn remove(&mut self, id: E::Id) -> Result<(), ContextError> {
        if self.find(id.clone()).await?.is_some() {
            let index = self.identity[&id];
            let entry = &mut self.entries[index];
            if entry.snapshot.is_none() {
                return Err(invalid("remove of a pending insert before the first flush"));
            }
            entry.removed = true;
            self.deletes.push(index);
        }
        Ok(())
    }

    /// Insert, update, then delete. On any error this unit of work cannot commit,
    /// including when the caller catches the flush error and returns success.
    pub async fn flush(&mut self) -> Result<(), ContextError> {
        self.ensure_active()?;
        let result = self.flush_inner().await;
        self.failed |= result.is_err();
        result
    }

    fn entity_values(&self, entity: &E, id: &E::Id) -> Result<Vec<SqlValue>, ContextError> {
        let values = entity.values();
        if values.len() != E::MAPPING.columns.len() {
            return Err(invalid("mapped values do not match columns"));
        }
        if entity.key().as_ref() != Some(id) || values[self.sql.id_index()] != id.clone().into() {
            return Err(invalid("primary key changed while the entity was managed"));
        }
        if let Some((_, index)) = self.version
            && !matches!(
                &values[index],
                SqlValue::I16(_) | SqlValue::I32(_) | SqlValue::I64(_)
            )
        {
            return Err(invalid("version must be a non-null integer"));
        }
        Ok(values)
    }

    async fn flush_inner(&mut self) -> Result<(), ContextError> {
        let insert = self.sql.insert();
        for index in 0..self.entries.len() {
            let entry = &self.entries[index];
            if entry.snapshot.is_some() {
                continue;
            }
            let values = entry.object.read(|e| self.entity_values(e, &entry.id))??;
            let inserted = self.jdbc.update(&insert, &values).await?;
            if inserted != 1 {
                return Err(DataAccessError::IncorrectResultSize {
                    expected: 1,
                    actual: usize::try_from(inserted).ok(),
                }
                .into());
            }
            self.entries[index].snapshot = Some(values);
        }
        if let Some(mut update) = self.sql.update() {
            if let Some((version, _)) = self.version {
                update.push_str(&format!(" AND {} = ?", self.sql.identifier(version)));
            }
            for index in 0..self.entries.len() {
                let entry = &self.entries[index];
                if entry.removed {
                    continue;
                }
                let before = entry
                    .snapshot
                    .as_ref()
                    .expect("insert phase sets every snapshot");
                let mut values = entry.object.read(|e| self.entity_values(e, &entry.id))??;
                if values
                    .iter()
                    .zip(before)
                    .all(|(now, then)| same_value(now, then))
                {
                    continue;
                }
                let next = self
                    .version
                    .map(|(_, v)| {
                        if values[v] != before[v] {
                            return Err(invalid("version changed while the entity was managed"));
                        }
                        next_version(&before[v]).map(|next| (v, next))
                    })
                    .transpose()?;
                if let Some((v, next)) = &next {
                    values[*v] = next.clone();
                }
                let mut args = values.clone();
                let id = args.remove(self.sql.id_index());
                args.push(id.clone());
                if let Some((_, v)) = self.version {
                    args.push(before[v].clone());
                }
                self.require_one(self.jdbc.update(&update, &args).await?, id)?;
                if let Some((_, next)) = next {
                    entry
                        .object
                        .mutate(|entity| entity.assign_version(&next))??;
                }
                self.entries[index].snapshot = Some(values);
            }
        } else {
            // An entity mapped to its ID alone still may not change identity.
            for entry in &self.entries {
                entry.object.read(|e| self.entity_values(e, &entry.id))??;
            }
        }
        let mut delete = self.sql.delete();
        if let Some((version, _)) = self.version {
            delete.push_str(&format!(" AND {} = ?", self.sql.identifier(version)));
        }
        for &index in &self.deletes {
            let entry = &self.entries[index];
            let id: SqlValue = entry.id.clone().into();
            let mut args = vec![id.clone()];
            if let Some((_, v)) = self.version {
                args.push(entry.snapshot.as_ref().expect("remove requires snapshot")[v].clone());
            }
            self.require_one(self.jdbc.update(&delete, &args).await?, id)?;
        }
        if !self.deletes.is_empty() {
            self.entries.retain(|entry| !entry.removed);
            self.identity.clear();
            self.identity.extend(
                self.entries
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| (entry.id.clone(), index)),
            );
            self.deletes.clear();
        }
        Ok(())
    }

    fn require_one(&self, count: u64, id: SqlValue) -> Result<(), ContextError> {
        match count {
            1 => Ok(()),
            0 if self.version.is_some() => Err(ContextError::OptimisticLock {
                table: E::MAPPING.table,
                key: id,
            }),
            _ => Err(DataAccessError::IncorrectResultSize {
                expected: 1,
                actual: usize::try_from(count).ok(),
            }
            .into()),
        }
    }
}

fn next_version(version: &SqlValue) -> Result<SqlValue, ContextError> {
    let value = match version {
        SqlValue::I16(n) => n.checked_add(1).map(SqlValue::I16),
        SqlValue::I32(n) => n.checked_add(1).map(SqlValue::I32),
        SqlValue::I64(n) => n.checked_add(1).map(SqlValue::I64),
        _ => None,
    };
    value.ok_or_else(|| invalid("integer version overflow or invalid type"))
}

fn same_value(lhs: &SqlValue, rhs: &SqlValue) -> bool {
    match (lhs, rhs) {
        (SqlValue::F32(a), SqlValue::F32(b)) => {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }
        (SqlValue::F64(a), SqlValue::F64(b)) => {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }
        _ => lhs == rhs,
    }
}
