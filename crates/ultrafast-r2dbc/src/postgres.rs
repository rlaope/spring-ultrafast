//! A PostgreSQL driver for the SPI, over sqlx (Spring: `r2dbc-postgresql`).

use futures_util::TryStreamExt;
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgArguments, PgConnectOptions, PgPoolOptions};
use sqlx::{Arguments, Column, Either, PgPool, Postgres, Row as _};
use ultrafast_jdbc::{DataAccessError, SqlError, SqlValue, translate_sqlx};
use ultrafast_tx::BoxFuture;

use crate::spi::{
    Connection, ConnectionFactory, Row, StatementBinds, StatementOptions, StatementResult,
};

/// Spring: `PostgresqlConnectionFactory`, pool-backed.
#[derive(Clone, Debug)]
pub struct PostgresConnectionFactory {
    pool: PgPool,
}

impl PostgresConnectionFactory {
    /// Wraps an existing pool.
    pub fn from_pool(pool: PgPool) -> Self {
        PostgresConnectionFactory { pool }
    }

    /// Spring: `ConnectionFactories.get(url)`: opens a pool (`postgres://...`).
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, DataAccessError> {
        let opts: PgConnectOptions = url.parse().map_err(|e: sqlx::Error| {
            DataAccessError::InvalidDataAccessResourceUsage(format!("Invalid URL '{url}': {e}"))
        })?;
        Self::connect_with(opts, max_connections).await
    }

    /// Opens a pool from connect options.
    pub async fn connect_with(
        opts: PgConnectOptions,
        max_connections: u32,
    ) -> Result<Self, DataAccessError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .connect_with(opts)
            .await
            .map_err(|e| translate_sqlx("Connect", None, &e))?;
        Ok(Self::from_pool(pool))
    }

    /// The pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

impl ConnectionFactory for PostgresConnectionFactory {
    fn name(&self) -> &str {
        "PostgreSQL"
    }

    fn create(&self) -> BoxFuture<'_, Result<Box<dyn Connection>, DataAccessError>> {
        Box::pin(async move {
            let conn = self.pool.acquire().await.map_err(|e| {
                DataAccessError::CannotGetJdbcConnection(format!(
                    "Failed to obtain R2DBC Connection: {e}"
                ))
            })?;
            Ok(Box::new(PostgresConnection { conn: Some(conn) }) as Box<dyn Connection>)
        })
    }
}

struct PostgresConnection {
    conn: Option<PoolConnection<Postgres>>,
}

impl Connection for PostgresConnection {
    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        binds: &'a StatementBinds,
        options: &'a StatementOptions,
    ) -> BoxFuture<'a, Result<StatementResult, SqlError>> {
        Box::pin(async move {
            if !binds.by_name.is_empty() {
                return Err(SqlError::new(
                    "The PostgreSQL driver binds by index only; use named parameters in the SQL \
                     text instead of statement-level names",
                    None,
                    0,
                ));
            }
            let mut args = PgArguments::default();
            for expected in 0..binds.by_index.len() {
                let p = binds.by_index.get(&expected).ok_or_else(|| {
                    SqlError::new(format!("Missing bind value for index {expected}"), None, 0)
                })?;
                let v = match &p.value {
                    crate::parameter::ParamValue::Value(v) => v.clone(),
                    crate::parameter::ParamValue::Null => SqlValue::Null,
                    _ => {
                        return Err(SqlError::new(
                            "Collection parameters must be expanded through a named parameter",
                            None,
                            0,
                        ));
                    }
                };
                args.add(v).map_err(|e| {
                    SqlError::new(format!("Cannot bind index {expected}: {e}"), None, 0)
                })?;
            }
            let sql_text = if options.generated_keys.is_empty()
                || sql.to_ascii_lowercase().contains(" returning ")
            {
                sql.to_string()
            } else {
                format!("{sql} RETURNING {}", options.generated_keys.join(", "))
            };
            let conn = self
                .conn
                .as_mut()
                .ok_or_else(|| SqlError::new("Connection closed", Some("08003"), 0))?;
            #[allow(deprecated)] // the only API reporting both rows and the update count
            let mut stream = sqlx::query_with(&sql_text, args).fetch_many(&mut **conn);
            let mut out = StatementResult::default();
            let mut affected = 0u64;
            loop {
                match stream.try_next().await {
                    Ok(Some(Either::Left(done))) => affected += done.rows_affected(),
                    Ok(Some(Either::Right(row))) => {
                        let mut r = Row::new();
                        for (i, col) in row.columns().iter().enumerate() {
                            let v = SqlValue::from_column(&row, i)
                                .map_err(|e| SqlError::new(e.to_string(), None, 0))?;
                            r = r.with(col.name(), v);
                        }
                        out.rows.push(r);
                    }
                    Ok(None) => break,
                    Err(e) => return Err(SqlError::from_sqlx(&e)),
                }
            }
            out.rows_updated.push(affected);
            Ok(out)
        })
    }

    fn discard(&mut self) {
        if let Some(c) = self.conn.as_mut() {
            c.close_on_drop();
        }
    }

    fn close(self: Box<Self>) {}
}
