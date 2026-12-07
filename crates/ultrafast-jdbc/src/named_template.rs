//! Spring: `org.springframework.jdbc.core.namedparam.NamedParameterJdbcTemplate`.

use std::sync::Arc;

use ultrafast_tx::DataAccessError;

use crate::datasource::DataSource;
use crate::named::{
    MapSqlParameterSource, build_value_array, parse_sql_statement, substitute_named_parameters,
};
use crate::template::{
    ColumnMap, JdbcTemplate, KeyHolder, Row, RowMapper, SharedJdbc, single_column,
};
use crate::value::{FromSql, SqlValue};

/// Spring: `NamedParameterJdbcTemplate`: `:name` parameters (lists expand for `IN (:ids)`)
/// on top of a [`JdbcTemplate`].
#[derive(Clone, Debug)]
pub struct NamedParameterJdbcTemplate {
    jt: SharedJdbc,
}

impl NamedParameterJdbcTemplate {
    /// Spring: `new NamedParameterJdbcTemplate(dataSource)`.
    pub fn new(ds: DataSource) -> Self {
        NamedParameterJdbcTemplate {
            jt: Arc::new(JdbcTemplate::new(ds)),
        }
    }

    /// Spring: `new NamedParameterJdbcTemplate(classicJdbcTemplate)`.
    pub fn from_jdbc_template(jt: JdbcTemplate) -> Self {
        NamedParameterJdbcTemplate { jt: Arc::new(jt) }
    }

    /// Spring: `getJdbcOperations`.
    pub fn jdbc_operations(&self) -> &JdbcTemplate {
        &self.jt
    }

    /// Spring: `getPreparedStatementCreator` internals: `(?-sql, args)`.
    pub fn prepare(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<(String, Vec<SqlValue>), DataAccessError> {
        let parsed = parse_sql_statement(sql)?;
        let sql_to_use = substitute_named_parameters(&parsed, Some(params));
        let args = build_value_array(&parsed, params)?;
        Ok((sql_to_use, args))
    }

    /// Spring: `query(sql, paramSource, rowMapper)`.
    pub async fn query<T>(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
        mapper: &impl RowMapper<T>,
    ) -> Result<Vec<T>, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.query(&s, mapper, &a).await
    }

    /// Spring: `query(sql, paramSource, RowCallbackHandler)`.
    pub async fn query_each(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
        handler: impl FnMut(&Row<'_>) -> Result<(), DataAccessError>,
    ) -> Result<(), DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.query_each(&s, &a, handler).await
    }

    /// Spring: `queryForObject(sql, paramSource, rowMapper)`.
    pub async fn query_for_object<T>(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
        mapper: &impl RowMapper<T>,
    ) -> Result<T, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.query_for_object(&s, mapper, &a).await
    }

    /// Spring: `queryForObject(sql, paramSource, requiredType)`.
    pub async fn query_for_value<T: FromSql>(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<T, DataAccessError> {
        self.query_for_object(sql, params, &single_column::<T>())
            .await
    }

    /// Spring: `queryForList(sql, paramSource, elementType)`.
    pub async fn query_for_list<T: FromSql>(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<Vec<T>, DataAccessError> {
        self.query(sql, params, &single_column::<T>()).await
    }

    /// Spring: `queryForList(sql, paramSource)`.
    pub async fn query_for_maps(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<Vec<ColumnMap>, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.query_for_maps(&s, &a).await
    }

    /// Spring: `queryForMap(sql, paramSource)`.
    pub async fn query_for_map(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<ColumnMap, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.query_for_map(&s, &a).await
    }

    /// Spring: `update(sql, paramSource)`.
    pub async fn update(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
    ) -> Result<u64, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt.update(&s, &a).await
    }

    /// Spring: `update(sql, paramSource, keyHolder, keyColumnNames)`.
    pub async fn update_with_keys(
        &self,
        sql: &str,
        params: &MapSqlParameterSource,
        key_holder: &mut KeyHolder,
        key_columns: &[&str],
    ) -> Result<u64, DataAccessError> {
        let (s, a) = self.prepare(sql, params)?;
        self.jt
            .update_with_keys(&s, &a, key_columns, key_holder)
            .await
    }

    /// Spring: `batchUpdate(sql, SqlParameterSource[])`.
    pub async fn batch_update(
        &self,
        sql: &str,
        batch: &[MapSqlParameterSource],
    ) -> Result<Vec<u64>, DataAccessError> {
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let parsed = parse_sql_statement(sql)?;
        let sql_to_use = substitute_named_parameters(&parsed, Some(&batch[0]));
        let mut rows = Vec::with_capacity(batch.len());
        for p in batch {
            rows.push(build_value_array(&parsed, p)?);
        }
        self.jt.batch_update(&sql_to_use, &rows).await
    }
}
