//! `DataSource`, the transaction-bound `ConnectionHolder` and `DataSourceTransactionManager`.
//!
//! Spring: `javax.sql.DataSource`, `org.springframework.jdbc.datasource.ConnectionHolder`,
//! `DataSourceUtils` and `DataSourceTransactionManager`.

use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool};
use ultrafast_context::core::env::StandardEnvironment;
use ultrafast_tx::sync::{self, ResourceKey};
use ultrafast_tx::{
    BoxFuture, DataAccessError, Isolation, ManagerFlags, ManagerSettings, Savepoint,
    SuspendedObject, TransactionDefinition, TransactionError, TransactionManagerSpi,
    TransactionObject, TransactionStatus, TxObject,
};

use crate::{
    DatabaseDriver, DatabaseUrl,
    backend::{Connection, Pool},
    h2::H2DataSource,
    mysql::MySqlDataSource,
    translate::translate_sqlx,
};

struct Inner {
    pool: Pool,
}

/// Spring: `javax.sql.DataSource` (here a PostgreSQL connection pool).
///
/// Cheap to clone; clones share the pool and the transaction-binding key.
#[derive(Clone)]
pub struct DataSource {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for DataSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataSource")
            .field("driver", &self.driver())
            .finish()
    }
}

/// Default URL when nothing is configured (spec 0.2 local PostgreSQL).
pub const DEFAULT_URL: &str = "postgres://ultrafast:ultrafast@localhost:5432/ultrafast";

impl DataSource {
    /// Wraps an existing pool.
    pub fn from_pool(pool: PgPool) -> Self {
        Self::from_backend(Pool::Postgres(pool))
    }

    pub fn from_mysql(source: MySqlDataSource) -> Self {
        Self::from_backend(Pool::MySql(source.pool().clone(), source.driver()))
    }

    pub fn from_h2(source: H2DataSource) -> Self {
        Self::from_backend(Pool::H2(source))
    }

    fn from_backend(pool: Pool) -> Self {
        Self {
            inner: Arc::new(Inner { pool }),
        }
    }

    pub fn driver(&self) -> DatabaseDriver {
        self.inner.pool.driver()
    }

    pub fn h2(&self) -> Option<&H2DataSource> {
        match &self.inner.pool {
            Pool::H2(source) => Some(source),
            _ => None,
        }
    }

    /// Connects eagerly (Spring: `DriverManagerDataSource` + a pool).
    pub async fn connect(url: &str) -> Result<Self, DataAccessError> {
        let url = url.parse::<DatabaseUrl>()?;
        match url.driver() {
            DatabaseDriver::PostgreSql => {
                let pool = PgPoolOptions::new()
                    .connect_with(url.postgres_options()?)
                    .await
                    .map_err(|e| translate_sqlx("Connect", None, &e))?;
                Ok(Self::from_pool(pool))
            }
            DatabaseDriver::MySql | DatabaseDriver::MariaDb => {
                MySqlDataSource::connect(&url, None, None, 10)
                    .await
                    .map(Self::from_mysql)
            }
            DatabaseDriver::H2 => H2DataSource::connect(&url).await.map(Self::from_h2),
        }
    }

    /// Builds a lazily connecting pool from the Environment (Spring Boot
    /// `DataSourceProperties`): `spring.datasource.url` (alias `ultrafast.datasource.url`,
    /// then `DATABASE_URL`, then [`DEFAULT_URL`]), `spring.datasource.username` /
    /// `password`, and `spring.datasource.hikari.maximum-pool-size` (alias
    /// `ultrafast.datasource.max-pool-size`, default 10).
    ///
    /// Must be called inside a tokio runtime (the pool spawns its maintenance task).
    pub fn from_environment(env: &StandardEnvironment) -> Result<Self, DataAccessError> {
        let get = |keys: &[&str]| -> Result<Option<String>, DataAccessError> {
            for k in keys {
                let v = env
                    .get_property(k)
                    .map_err(|e| DataAccessError::InvalidDataAccessResourceUsage(e.to_string()))?;
                if let Some(v) = v.filter(|v| !v.is_empty()) {
                    return Ok(Some(v));
                }
            }
            Ok(None)
        };
        let url = get(&["spring.datasource.url", "ultrafast.datasource.url"])?
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .unwrap_or_else(|| DEFAULT_URL.to_string());
        let mut opts = url.parse::<DatabaseUrl>()?.postgres_options()?;
        if let Some(u) = get(&[
            "spring.datasource.username",
            "ultrafast.datasource.username",
        ])? {
            opts = opts.username(&u);
        }
        if let Some(p) = get(&[
            "spring.datasource.password",
            "ultrafast.datasource.password",
        ])? {
            opts = opts.password(&p);
        }
        let max = get(&[
            "spring.datasource.hikari.maximum-pool-size",
            "ultrafast.datasource.max-pool-size",
        ])?
        .map(|v| {
            v.trim().parse::<u32>().map_err(|_| {
                DataAccessError::InvalidDataAccessResourceUsage(format!(
                    "Invalid maximum pool size '{v}'"
                ))
            })
        })
        .transpose()?
        .unwrap_or(10);
        let pool = PgPoolOptions::new()
            .max_connections(max)
            .acquire_timeout(Duration::from_secs(30))
            .connect_lazy_with(opts);
        Ok(Self::from_pool(pool))
    }

    /// The underlying PostgreSQL pool. Prefer [`Self::postgres_pool`] for a dynamic driver.
    /// Panics for a data source not backed by PostgreSQL.
    pub fn pool(&self) -> &PgPool {
        self.postgres_pool()
            .expect("DataSource::pool requires PostgreSQL")
    }

    pub fn postgres_pool(&self) -> Option<&PgPool> {
        match &self.inner.pool {
            Pool::Postgres(pool) => Some(pool),
            _ => None,
        }
    }

    /// The key under which a transaction binds this data source's connection.
    pub fn resource_key(&self) -> ResourceKey {
        ResourceKey::of_arc(&self.inner)
    }

    /// Spring: `DataSourceUtils.getConnection` + statement execution + `releaseConnection`:
    /// runs `f` on the transaction-bound connection if there is one, otherwise on a pooled
    /// connection that is returned right after.
    pub async fn with_connection<R>(
        &self,
        task: &str,
        sql: Option<&str>,
        f: impl for<'c> FnOnce(&'c mut PgConnection) -> BoxFuture<'c, Result<R, sqlx::Error>>,
    ) -> Result<R, DataAccessError> {
        self.with_backend_connection(task, sql, move |connection| match connection {
            Connection::Postgres(c) => f(c),
            _ => Box::pin(async {
                Err(sqlx::Error::Protocol(
                    "Expected PostgreSQL connection".into(),
                ))
            }),
        })
        .await
    }

    pub(crate) async fn with_backend_connection<R>(
        &self,
        task: &str,
        sql: Option<&str>,
        f: impl for<'c> FnOnce(&'c mut Connection) -> BoxFuture<'c, Result<R, sqlx::Error>>,
    ) -> Result<R, DataAccessError> {
        if let Some(holder) = sync::get_resource_as::<ConnectionHolder>(self.resource_key()) {
            let deadline = holder.deadline();
            let mut guard = holder.conn.lock().await;
            let conn = guard.as_mut().ok_or_else(|| {
                DataAccessError::CannotGetJdbcConnection("Connection already released".into())
            })?;
            let fut = f(conn);
            let r = match deadline {
                Some(d) => {
                    let left = d.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(DataAccessError::Uncategorized {
                            message: "TransactionTimedOutException: Transaction timed out".into(),
                            source: None,
                        });
                    }
                    match tokio::time::timeout(left, fut).await {
                        Ok(r) => r,
                        Err(_) => {
                            return Err(DataAccessError::QueryTimeout(format!(
                                "{task}; transaction deadline reached"
                            )));
                        }
                    }
                }
                None => fut.await,
            };
            return r.map_err(|e| translate_sqlx(task, sql, &e));
        }
        let mut conn = self.inner.pool.acquire().await.map_err(|e| {
            DataAccessError::CannotGetJdbcConnection(format!(
                "Failed to obtain JDBC Connection: {e}"
            ))
        })?;
        f(&mut conn)
            .await
            .map_err(|e| translate_sqlx(task, sql, &e))
    }
}

/// Spring: `org.springframework.jdbc.datasource.ConnectionHolder`: the connection a
/// transaction is bound to.
pub struct ConnectionHolder {
    conn: tokio::sync::Mutex<Option<Connection>>,
    rollback_only: AtomicBool,
    transaction_active: AtomicBool,
    savepoint_counter: AtomicUsize,
    deadline: Mutex<Option<Instant>>,
}

impl ConnectionHolder {
    fn new(conn: Connection) -> Self {
        ConnectionHolder {
            conn: tokio::sync::Mutex::new(Some(conn)),
            rollback_only: AtomicBool::new(false),
            transaction_active: AtomicBool::new(false),
            savepoint_counter: AtomicUsize::new(0),
            deadline: Mutex::new(None),
        }
    }

    /// Spring: `ResourceHolderSupport#isRollbackOnly`.
    pub fn is_rollback_only(&self) -> bool {
        self.rollback_only.load(Ordering::SeqCst)
    }

    /// Spring: `isTransactionActive`.
    pub fn is_transaction_active(&self) -> bool {
        self.transaction_active.load(Ordering::SeqCst)
    }

    fn deadline(&self) -> Option<Instant> {
        *self.deadline.lock().unwrap_or_else(|p| p.into_inner())
    }

    async fn finish(&self, commit: bool) -> Result<(), sqlx::Error> {
        let mut g = self.conn.lock().await;
        g.as_mut()
            .ok_or(sqlx::Error::PoolClosed)?
            .finish(commit)
            .await?;
        self.transaction_active.store(false, Ordering::SeqCst);
        Ok(())
    }

    async fn exec(&self, sql: &str) -> Result<(), sqlx::Error> {
        let mut g = self.conn.lock().await;
        let c = g.as_mut().ok_or(sqlx::Error::PoolClosed)?;
        c.execute(sql).await.map(|_| ())
    }
}

impl Drop for ConnectionHolder {
    fn drop(&mut self) {
        // A connection that is still inside a transaction must never be reused.
        if self.transaction_active.load(Ordering::SeqCst)
            && let Some(c) = self.conn.get_mut().as_mut()
        {
            c.discard_transaction();
        }
    }
}

/// Spring: `DataSourceTransactionManager.DataSourceTransactionObject`.
pub struct DataSourceTransactionObject {
    holder: Mutex<Option<Arc<ConnectionHolder>>>,
    new_holder: AtomicBool,
}

impl DataSourceTransactionObject {
    fn holder(&self) -> Option<Arc<ConnectionHolder>> {
        self.holder
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl TransactionObject for DataSourceTransactionObject {
    fn is_rollback_only(&self) -> bool {
        self.holder().is_some_and(|h| h.is_rollback_only())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn txo(tx: &TxObject) -> &DataSourceTransactionObject {
    tx.as_any()
        .downcast_ref::<DataSourceTransactionObject>()
        .expect("transaction object created by DataSourceTransactionManager")
}

fn status_holder(status: &TransactionStatus) -> Result<Arc<ConnectionHolder>, TransactionError> {
    status
        .transaction_as::<DataSourceTransactionObject>()
        .and_then(|t| t.holder())
        .ok_or_else(|| TransactionError::IllegalTransactionState("No ConnectionHolder".into()))
}

/// Spring: `org.springframework.jdbc.datasource.DataSourceTransactionManager`.
///
/// Nested transactions use savepoints and are allowed by default, like Spring's.
pub struct DataSourceTransactionManager {
    ds: DataSource,
    settings: ManagerSettings,
}

impl DataSourceTransactionManager {
    /// Spring: `new DataSourceTransactionManager(dataSource)`.
    pub fn new(ds: DataSource) -> Self {
        DataSourceTransactionManager {
            ds,
            settings: ManagerSettings::with_flags(ManagerFlags {
                nested_transaction_allowed: true,
                ..Default::default()
            }),
        }
    }

    /// Spring: `getDataSource`.
    pub fn data_source(&self) -> &DataSource {
        &self.ds
    }

    /// Spring: `setNestedTransactionAllowed`, `setValidateExistingTransaction`, ... .
    pub fn settings_mut(&self) -> &ManagerSettings {
        &self.settings
    }
}

impl TransactionManagerSpi for DataSourceTransactionManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }

    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        let holder = sync::get_resource_as::<ConnectionHolder>(self.ds.resource_key());
        Ok(Arc::new(DataSourceTransactionObject {
            holder: Mutex::new(holder),
            new_holder: AtomicBool::new(false),
        }))
    }

    fn is_existing_transaction(&self, tx: &TxObject) -> bool {
        txo(tx).holder().is_some_and(|h| h.is_transaction_active())
    }

    fn do_begin<'a>(
        &'a self,
        tx: &'a TxObject,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let t = txo(tx);
            let conn = self.ds.inner.pool.acquire().await.map_err(|e| {
                TransactionError::cannot_create("Could not open JDBC Connection for transaction", e)
            })?;
            let mut holder = ConnectionHolder::new(conn);
            // Arm cleanup before the first command, including a partially applied MySQL SET.
            holder.transaction_active.store(true, Ordering::SeqCst);
            holder
                .conn
                .get_mut()
                .as_mut()
                .ok_or(sqlx::Error::PoolClosed)
                .map_err(|e| TransactionError::cannot_create("Missing JDBC Connection", e))?
                .begin(def)
                .await
                .map_err(|e| {
                    TransactionError::cannot_create("Could not begin JDBC transaction", e)
                })?;
            let holder = Arc::new(holder);
            if def.timeout > 0 {
                *holder.deadline.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(Instant::now() + Duration::from_secs(def.timeout as u64));
            }
            sync::bind_resource(self.ds.resource_key(), holder.clone())?;
            *t.holder.lock().unwrap_or_else(|p| p.into_inner()) = Some(holder);
            t.new_holder.store(true, Ordering::SeqCst);
            Ok(())
        })
    }

    fn do_suspend(&self, tx: &TxObject) -> Result<SuspendedObject, TransactionError> {
        *txo(tx).holder.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let r = sync::unbind_resource(self.ds.resource_key())?;
        Ok(Box::new(r))
    }

    fn do_resume(
        &self,
        _tx: Option<&TxObject>,
        s: SuspendedObject,
    ) -> Result<(), TransactionError> {
        let r = s
            .downcast::<sync::Resource>()
            .map_err(|_| TransactionError::IllegalState("Unexpected suspended resource".into()))?;
        sync::bind_resource(self.ds.resource_key(), *r)
    }

    fn do_commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            h.finish(true)
                .await
                .map_err(|e| TransactionError::system("Could not commit JDBC transaction", e))
        })
    }

    fn do_rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            h.finish(false)
                .await
                .map_err(|e| TransactionError::system("Could not roll back JDBC transaction", e))
        })
    }

    fn do_set_rollback_only(&self, status: &TransactionStatus) -> Result<(), TransactionError> {
        status_holder(status)?
            .rollback_only
            .store(true, Ordering::SeqCst);
        Ok(())
    }

    fn do_cleanup_after_completion(&self, tx: &TxObject) {
        let t = txo(tx);
        if t.new_holder.load(Ordering::SeqCst) {
            let _ = sync::unbind_resource_if_possible(self.ds.resource_key());
        }
        if let Some(h) = t.holder.lock().unwrap_or_else(|p| p.into_inner()).take() {
            // Spring: DataSourceUtils.releaseConnection. A connection still inside a
            // transaction (cancelled scope, failed commit) is closed instead of reused.
            if let Ok(mut g) = h.conn.try_lock()
                && let Some(mut c) = g.take()
            {
                if h.is_transaction_active() {
                    c.discard_transaction();
                }
                drop(c);
            }
        }
    }

    fn create_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<Savepoint, TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let n = h.savepoint_counter.fetch_add(1, Ordering::SeqCst) + 1;
            let name = format!("SAVEPOINT_{n}");
            h.exec(&format!("SAVEPOINT {name}")).await.map_err(|e| {
                TransactionError::cannot_create("Could not create JDBC savepoint", e)
            })?;
            Ok(Box::new(name) as Savepoint)
        })
    }

    fn rollback_to_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
        savepoint: &'a Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let name = savepoint
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            h.exec(&format!("ROLLBACK TO SAVEPOINT {name}"))
                .await
                .map_err(|e| {
                    TransactionError::system("Could not roll back to JDBC savepoint", e)
                })?;
            // Spring: conHolder.resetRollbackOnly().
            h.rollback_only.store(false, Ordering::SeqCst);
            Ok(())
        })
    }

    fn release_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
        savepoint: Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let name = savepoint
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            // Spring ignores release failures (some drivers do not support it).
            let _ = h.exec(&format!("RELEASE SAVEPOINT {name}")).await;
            Ok(())
        })
    }
}

/// The isolation level PostgreSQL reports for the current transaction (for tests and
/// diagnostics).
pub fn isolation_from_pg(name: &str) -> Isolation {
    match name.to_ascii_lowercase().as_str() {
        "read uncommitted" => Isolation::ReadUncommitted,
        "read committed" => Isolation::ReadCommitted,
        "repeatable read" => Isolation::RepeatableRead,
        "serializable" => Isolation::Serializable,
        _ => Isolation::Default,
    }
}
