use std::path::{Path, PathBuf};

use sqlx::PgPool;

/// PostgreSQL scripts for Spring `@Sql`-style test setup and teardown.
#[derive(Clone, Copy, Debug)]
pub enum SqlScript<'a> {
    /// Spring: `@Sql(statements = ...)`.
    Inline(&'a str),
    /// Spring: `@Sql(scripts = ...)`, using a local UTF-8 filesystem resource.
    File(&'a Path),
}

/// Spring: `ScriptException` equivalent with the offending script's index.
#[derive(Debug, thiserror::Error)]
pub enum SqlError {
    /// Spring: an unreadable SQL script resource.
    #[error("could not read SQL script #{index} {path:?}: {source}")]
    Read {
        /// Zero-based script index as supplied to `run_sql`.
        index: usize,
        /// Path of the script resource.
        path: PathBuf,
        /// Underlying resource read failure.
        source: std::io::Error,
    },
    /// Spring: the isolated setup transaction could not begin or commit.
    #[error("SQL fixture transaction failed: {0}")]
    Transaction(#[source] sqlx::Error),
    /// Spring: `ScriptStatementFailedException` (PostgreSQL reports statement details).
    #[error("SQL script #{index} ({label}) failed: {source}")]
    Execute {
        /// Zero-based script index as supplied to `run_sql`.
        index: usize,
        /// File path or `inline`.
        label: String,
        /// PostgreSQL or connection failure.
        source: sqlx::Error,
    },
}

/// Spring: `SqlScriptsTestExecutionListener` with an isolated transaction, called explicitly.
/// Runs scripts in order on one PostgreSQL connection. Statements and quoting are parsed by
/// PostgreSQL, not split at semicolons. Use trusted fixture SQL without transaction-control
/// statements. Supply an isolated pool or schema; this helper does not manage schemas.
pub async fn run_sql(pool: &PgPool, scripts: &[SqlScript<'_>]) -> Result<(), SqlError> {
    if scripts.is_empty() {
        return Ok(());
    }
    let mut txn = pool.begin().await.map_err(SqlError::Transaction)?;
    for (index, script) in scripts.iter().enumerate() {
        let owned;
        let (sql, label) = match script {
            SqlScript::Inline(sql) => (*sql, "inline".to_owned()),
            SqlScript::File(path) => {
                owned = tokio::fs::read_to_string(path)
                    .await
                    .map_err(|source| SqlError::Read {
                        index,
                        path: path.to_path_buf(),
                        source,
                    })?;
                (owned.as_str(), path.display().to_string())
            }
        };
        sqlx::raw_sql(sql)
            .execute(&mut *txn)
            .await
            .map_err(|source| SqlError::Execute {
                index,
                label,
                source,
            })?;
    }
    txn.commit().await.map_err(SqlError::Transaction)
}
