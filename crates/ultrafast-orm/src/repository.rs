use std::marker::PhantomData;

use crate::jdbc::{DataAccessError, JdbcTemplate, Row, SqlValue};
use crate::{Entity, RepositorySql};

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
        Ok(Self {
            jdbc,
            sql: RepositorySql::for_entity::<E>()?,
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
