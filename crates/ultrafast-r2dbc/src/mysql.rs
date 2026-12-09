//! MySQL protocol support for the R2DBC driver SPI.

use futures_util::TryStreamExt;
use sqlx::{Column, Either, Executor, MySql, Row as _, pool::PoolConnection};
use ultrafast_jdbc::mysql::{MySqlDataSource, mysql_arguments, mysql_value};
use ultrafast_jdbc::{DataAccessError, DatabaseDriver, SqlError, SqlValue};
use ultrafast_tx::{BoxFuture, TransactionDefinition};

use crate::parameter::ParamValue;
use crate::spi::{
    Connection, ConnectionFactory, Row, StatementBinds, StatementOptions, StatementResult,
};

/// Pool-backed MySQL/MariaDB SPI implementation.
#[derive(Clone, Debug)]
pub struct MySqlConnectionFactory {
    source: MySqlDataSource,
}

impl MySqlConnectionFactory {
    pub fn from_data_source(source: MySqlDataSource) -> Self {
        Self { source }
    }
}

impl ConnectionFactory for MySqlConnectionFactory {
    fn name(&self) -> &str {
        match self.source.driver() {
            DatabaseDriver::MariaDb => "MariaDB",
            _ => "MySQL",
        }
    }

    fn create(&self) -> BoxFuture<'_, Result<Box<dyn Connection>, DataAccessError>> {
        Box::pin(async move {
            let conn = self.source.pool().acquire().await.map_err(|e| {
                DataAccessError::CannotGetJdbcConnection(format!(
                    "Failed to obtain MySQL connection: {e}"
                ))
            })?;
            Ok(Box::new(MySqlConnection { conn }) as Box<dyn Connection>)
        })
    }
}

struct MySqlConnection {
    conn: PoolConnection<MySql>,
}

fn driver_error(message: impl Into<String>) -> SqlError {
    SqlError::new(message, None, 0)
}

impl Connection for MySqlConnection {
    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        binds: &'a StatementBinds,
        options: &'a StatementOptions,
    ) -> BoxFuture<'a, Result<StatementResult, SqlError>> {
        Box::pin(async move {
            if !options.generated_keys.is_empty() {
                return Err(driver_error(
                    "R2DBC MySQL cannot select named generated columns; use the JDBC MySQL update API for AUTO_INCREMENT keys",
                ));
            }
            if !binds.by_name.is_empty() {
                return Err(driver_error(
                    "MySQL binds by index after named parameter expansion",
                ));
            }
            let values = (0..binds.by_index.len())
                .map(|i| {
                    let param = binds
                        .by_index
                        .get(&i)
                        .ok_or_else(|| driver_error(format!("Missing bind value at index {i}")))?;
                    match &param.value {
                        ParamValue::Value(value) => Ok(value.clone()),
                        ParamValue::Null => Ok(SqlValue::Null),
                        _ => Err(driver_error(
                            "Expand collection parameters in the SQL text first",
                        )),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            let args = mysql_arguments(&values).map_err(|e| driver_error(e.to_string()))?;
            #[allow(deprecated)] // sqlx combines the row stream and affected-row counts here.
            let mut stream = if values.is_empty() {
                (&mut *self.conn).fetch_many(sql)
            } else {
                sqlx::query_with(sql, args).fetch_many(&mut *self.conn)
            };
            let mut result = StatementResult::default();
            let mut affected = 0;
            while let Some(item) = stream
                .try_next()
                .await
                .map_err(|e| SqlError::from_sqlx(&e))?
            {
                match item {
                    Either::Left(done) => affected += done.rows_affected(),
                    Either::Right(row) => {
                        let mut mapped = Row::new();
                        for (index, column) in row.columns().iter().enumerate() {
                            let value = mysql_value(&row, index)
                                .map_err(|e| driver_error(e.to_string()))?;
                            mapped = mapped.with(column.name(), value);
                        }
                        result.rows.push(mapped);
                    }
                }
            }
            result.rows_updated.push(affected);
            Ok(result)
        })
    }

    fn begin<'a>(
        &'a mut self,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), SqlError>> {
        Box::pin(async move {
            // These statements are outside sqlx's Transaction bookkeeping. Never return a
            // connection with an open transaction or pending one-shot isolation to the pool.
            self.conn.close_on_drop();
            if let Some(level) = def.isolation.sql() {
                let sql = format!("SET TRANSACTION ISOLATION LEVEL {level}");
                self.conn
                    .execute(sql.as_str())
                    .await
                    .map_err(|e| SqlError::from_sqlx(&e))?;
            }
            let start = if def.read_only {
                "START TRANSACTION READ ONLY"
            } else {
                "START TRANSACTION"
            };
            self.conn
                .execute(start)
                .await
                .map_err(|e| SqlError::from_sqlx(&e))?;
            Ok(())
        })
    }

    fn discard(&mut self) {
        self.conn.close_on_drop();
    }
}
