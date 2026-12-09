//! MySQL 8 and MariaDB connections and JDBC value conversion via sqlx's MySQL driver.

use std::time::Duration;

use sqlx::mysql::{MySqlArguments, MySqlPoolOptions, MySqlRow};
use sqlx::{Arguments, MySqlPool, Row, TypeInfo, ValueRef};

use crate::{DataAccessError, DatabaseDriver, DatabaseUrl, SqlValue, translate_sqlx};

/// An eager MySQL/MariaDB pool. The driver's product name comes from the selected JDBC scheme.
#[derive(Clone, Debug)]
pub struct MySqlDataSource {
    pool: MySqlPool,
    driver: DatabaseDriver,
}

impl MySqlDataSource {
    /// Separate JDBC credentials override the URL's credentials. Connections use UTC.
    pub async fn connect(
        url: &DatabaseUrl,
        username: Option<&str>,
        password: Option<&str>,
        max_connections: u32,
    ) -> Result<Self, DataAccessError> {
        let mut options = url.mysql_options()?.timezone(Some("+00:00".into()));
        if let Some(user) = username {
            options = options.username(user);
        }
        if let Some(password) = password {
            options = options.password(password);
        }
        if max_connections == 0 {
            return Err(DataAccessError::InvalidDataAccessResourceUsage(
                "MySQL pool size must be positive".into(),
            ));
        }
        let pool = MySqlPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(options)
            .await
            .map_err(|e| translate_sqlx("Connect MySQL", None, &e))?;
        Ok(Self {
            pool,
            driver: url.driver(),
        })
    }

    pub fn from_pool(url: &DatabaseUrl, pool: MySqlPool) -> Result<Self, DataAccessError> {
        url.mysql_options()?;
        Ok(Self {
            pool,
            driver: url.driver(),
        })
    }

    pub fn driver(&self) -> DatabaseDriver {
        self.driver
    }

    pub fn pool(&self) -> &MySqlPool {
        &self.pool
    }

    /// Executes a single native statement with `?` bind markers. Returns rows affected and
    /// the generated AUTO_INCREMENT key, if reported by the server.
    pub async fn update(
        &self,
        sql: &str,
        args: &[SqlValue],
    ) -> Result<(u64, Option<u64>), DataAccessError> {
        let result = sqlx::query_with(sql, mysql_arguments(args)?)
            .execute(&self.pool)
            .await
            .map_err(|e| translate_sqlx("MySQL update", Some(sql), &e))?;
        let key = result.last_insert_id();
        Ok((result.rows_affected(), (key != 0).then_some(key)))
    }

    /// Maps buffered rows; bind values are sent to the driver and never interpolated.
    pub async fn query<T>(
        &self,
        sql: &str,
        args: &[SqlValue],
        mut mapper: impl FnMut(&MySqlRow) -> Result<T, DataAccessError>,
    ) -> Result<Vec<T>, DataAccessError> {
        sqlx::query_with(sql, mysql_arguments(args)?)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| translate_sqlx("MySQL query", Some(sql), &e))?
            .iter()
            .map(&mut mapper)
            .collect()
    }
}

/// Encode the supported JDBC value types without first coercing them to strings.
pub fn mysql_arguments(args: &[SqlValue]) -> Result<MySqlArguments, DataAccessError> {
    let mut out = MySqlArguments::default();
    for arg in args {
        use SqlValue::*;
        match arg {
            Null => out.add(Option::<&str>::None),
            Bool(v) => out.add(*v),
            I16(v) => out.add(*v),
            I32(v) => out.add(*v),
            I64(v) => out.add(*v),
            F32(v) => out.add(*v),
            F64(v) => out.add(*v),
            Text(v) => out.add(v.as_str()),
            Bytes(v) => out.add(v.as_slice()),
            Json(v) => out.add(sqlx::types::Json(v)),
            Timestamp(v) => out.add(*v),
            TimestampTz(v) => out.add(*v),
            Date(v) => out.add(*v),
            Time(v) => out.add(*v),
        }
        .map_err(|e| DataAccessError::TypeMismatch(e.to_string()))?;
    }
    Ok(out)
}

/// Convert a MySQL row column using its protocol metadata. Unknown types fail explicitly.
pub fn mysql_value(row: &MySqlRow, index: usize) -> Result<SqlValue, DataAccessError> {
    let raw = row
        .try_get_raw(index)
        .map_err(|e| DataAccessError::InvalidResultSetAccess(e.to_string()))?;
    if raw.is_null() {
        return Ok(SqlValue::Null);
    }
    fn decode<'r, T: sqlx::Decode<'r, sqlx::MySql>>(
        row: &'r MySqlRow,
        index: usize,
    ) -> Result<T, DataAccessError> {
        row.try_get_unchecked(index)
            .map_err(|e| DataAccessError::TypeMismatch(e.to_string()))
    }
    let type_info = raw.type_info();
    let name = type_info.name();
    Ok(match name {
        "BOOLEAN" | "TINYINT" => SqlValue::I16(i16::from(decode::<i8>(row, index)?)),
        "TINYINT UNSIGNED" => SqlValue::I16(i16::from(decode::<u8>(row, index)?)),
        "SMALLINT" => SqlValue::I16(decode(row, index)?),
        "SMALLINT UNSIGNED" => SqlValue::I32(i32::from(decode::<u16>(row, index)?)),
        "INT" | "MEDIUMINT" => SqlValue::I32(decode(row, index)?),
        "INT UNSIGNED" | "MEDIUMINT UNSIGNED" => {
            SqlValue::I64(i64::from(decode::<u32>(row, index)?))
        }
        "BIGINT" => SqlValue::I64(decode(row, index)?),
        "BIGINT UNSIGNED" => {
            SqlValue::I64(i64::try_from(decode::<u64>(row, index)?).map_err(|_| {
                DataAccessError::TypeMismatch(
                    "BIGINT UNSIGNED exceeds the JDBC signed 64-bit value range".into(),
                )
            })?)
        }
        "FLOAT" => SqlValue::F32(decode(row, index)?),
        "DOUBLE" => SqlValue::F64(decode(row, index)?),
        "CHAR" | "VARCHAR" | "TINYTEXT" | "TEXT" | "MEDIUMTEXT" | "LONGTEXT" | "ENUM" | "SET" => {
            SqlValue::Text(decode(row, index)?)
        }
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" => {
            SqlValue::Bytes(decode(row, index)?)
        }
        "JSON" => SqlValue::Json(decode::<sqlx::types::Json<serde_json::Value>>(row, index)?.0),
        "DATETIME" => SqlValue::Timestamp(decode(row, index)?),
        "TIMESTAMP" => SqlValue::TimestampTz(decode(row, index)?),
        "DATE" => SqlValue::Date(decode(row, index)?),
        "TIME" => SqlValue::Time(decode(row, index)?),
        _ => {
            return Err(DataAccessError::TypeMismatch(format!(
                "Unsupported MySQL column type {name}"
            )));
        }
    })
}
