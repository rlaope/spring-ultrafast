//! `JdbcTemplate`, `RowMapper`, `KeyHolder` and friends.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures_util::{StreamExt, TryStreamExt};
use sqlx::mysql::{MySqlArguments, MySqlRow};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::sqlite::{SqliteArguments, SqliteRow};
use sqlx::{Arguments, Column, Executor, Row as _, TypeInfo, ValueRef};
use ultrafast_tx::{DataAccessError, DataAccessUtils};

use crate::named::to_postgres_placeholders;
use crate::value::{FromSql, SqlValue};
use crate::{
    DatabaseDriver,
    backend::Connection,
    datasource::DataSource,
    mysql::{mysql_arguments, mysql_value},
};

/// A result row (Spring: the `ResultSet` positioned on one row).
pub struct Row<'r> {
    row: RowRef<'r>,
}

#[derive(Clone, Copy)]
enum RowRef<'r> {
    Pg(&'r PgRow),
    MySql(&'r MySqlRow),
    H2(&'r SqliteRow),
}

enum BackendRow {
    Pg(PgRow),
    MySql(MySqlRow),
    H2(SqliteRow),
}

impl BackendRow {
    fn as_row(&self) -> Row<'_> {
        Row {
            row: match self {
                Self::Pg(row) => RowRef::Pg(row),
                Self::MySql(row) => RowRef::MySql(row),
                Self::H2(row) => RowRef::H2(row),
            },
        }
    }
}

impl<'r> Row<'r> {
    /// Wraps an sqlx row.
    pub fn new(row: &'r PgRow) -> Self {
        Row {
            row: RowRef::Pg(row),
        }
    }

    /// The underlying PostgreSQL sqlx row. Panics if this row uses another driver.
    pub fn raw(&self) -> &PgRow {
        self.postgres_row().expect("Row::raw requires PostgreSQL")
    }

    pub fn postgres_row(&self) -> Option<&PgRow> {
        match self.row {
            RowRef::Pg(row) => Some(row),
            _ => None,
        }
    }

    /// Spring: `getMetaData().getColumnCount()`.
    pub fn column_count(&self) -> usize {
        match self.row {
            RowRef::Pg(r) => r.columns().len(),
            RowRef::MySql(r) => r.columns().len(),
            RowRef::H2(r) => r.columns().len(),
        }
    }

    /// Spring: `getMetaData().getColumnLabel(i)` (0-based here).
    pub fn column_name(&self, idx: usize) -> Option<&str> {
        match self.row {
            RowRef::Pg(r) => r.columns().get(idx).map(Column::name),
            RowRef::MySql(r) => r.columns().get(idx).map(Column::name),
            RowRef::H2(r) => r.columns().get(idx).map(Column::name),
        }
    }

    /// Spring: `getObject(int)` (0-based).
    pub fn value(&self, idx: usize) -> Result<SqlValue, DataAccessError> {
        if idx >= self.column_count() {
            return Err(DataAccessError::InvalidResultSetAccess(format!(
                "Invalid column index {idx}"
            )));
        }
        match self.row {
            RowRef::Pg(r) => SqlValue::from_column(r, idx),
            RowRef::MySql(r) => mysql_value(r, idx),
            RowRef::H2(r) => sqlite_value(r, idx),
        }
    }

    /// Spring: `getObject(String)`; column labels match case-insensitively like JDBC.
    pub fn value_by_name(&self, name: &str) -> Result<SqlValue, DataAccessError> {
        self.value(self.index_for_name(name)?)
    }

    fn index_for_name(&self, name: &str) -> Result<usize, DataAccessError> {
        (0..self.column_count())
            .find(|&i| self.column_name(i) == Some(name))
            .or_else(|| {
                (0..self.column_count()).find(|&i| {
                    self.column_name(i)
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
            })
            .ok_or_else(|| {
                DataAccessError::InvalidResultSetAccess(format!("Invalid column name '{name}'"))
            })
    }

    /// Typed column by index (Spring: `getObject(i, Class)`).
    pub fn get<T: FromSql>(&self, idx: usize) -> Result<T, DataAccessError> {
        let value = self.value(idx)?;
        match self.row {
            RowRef::MySql(_) => T::from_mysql_sql(value),
            _ => T::from_sql(value),
        }
    }

    /// Typed column by name.
    pub fn get_by_name<T: FromSql>(&self, name: &str) -> Result<T, DataAccessError> {
        self.get(self.index_for_name(name)?)
    }

    /// The row as an ordered map (Spring: `ColumnMapRowMapper`). A later column whose label
    /// equals an earlier one (case-insensitively) is dropped, as in Spring (SPR-16578).
    pub fn to_map(&self) -> Result<ColumnMap, DataAccessError> {
        let mut m = ColumnMap::default();
        for i in 0..self.column_count() {
            let name = self.column_name(i).unwrap_or_default().to_string();
            if m.get(&name).is_none() {
                m.insert(name, self.value(i)?);
            }
        }
        Ok(m)
    }
}

/// A row as a map from column label to value; lookup is case-insensitive like Spring's
/// `LinkedCaseInsensitiveMap`. Iteration follows column order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnMap {
    entries: Vec<(String, SqlValue)>,
}

impl ColumnMap {
    fn insert(&mut self, k: String, v: SqlValue) {
        match self
            .entries
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(&k))
        {
            Some(slot) => slot.1 = v,
            None => self.entries.push((k, v)),
        }
    }

    /// Case-insensitive lookup.
    pub fn get(&self, k: &str) -> Option<&SqlValue> {
        self.entries
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v)
    }

    /// Number of columns.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no columns.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Entries in column order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &SqlValue)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Builds a map from pairs.
    pub fn from_pairs<K: Into<String>, V: Into<SqlValue>>(
        pairs: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        let mut m = ColumnMap::default();
        for (k, v) in pairs {
            m.insert(k.into(), v.into());
        }
        m
    }
}

/// Spring: `org.springframework.jdbc.core.RowMapper`. Implemented for closures
/// `Fn(&Row, usize) -> Result<T, DataAccessError>`; derive-free structs implement
/// [`FromRow`] and use [`row_mapper`]. `#[derive(sqlx::FromRow)]` types work with
/// [`sqlx_row_mapper`].
pub trait RowMapper<T>: Send + Sync {
    /// Spring: `mapRow(ResultSet, rowNum)`.
    fn map_row(&self, row: &Row<'_>, row_num: usize) -> Result<T, DataAccessError>;
}

impl<T, F> RowMapper<T> for F
where
    F: Fn(&Row<'_>, usize) -> Result<T, DataAccessError> + Send + Sync,
{
    fn map_row(&self, row: &Row<'_>, row_num: usize) -> Result<T, DataAccessError> {
        self(row, row_num)
    }
}

/// A type that maps itself from a row (Spring: `DataClassRowMapper` / `BeanPropertyRowMapper`
/// with the mapping written once per type, or generated by `#[derive(RowMapper)]`).
pub trait FromRow: Sized {
    /// Builds the value from the current row.
    fn from_row(row: &Row<'_>) -> Result<Self, DataAccessError>;
}

/// `RowMapper` for any [`FromRow`] type.
pub fn row_mapper<T: FromRow>() -> impl RowMapper<T> {
    |r: &Row<'_>, _n: usize| T::from_row(r)
}

/// `RowMapper` for `#[derive(sqlx::FromRow)]` types.
pub fn sqlx_row_mapper<T>() -> impl RowMapper<T>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    |r: &Row<'_>, _n: usize| {
        let raw = r.postgres_row().ok_or_else(|| {
            DataAccessError::InvalidDataAccessApiUsage(
                "sqlx_row_mapper requires PostgreSQL; use the driver-neutral row_mapper instead"
                    .into(),
            )
        })?;
        T::from_row(raw).map_err(|e| crate::translate::translate_sqlx("Mapping row", None, &e))
    }
}

/// Spring: `SingleColumnRowMapper`: the first (only) column converted to `T`.
pub fn single_column<T: FromSql>() -> impl RowMapper<T> {
    |r: &Row<'_>, _n: usize| {
        let n = r.column_count();
        if n != 1 {
            return Err(DataAccessError::IncorrectResultSize {
                expected: 1,
                actual: Some(n),
            }
            .column_count_variant());
        }
        r.get::<T>(0)
    }
}

trait ColumnCount {
    fn column_count_variant(self) -> DataAccessError;
}
impl ColumnCount for DataAccessError {
    /// Spring: `IncorrectResultSetColumnCountException` (a DataRetrievalFailureException).
    fn column_count_variant(self) -> DataAccessError {
        match self {
            DataAccessError::IncorrectResultSize { expected, actual } => {
                DataAccessError::DataRetrievalFailure(format!(
                    "IncorrectResultSetColumnCountException: Incorrect column count: expected \
                     {expected}, actual {}",
                    actual.unwrap_or(0)
                ))
            }
            other => other,
        }
    }
}

/// Spring: `org.springframework.jdbc.support.KeyHolder` / `GeneratedKeyHolder`.
#[derive(Clone, Debug, Default)]
pub struct KeyHolder {
    key_list: Vec<ColumnMap>,
}

impl KeyHolder {
    /// Empty holder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `getKeyList` (mutable, like the Java list).
    pub fn key_list_mut(&mut self) -> &mut Vec<ColumnMap> {
        &mut self.key_list
    }

    /// Spring: `getKeyList`.
    pub fn key_list(&self) -> &[ColumnMap] {
        &self.key_list
    }

    /// Spring: `getKeys`: the single row of keys.
    pub fn keys(&self) -> Result<Option<&ColumnMap>, DataAccessError> {
        match self.key_list.len() {
            0 => Ok(None),
            1 => Ok(self.key_list.first()),
            n => Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                "The getKeys method should only be used when keys for a single row are \
                 returned. The current key list contains keys for multiple rows: {n} rows"
            ))),
        }
    }

    /// Spring: `getKey`: the single numeric key.
    pub fn key(&self) -> Result<Option<i64>, DataAccessError> {
        match self.key_as_value()? {
            None => Ok(None),
            Some(v) => match v.as_i64() {
                Some(n) => Ok(Some(n)),
                None => Err(DataAccessError::DataRetrievalFailure(format!(
                    "The generated key type is not supported. Unable to cast [{}] to \
                     [java.lang.Number].",
                    java_class(&v)
                ))),
            },
        }
    }

    /// Spring: `getKeyAs(Class)`.
    pub fn key_as<T: FromSql + KeyType>(&self) -> Result<Option<T>, DataAccessError> {
        match self.key_as_value()? {
            None => Ok(None),
            Some(v) => {
                let cls = java_class(&v);
                if !T::accepts(&v) {
                    return Err(DataAccessError::DataRetrievalFailure(format!(
                        "The generated key type is not supported. Unable to cast [{cls}] to [{}].",
                        T::JAVA_NAME
                    )));
                }
                T::from_sql(v).map(Some)
            }
        }
    }

    fn key_as_value(&self) -> Result<Option<SqlValue>, DataAccessError> {
        match self.key_list.len() {
            0 => Ok(None),
            1 => {
                let m = &self.key_list[0];
                if m.len() != 1 {
                    let cols: Vec<&str> = m.iter().map(|(k, _)| k).collect();
                    if m.is_empty() {
                        return Err(DataAccessError::DataRetrievalFailure(
                            "Unable to retrieve the generated key. Check that the table has an \
                             identity column enabled."
                                .into(),
                        ));
                    }
                    return Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                        "The getKey method should only be used when a single key is returned. \
                         The current key entry contains multiple keys: {cols:?}"
                    )));
                }
                Ok(m.iter().next().map(|(_, v)| v.clone()))
            }
            _ => Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                "The getKey method should only be used when a single key is returned. The \
                 current key list contains keys for multiple rows: {} rows",
                self.key_list.len()
            ))),
        }
    }
}

fn java_class(v: &SqlValue) -> &'static str {
    match v {
        SqlValue::Null => "null",
        SqlValue::Text(_) => "java.lang.String",
        SqlValue::I16(_) => "java.lang.Short",
        SqlValue::I32(_) => "java.lang.Integer",
        SqlValue::I64(_) => "java.lang.Long",
        SqlValue::F32(_) => "java.lang.Float",
        SqlValue::F64(_) => "java.lang.Double",
        SqlValue::Bool(_) => "java.lang.Boolean",
        _ => "java.lang.Object",
    }
}

/// Target types for [`KeyHolder::key_as`] (Spring checks `requiredType.isInstance(key)`).
pub trait KeyType {
    /// Java class name used in messages.
    const JAVA_NAME: &'static str;
    /// Whether a generated key value is an instance of this type.
    fn accepts(v: &SqlValue) -> bool;
}
impl KeyType for String {
    const JAVA_NAME: &'static str = "java.lang.String";
    fn accepts(v: &SqlValue) -> bool {
        matches!(v, SqlValue::Text(_))
    }
}
impl KeyType for i32 {
    const JAVA_NAME: &'static str = "java.lang.Integer";
    fn accepts(v: &SqlValue) -> bool {
        matches!(v, SqlValue::I16(_) | SqlValue::I32(_))
    }
}
impl KeyType for i64 {
    const JAVA_NAME: &'static str = "java.lang.Long";
    fn accepts(v: &SqlValue) -> bool {
        matches!(v, SqlValue::I16(_) | SqlValue::I32(_) | SqlValue::I64(_))
    }
}

/// Spring: `org.springframework.jdbc.core.JdbcTemplate`.
///
/// Statements use `?` placeholders like JDBC (renumbered to PostgreSQL's `$n`), and run on
/// the connection bound to the current transaction when there is one (Spring:
/// `DataSourceUtils.getConnection`).
#[derive(Clone, Debug)]
pub struct JdbcTemplate {
    ds: DataSource,
    max_rows: usize,
}

fn bind(args: &[SqlValue]) -> Result<PgArguments, DataAccessError> {
    let mut a = PgArguments::default();
    for v in args {
        a.add(v.clone())
            .map_err(|e| DataAccessError::InvalidDataAccessApiUsage(e.to_string()))?;
    }
    Ok(a)
}

fn sqlite_arguments(args: &[SqlValue]) -> Result<SqliteArguments<'static>, DataAccessError> {
    let mut bound = SqliteArguments::default();
    for v in args {
        use SqlValue::*;
        match v {
            Null => bound.add(Option::<String>::None),
            Bool(v) => bound.add(*v),
            I16(v) => bound.add(*v),
            I32(v) => bound.add(*v),
            I64(v) => bound.add(*v),
            F32(v) => bound.add(*v),
            F64(v) => bound.add(*v),
            Text(v) => bound.add(v.clone()),
            Bytes(v) => bound.add(v.clone()),
            Json(v) => bound.add(v.to_string()),
            Timestamp(v) => bound.add(*v),
            TimestampTz(v) => bound.add(*v),
            Date(v) => bound.add(*v),
            Time(v) => bound.add(*v),
        }
        .map_err(|e| DataAccessError::TypeMismatch(e.to_string()))?;
    }
    Ok(bound)
}

fn sqlite_value(row: &SqliteRow, index: usize) -> Result<SqlValue, DataAccessError> {
    let raw = row
        .try_get_raw(index)
        .map_err(|e| DataAccessError::InvalidResultSetAccess(e.to_string()))?;
    if raw.is_null() {
        return Ok(SqlValue::Null);
    }
    // SQLite stores DATE/TIMESTAMP as text but retains the declared type of columns.
    let ty = raw.type_info();
    let name = match row.column(index).type_info().name() {
        "DATE" => "DATE",
        "DATETIME" => "DATETIME",
        "TIME" => "TIME",
        "BOOLEAN" => "BOOLEAN",
        _ => ty.name(),
    };
    match name {
        "INTEGER" | "INT" | "INT64" => row.try_get_unchecked(index).map(SqlValue::I64),
        "BOOLEAN" => row.try_get_unchecked(index).map(SqlValue::Bool),
        "REAL" => row.try_get_unchecked(index).map(SqlValue::F64),
        "TEXT" => row.try_get_unchecked(index).map(SqlValue::Text),
        "BLOB" => row.try_get_unchecked(index).map(SqlValue::Bytes),
        "DATE" => row.try_get_unchecked(index).map(SqlValue::Date),
        "DATETIME" => row.try_get_unchecked(index).map(SqlValue::Timestamp),
        "TIME" => row.try_get_unchecked(index).map(SqlValue::Time),
        _ => {
            return Err(DataAccessError::TypeMismatch(format!(
                "Unsupported SQLite column type {name}"
            )));
        }
    }
    .map_err(|e| DataAccessError::TypeMismatch(e.to_string()))
}

enum Bound {
    Pg(PgArguments),
    MySql(MySqlArguments),
    H2(SqliteArguments<'static>),
}

impl Bound {
    fn for_driver(driver: DatabaseDriver, args: &[SqlValue]) -> Result<Self, DataAccessError> {
        match driver {
            DatabaseDriver::PostgreSql => bind(args).map(Self::Pg),
            DatabaseDriver::MySql | DatabaseDriver::MariaDb => {
                mysql_arguments(args).map(Self::MySql)
            }
            DatabaseDriver::H2 => sqlite_arguments(args).map(Self::H2),
        }
    }

    async fn write(
        self,
        sql: &str,
        connection: &mut Connection,
    ) -> Result<(u64, Option<u64>), sqlx::Error> {
        match (connection, self) {
            (Connection::Postgres(c), Self::Pg(a)) => sqlx::query_with(sql, a)
                .execute(&mut **c)
                .await
                .map(|r| (r.rows_affected(), None)),
            (Connection::MySql(c), Self::MySql(a)) => {
                sqlx::query_with(sql, a).execute(&mut **c).await.map(|r| {
                    (
                        r.rows_affected(),
                        (r.last_insert_id() != 0).then(|| r.last_insert_id()),
                    )
                })
            }
            (Connection::H2(c), Self::H2(a)) => sqlx::query_with(sql, a)
                .execute(&mut **c)
                .await
                .map(|r| (r.rows_affected(), None)),
            _ => Err(sqlx::Error::Protocol(
                "Bind arguments do not match the JDBC connection driver".into(),
            )),
        }
    }
}

impl JdbcTemplate {
    fn sql(&self, sql: &str) -> String {
        if self.ds.driver() == DatabaseDriver::PostgreSql {
            to_postgres_placeholders(sql)
        } else {
            sql.to_owned()
        }
    }

    /// Spring: `new JdbcTemplate(dataSource)`.
    pub fn new(ds: DataSource) -> Self {
        JdbcTemplate { ds, max_rows: 0 }
    }

    /// Spring: `getDataSource`.
    pub fn data_source(&self) -> &DataSource {
        &self.ds
    }

    /// Spring: `setMaxRows` (`0` = no limit): rows beyond the limit are skipped.
    pub fn set_max_rows(&mut self, max_rows: usize) {
        self.max_rows = max_rows;
    }

    /// Spring: `getMaxRows`.
    pub fn max_rows(&self) -> usize {
        self.max_rows
    }

    async fn fetch(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<Vec<BackendRow>, DataAccessError> {
        let native = self.sql(sql);
        let bound = Bound::for_driver(self.ds.driver(), args)?;
        let max = if self.max_rows == 0 {
            usize::MAX
        } else {
            self.max_rows
        };
        let unprepared = args.is_empty();
        self.ds
            .with_backend_connection("StatementCallback", Some(sql), move |c| {
                Box::pin(async move {
                    let mut stream = match (c, bound) {
                        (Connection::Postgres(c), Bound::Pg(a)) => {
                            let stream = if unprepared {
                                c.fetch(native.as_str())
                            } else {
                                sqlx::query_with(&native, a).fetch(&mut **c)
                            };
                            stream.map_ok(BackendRow::Pg).boxed()
                        }
                        (Connection::MySql(c), Bound::MySql(a)) => sqlx::query_with(&native, a)
                            .fetch(&mut **c)
                            .map_ok(BackendRow::MySql)
                            .boxed(),
                        (Connection::H2(c), Bound::H2(a)) => sqlx::query_with(&native, a)
                            .fetch(&mut **c)
                            .map_ok(BackendRow::H2)
                            .boxed(),
                        _ => {
                            return Err(sqlx::Error::Protocol(
                                "Bind arguments do not match the JDBC connection driver".into(),
                            ));
                        }
                    };
                    let mut rows = Vec::new();
                    while rows.len() < max {
                        let Some(row) = stream.try_next().await? else {
                            break;
                        };
                        rows.push(row);
                    }
                    Ok(rows)
                })
            })
            .await
    }

    /// Spring: `execute(String sql)` (DDL and other statements without results).
    pub async fn execute(&self, sql: &str) -> Result<(), DataAccessError> {
        let owned = sql.to_string();
        self.ds
            .with_backend_connection("StatementCallback", Some(sql), move |c| {
                Box::pin(async move { c.execute(owned.as_str()).await.map(|_| ()) })
            })
            .await
    }

    /// Spring: `query(sql, rowMapper, args...)`.
    pub async fn query<T>(
        &self,
        sql: &str,
        mapper: &impl RowMapper<T>,
        args: &[SqlValue],
    ) -> Result<Vec<T>, DataAccessError> {
        let rows = self.fetch(sql, args).await?;
        rows.iter()
            .enumerate()
            .map(|(i, r)| mapper.map_row(&r.as_row(), i))
            .collect()
    }

    /// Spring: `query(sql, RowCallbackHandler, args...)`.
    pub async fn query_each(
        &self,
        sql: &str,
        args: &[SqlValue],
        mut handler: impl FnMut(&Row<'_>) -> Result<(), DataAccessError>,
    ) -> Result<(), DataAccessError> {
        for r in self.fetch(sql, args).await? {
            handler(&r.as_row())?;
        }
        Ok(())
    }

    /// Spring: `queryForObject(sql, rowMapper, args...)`: exactly one row.
    pub async fn query_for_object<T>(
        &self,
        sql: &str,
        mapper: &impl RowMapper<T>,
        args: &[SqlValue],
    ) -> Result<T, DataAccessError> {
        let rows = self.query(sql, mapper, args).await?;
        let n = rows.len();
        match n {
            1 => Ok(rows.into_iter().next().expect("one row")),
            0 => Err(DataAccessError::EmptyResult { expected: 1 }),
            _ => Err(DataAccessError::IncorrectResultSize {
                expected: 1,
                actual: Some(n),
            }),
        }
    }

    /// Spring: `queryForObject(sql, requiredType, args...)` (single column).
    pub async fn query_for_value<T: FromSql>(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<T, DataAccessError> {
        self.query_for_object(sql, &single_column::<T>(), args)
            .await
    }

    /// Spring: `queryForList(sql, elementType, args...)`.
    pub async fn query_for_list<T: FromSql>(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<Vec<T>, DataAccessError> {
        self.query(sql, &single_column::<T>(), args).await
    }

    /// Spring: `queryForList(sql, args...)` (rows as maps).
    pub async fn query_for_maps(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<Vec<ColumnMap>, DataAccessError> {
        self.query(sql, &|r: &Row<'_>, _| r.to_map(), args).await
    }

    /// Spring: `queryForMap(sql, args...)` (exactly one row).
    pub async fn query_for_map(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<ColumnMap, DataAccessError> {
        self.query_for_object(sql, &|r: &Row<'_>, _| r.to_map(), args)
            .await
    }

    /// Spring: `queryForStream(sql, rowMapper, args...)` (here collected; the iterator is
    /// lazy over the fetched rows).
    pub async fn query_for_stream<T>(
        &self,
        sql: &str,
        mapper: &impl RowMapper<T>,
        args: &[SqlValue],
    ) -> Result<std::vec::IntoIter<T>, DataAccessError> {
        Ok(self.query(sql, mapper, args).await?.into_iter())
    }

    /// Spring: `update(sql, args...)`: affected row count.
    pub async fn update(&self, sql: &str, args: &[SqlValue]) -> Result<u64, DataAccessError> {
        self.write(sql, args).await.map(|(rows, _)| rows)
    }

    async fn write(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<(u64, Option<u64>), DataAccessError> {
        let native = self.sql(sql);
        let bound = Bound::for_driver(self.ds.driver(), args)?;
        self.ds
            .with_backend_connection("PreparedStatementCallback", Some(sql), move |c| {
                Box::pin(async move { bound.write(&native, c).await })
            })
            .await
    }

    /// Read a single MySQL AUTO_INCREMENT key from the write response on its own connection.
    pub async fn insert_mysql_key(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<i64, DataAccessError> {
        if !matches!(
            self.ds.driver(),
            DatabaseDriver::MySql | DatabaseDriver::MariaDb
        ) {
            return Err(DataAccessError::InvalidDataAccessApiUsage(
                "MySQL generated keys require a MySQL or MariaDB source".into(),
            ));
        }
        let (rows, key) = self.write(sql, args).await?;
        if rows == 1
            && let Some(key) = key.and_then(|n| i64::try_from(n).ok())
        {
            return Ok(key);
        }
        Err(DataAccessError::DataRetrievalFailure(
            "Expected one signed MySQL AUTO_INCREMENT key".into(),
        ))
    }

    /// Spring: `update(PreparedStatementCreator, KeyHolder)`: runs an `INSERT` and collects
    /// the generated keys (`RETURNING` the given key columns, or all columns with `*`).
    pub async fn update_with_keys(
        &self,
        sql: &str,
        args: &[SqlValue],
        key_columns: &[&str],
        key_holder: &mut KeyHolder,
    ) -> Result<u64, DataAccessError> {
        if matches!(
            self.ds.driver(),
            DatabaseDriver::MySql | DatabaseDriver::MariaDb
        ) {
            let [column] = key_columns else {
                return Err(DataAccessError::InvalidDataAccessApiUsage(
                    "MySQL generated keys require one named AUTO_INCREMENT column".into(),
                ));
            };
            let key = self.insert_mysql_key(sql, args).await?;
            key_holder
                .key_list
                .push(ColumnMap::from_pairs([(*column, key)]));
            return Ok(1);
        }
        let returning = if key_columns.is_empty() {
            "*".to_string()
        } else {
            key_columns.join(", ")
        };
        let full = format!("{sql} RETURNING {returning}");
        let rows = self.fetch(&full, args).await?;
        for r in &rows {
            key_holder.key_list.push(r.as_row().to_map()?);
        }
        Ok(rows.len() as u64)
    }

    /// Spring: `batchUpdate(sql, List<Object[]>)`: one statement per argument list on the
    /// same connection; returns the per-statement counts.
    pub async fn batch_update(
        &self,
        sql: &str,
        batch: &[Vec<SqlValue>],
    ) -> Result<Vec<u64>, DataAccessError> {
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let native = self.sql(sql);
        let bound = batch
            .iter()
            .map(|args| Bound::for_driver(self.ds.driver(), args))
            .collect::<Result<Vec<_>, _>>()?;
        self.ds
            .with_backend_connection("PreparedStatementCallback", Some(sql), move |c| {
                Box::pin(async move {
                    let mut counts = Vec::with_capacity(bound.len());
                    for args in bound {
                        counts.push(args.write(&native, c).await?.0);
                    }
                    Ok(counts)
                })
            })
            .await
    }

    /// Spring: `batchUpdate(String... sql)` (static statements).
    pub async fn batch_update_static(&self, sqls: &[&str]) -> Result<Vec<u64>, DataAccessError> {
        let owned: Vec<String> = sqls.iter().map(|s| s.to_string()).collect();
        self.ds
            .with_backend_connection("StatementCallback", sqls.first().copied(), move |c| {
                Box::pin(async move {
                    let mut counts = Vec::with_capacity(owned.len());
                    for s in owned {
                        counts.push(c.execute(s.as_str()).await?);
                    }
                    Ok(counts)
                })
            })
            .await
    }

    /// Spring: `queryForObject(sql, Integer.class)` convenience.
    pub async fn query_for_i64(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<i64, DataAccessError> {
        self.query_for_value::<i64>(sql, args).await
    }

    /// Spring: `DataAccessUtils.uniqueResult` over `queryForList`.
    pub async fn query_for_optional<T: FromSql + Clone + PartialEq>(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<Option<T>, DataAccessError> {
        let v: Vec<Option<T>> = self.query_for_list(sql, args).await?;
        DataAccessUtils::single_result(&v)
    }
}

/// Column metadata for [`SimpleJdbcInsert`].
pub(crate) async fn table_columns(
    jt: &JdbcTemplate,
    schema: Option<&str>,
    table: &str,
) -> Result<Vec<String>, DataAccessError> {
    let sql = "select column_name::text from information_schema.columns where table_name = ? \
               and table_schema = coalesce(?, current_schema()) order by ordinal_position";
    let schema_v: SqlValue = schema.map(str::to_string).into();
    jt.query_for_list::<String>(sql, &[SqlValue::Text(table.to_string()), schema_v])
        .await
}

/// Spring: `org.springframework.jdbc.core.simple.SimpleJdbcInsert`.
pub struct SimpleJdbcInsert {
    jt: JdbcTemplate,
    table: String,
    schema: Option<String>,
    columns: Vec<String>,
    generated_keys: Vec<String>,
    quote: bool,
    compiled: tokio::sync::OnceCell<Vec<String>>,
}

impl SimpleJdbcInsert {
    /// Spring: `new SimpleJdbcInsert(dataSource)`.
    pub fn new(ds: DataSource) -> Self {
        SimpleJdbcInsert {
            jt: JdbcTemplate::new(ds),
            table: String::new(),
            schema: None,
            columns: Vec::new(),
            generated_keys: Vec::new(),
            quote: false,
            compiled: tokio::sync::OnceCell::new(),
        }
    }

    /// Spring: `withTableName`.
    pub fn with_table_name(mut self, t: &str) -> Self {
        self.table = t.into();
        self
    }

    /// Spring: `withSchemaName`.
    pub fn with_schema_name(mut self, s: &str) -> Self {
        self.schema = Some(s.into());
        self
    }

    /// Spring: `usingColumns` (otherwise read from the database metadata).
    pub fn using_columns(mut self, cols: &[&str]) -> Self {
        self.columns = cols.iter().map(|c| c.to_string()).collect();
        self
    }

    /// Spring: `usingGeneratedKeyColumns`.
    pub fn using_generated_key_columns(mut self, cols: &[&str]) -> Self {
        self.generated_keys = cols.iter().map(|c| c.to_string()).collect();
        self
    }

    /// Spring: `usingQuotedIdentifiers`.
    pub fn using_quoted_identifiers(mut self) -> Self {
        self.quote = true;
        self
    }

    async fn columns(&self) -> Result<&Vec<String>, DataAccessError> {
        self.compiled
            .get_or_try_init(|| async {
                if self.table.is_empty() {
                    return Err(DataAccessError::InvalidDataAccessApiUsage(
                        "Table name is required".into(),
                    ));
                }
                let cols = if self.columns.is_empty() {
                    table_columns(&self.jt, self.schema.as_deref(), &self.table).await?
                } else {
                    self.columns.clone()
                };
                Ok(cols
                    .into_iter()
                    .filter(|c| {
                        !self
                            .generated_keys
                            .iter()
                            .any(|k| k.eq_ignore_ascii_case(c))
                    })
                    .collect())
            })
            .await
    }

    fn ident(&self, s: &str) -> String {
        if self.quote {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    }

    /// Spring: `getInsertString`.
    pub async fn insert_string(&self) -> Result<String, DataAccessError> {
        let cols = self.columns().await?;
        let table = match &self.schema {
            Some(s) => format!("{}.{}", self.ident(s), self.ident(&self.table)),
            None => self.ident(&self.table),
        };
        let names: Vec<String> = cols.iter().map(|c| self.ident(c)).collect();
        let marks = vec!["?"; cols.len()].join(", ");
        Ok(format!(
            "INSERT INTO {table} ({}) VALUES({marks})",
            names.join(", ")
        ))
    }

    fn values_for(cols: &[String], args: &BTreeMap<String, SqlValue>) -> Vec<SqlValue> {
        cols.iter()
            .map(|c| {
                args.iter()
                    .find(|(k, _)| {
                        k.eq_ignore_ascii_case(c)
                            || k.replace('_', "").eq_ignore_ascii_case(&c.replace('_', ""))
                    })
                    .map(|(_, v)| v.clone())
                    .unwrap_or(SqlValue::Null)
            })
            .collect()
    }

    /// Spring: `execute(Map)`: affected rows.
    pub async fn execute(&self, args: &BTreeMap<String, SqlValue>) -> Result<u64, DataAccessError> {
        let cols = self.columns().await?.clone();
        let sql = self.insert_string().await?;
        self.jt.update(&sql, &Self::values_for(&cols, args)).await
    }

    /// Spring: `executeAndReturnKey(Map)`.
    pub async fn execute_and_return_key(
        &self,
        args: &BTreeMap<String, SqlValue>,
    ) -> Result<i64, DataAccessError> {
        let kh = self.execute_and_return_key_holder(args).await?;
        kh.key()?.ok_or_else(|| {
            DataAccessError::DataRetrievalFailure(
                "Unable to retrieve the generated key for the insert".into(),
            )
        })
    }

    /// Spring: `executeAndReturnKeyHolder(Map)`.
    pub async fn execute_and_return_key_holder(
        &self,
        args: &BTreeMap<String, SqlValue>,
    ) -> Result<KeyHolder, DataAccessError> {
        if self.generated_keys.is_empty() {
            return Err(DataAccessError::InvalidDataAccessApiUsage(
                "The getGeneratedKeys feature is not supported: specify \
                 usingGeneratedKeyColumns"
                    .into(),
            ));
        }
        let cols = self.columns().await?.clone();
        let sql = self.insert_string().await?;
        let keys: Vec<String> = self.generated_keys.iter().map(|k| self.ident(k)).collect();
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let mut kh = KeyHolder::new();
        self.jt
            .update_with_keys(&sql, &Self::values_for(&cols, args), &key_refs, &mut kh)
            .await?;
        Ok(kh)
    }

    /// Spring: `executeBatch(Map...)`.
    pub async fn execute_batch(
        &self,
        batch: &[BTreeMap<String, SqlValue>],
    ) -> Result<Vec<u64>, DataAccessError> {
        let cols = self.columns().await?.clone();
        let sql = self.insert_string().await?;
        let rows: Vec<Vec<SqlValue>> = batch.iter().map(|a| Self::values_for(&cols, a)).collect();
        self.jt.batch_update(&sql, &rows).await
    }
}

/// Shared handle used by the named template.
pub(crate) type SharedJdbc = Arc<JdbcTemplate>;
