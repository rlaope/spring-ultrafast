use std::marker::PhantomData;

use crate::jdbc::{
    DataAccessError, FromSql, JdbcTemplate, MapSqlParameterSource, NamedParameterJdbcTemplate, Row,
    SqlValue,
};
use crate::{Entity, Filter, MappedEntity, Order, Page, Pageable, RepositorySql, dialect::Dialect};

/// Repository over the app's existing `JdbcTemplate`, preserving connection and transaction scope.
/// Rows own their data; bind values are owned for the duration of each asynchronous JDBC call.
pub struct Repository<E> {
    jdbc: JdbcTemplate,
    sql: RepositorySql,
    entity: PhantomData<fn() -> E>,
}

impl<E: Entity> Repository<E> {
    /// Validates entity SQL metadata once when constructing the repository.
    pub fn new(jdbc: JdbcTemplate) -> Result<Self, DataAccessError> {
        let sql = RepositorySql::for_dialect(E::MAPPING, Dialect(jdbc.data_source().driver()))?;
        Ok(Self {
            jdbc,
            sql,
            entity: PhantomData,
        })
    }

    /// Finds a row by primary key; only absence is converted to `None`.
    pub async fn find_by_id(&self, id: impl Into<SqlValue>) -> Result<Option<E>, DataAccessError> {
        match self
            .jdbc
            .query_for_object(&self.sql.find_by_id(), &map::<E>, &[id.into()])
            .await
        {
            Ok(entity) => Ok(Some(entity)),
            Err(DataAccessError::EmptyResult { .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Loads all rows without imposing an order.
    pub async fn find_all(&self) -> Result<Vec<E>, DataAccessError> {
        self.jdbc.query(&self.sql.find_all(), &map::<E>, &[]).await
    }

    /// Deletes one row by primary key and reports whether it was found.
    pub async fn delete(&self, id: impl Into<SqlValue>) -> Result<bool, DataAccessError> {
        self.jdbc
            .update(&self.sql.delete(), &[id.into()])
            .await
            .map(|n| n != 0)
    }

    /// Inserts a new row, returning its supplied or database-generated key.
    pub async fn insert(&self, entity: &E) -> Result<SqlValue, DataAccessError> {
        let mut values = checked_values(entity)?;
        let sql = self.sql.insert();
        if E::MAPPING.generated {
            values.remove(self.sql.id_index());
            if self.sql.dialect.is_mysql() {
                return self
                    .jdbc
                    .insert_mysql_key(&sql, &values)
                    .await
                    .map(SqlValue::I64);
            }
            self.jdbc
                .query_for_object(&sql, &|row: &Row<'_>, _: usize| row.value(0), &values)
                .await
        } else {
            let id = values[self.sql.id_index()].clone();
            if id.is_null() {
                return Err(invalid("an assigned primary key cannot be null"));
            }
            self.jdbc.update(&sql, &values).await?;
            Ok(id)
        }
    }

    /// Updates an existing row, returning whether the key was found.
    pub async fn update(&self, entity: &E) -> Result<bool, DataAccessError> {
        let mut values = checked_values(entity)?;
        let id = values.remove(self.sql.id_index());
        if id.is_null() {
            return Err(invalid("an update requires a primary key"));
        }
        match self.sql.update() {
            Some(sql) => {
                values.push(id);
                self.jdbc.update(&sql, &values).await.map(|n| n != 0)
            }
            None => self.find_by_id(id).await.map(|row| row.is_some()),
        }
    }

    /// Spring Data findAll(Pageable), without an imposed order.
    pub async fn find_all_paged(&self, page: Pageable) -> Result<Page<E>, DataAccessError> {
        self.derived_page(Vec::new(), None, page).await
    }

    /// Spring Data derived multi-row query.
    #[doc(hidden)]
    pub async fn derived_query(
        &self,
        filters: Vec<Filter>,
        order: Option<Order>,
    ) -> Result<Vec<E>, DataAccessError> {
        let (sql, _, args) = self.sql.derived(E::MAPPING, filters, order)?;
        self.jdbc.query(&sql, &map::<E>, &args).await
    }

    /// Spring Data derived zero-or-one-row query; multiple rows are an error.
    #[doc(hidden)]
    pub async fn derived_one(
        &self,
        filters: Vec<Filter>,
        order: Option<Order>,
    ) -> Result<Option<E>, DataAccessError> {
        let (sql, _, args) = self.sql.derived(E::MAPPING, filters, order)?;
        optional(self.jdbc.query_for_object(&sql, &map::<E>, &args).await)
    }

    /// Spring Data derived query with a count when the page cannot determine its total.
    #[doc(hidden)]
    pub async fn derived_page(
        &self,
        filters: Vec<Filter>,
        order: Option<Order>,
        page: Pageable,
    ) -> Result<Page<E>, DataAccessError> {
        let (mut sql, count, args) = self.sql.derived(E::MAPPING, filters, order)?;
        sql.push_str(&self.sql.dialect.page(page.size(), page.offset()));
        let content = self.jdbc.query(&sql, &map::<E>, &args).await?;
        Page::from_content(content, page, self.jdbc.query_for_i64(&count, &args)).await
    }

    /// Spring Data countBy: count matching rows.
    #[doc(hidden)]
    pub async fn derived_count(&self, filters: Vec<Filter>) -> Result<i64, DataAccessError> {
        let (_, count, args) = self.sql.derived(E::MAPPING, filters, None)?;
        self.jdbc.query_for_i64(&count, &args).await
    }

    /// Spring Data existsBy: stop as soon as a matching row exists.
    #[doc(hidden)]
    pub async fn derived_exists(&self, filters: Vec<Filter>) -> Result<bool, DataAccessError> {
        let (sql, _, args) = self.sql.derived(E::MAPPING, filters, None)?;
        self.jdbc
            .query_for_value(&format!("SELECT EXISTS ({sql})"), &args)
            .await
    }

    /// Spring JPA relationship loading over a validated column and bound key list.
    #[doc(hidden)]
    pub async fn related<K: Clone + Into<SqlValue> + Sync>(
        &self,
        foreign: &str,
        keys: &[K],
        order: Option<&str>,
    ) -> Result<Vec<E>, DataAccessError> {
        let columns = E::MAPPING.columns;
        if !columns.contains(&foreign) || order.is_some_and(|col| !columns.contains(&col)) {
            return Err(invalid(
                "relationship requires mapped foreign-key and order columns",
            ));
        }
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let foreign = self.sql.identifier(foreign);
        let mut sql = format!("{} WHERE {foreign} IN (:keys)", self.sql.find_all());
        if let Some(col) = order {
            sql.push_str(&format!(" ORDER BY {}", self.sql.identifier(col)));
        }
        let params = MapSqlParameterSource::new().add_list("keys", keys.iter().cloned());
        self.named_query(&sql, &params).await
    }

    fn named(&self) -> NamedParameterJdbcTemplate {
        NamedParameterJdbcTemplate::from_jdbc_template(self.jdbc.clone())
    }

    /// Spring Data @Query: map a SQL result using named parameter bindings.
    pub async fn named_query(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<Vec<E>, DataAccessError> {
        self.named().query(sql, params, &map::<E>).await
    }

    /// Spring Data @Query: map a single row or absence from named SQL.
    pub async fn named_one(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<Option<E>, DataAccessError> {
        optional(self.named().query_for_object(sql, params, &map::<E>).await)
    }

    /// Spring Data @Query: require exactly one mapped row from named SQL.
    pub async fn named_required(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<E, DataAccessError> {
        self.named().query_for_object(sql, params, &map::<E>).await
    }

    /// Spring Data @Modifying @Query: execute SQL with named bindings.
    pub async fn named_update(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<u64, DataAccessError> {
        self.named().update(sql, params).await
    }

    /// Spring Data @Query: read a scalar SQL result using named bindings.
    pub async fn named_value<T: FromSql>(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<T, DataAccessError> {
        self.named().query_for_value(sql, params).await
    }
}

impl<E: MappedEntity> Repository<E> {
    /// Spring Data findAllById: load multiple keys with one statement (empty inputs issue no SQL).
    pub async fn find_ids(&self, keys: &[E::Id]) -> Result<Vec<E>, DataAccessError> {
        self.related(E::MAPPING.id, keys, None).await
    }

    /// Spring Data save: assign returned keys on insert and explicitly update existing rows.
    /// Assigned-key saves conflict only on the mapped primary key; generated keys must
    /// already exist on update.
    pub async fn save(&self, entity: &mut E) -> Result<(), DataAccessError> {
        if !E::MAPPING.generated {
            if entity.key().is_none() {
                return Err(invalid("an assigned primary key cannot be null"));
            }
            if self.sql.dialect.is_mysql() {
                // ON DUPLICATE KEY UPDATE can overwrite an unrelated row on a secondary
                // UNIQUE conflict. Try the insert, then update only the requested ID.
                return match self.insert(entity).await {
                    Ok(_) => Ok(()),
                    Err(error @ DataAccessError::DuplicateKey(_)) => {
                        if self.update(entity).await? {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    }
                    Err(error) => Err(error),
                };
            }
            return self
                .jdbc
                .update(&self.sql.upsert(), &checked_values(entity)?)
                .await
                .map(|_| ());
        }
        if entity.key().is_none() {
            entity.set_id(E::Id::from_sql(self.insert(entity).await?)?);
        } else if !self.update(entity).await? {
            return Err(DataAccessError::EmptyResult { expected: 1 });
        }
        Ok(())
    }
}

fn optional<T>(result: Result<T, DataAccessError>) -> Result<Option<T>, DataAccessError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(DataAccessError::EmptyResult { .. }) => Ok(None),
        Err(err) => Err(err),
    }
}

fn checked_values<E: Entity>(entity: &E) -> Result<Vec<SqlValue>, DataAccessError> {
    let values = entity.values();
    if values.len() != E::MAPPING.columns.len() {
        return Err(invalid(
            "entity value count does not match its column mapping",
        ));
    }
    Ok(values)
}

fn invalid(message: &str) -> DataAccessError {
    DataAccessError::InvalidDataAccessApiUsage(message.into())
}

fn map<E: Entity>(row: &Row<'_>, _: usize) -> Result<E, DataAccessError> {
    E::from_row(row)
}
