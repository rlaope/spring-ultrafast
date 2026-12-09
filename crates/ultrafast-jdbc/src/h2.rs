//! A build-time H2 script compiler and its embedded, in-memory SQLite executor.

mod script;
pub use script::{H2CompileError, H2Script, ScriptSource};

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::{DataAccessError, DatabaseDriver, DatabaseUrl, translate_sqlx};

/// The SQLite database lives for the lifetime of this pool and is shared by its clones.
/// Independent pools are deliberately isolated, even if their logical H2 names match.
#[derive(Clone, Debug)]
pub struct H2DataSource {
    pool: SqlitePool,
}

impl H2DataSource {
    pub async fn connect(url: &DatabaseUrl) -> Result<Self, DataAccessError> {
        if url.driver() != DatabaseDriver::H2 {
            return Err(DataAccessError::InvalidDataAccessResourceUsage(
                "H2DataSource requires a jdbc:h2:mem: URL".into(),
            ));
        }
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .map_err(|e| translate_sqlx("Connect H2 emulation", None, &e))?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Applies a precompiled script atomically. SQL engine errors retain the original resource
    /// and line instead of exposing only the transformed SQL.
    pub async fn initialize(&self, script: &H2Script) -> Result<(), DataAccessError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| translate_sqlx("Begin H2 initialization", None, &e))?;
        for stmt in &script.statements {
            sqlx::query(&stmt.sql)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    translate_sqlx(
                        &format!("H2 initialization at {}:{}", stmt.file, stmt.line),
                        Some(&stmt.sql),
                        &e,
                    )
                })?;
        }
        tx.commit()
            .await
            .map_err(|e| translate_sqlx("Commit H2 initialization", None, &e))
    }
}
