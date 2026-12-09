//! Spring's `SQLStateSQLExceptionTranslator`: SQLSTATE (and vendor error code) to the
//! `DataAccessException` hierarchy.

use ultrafast_tx::DataAccessError;

const BAD_SQL_GRAMMAR_CODES: &[&str] = &["07", "21", "2A", "37", "42", "65"];
const DATA_INTEGRITY_VIOLATION_CODES: &[&str] = &["01", "02", "22", "23", "27", "44"];
const PESSIMISTIC_LOCKING_FAILURE_CODES: &[&str] = &["40", "61"];
const DATA_ACCESS_RESOURCE_FAILURE_CODES: &[&str] = &["08", "53", "54", "57", "58"];
const TRANSIENT_DATA_ACCESS_RESOURCE_CODES: &[&str] = &["JW", "JZ", "S1"];
const DUPLICATE_KEY_ERROR_CODES: &[i32] = &[1, 301, 1062, 2601, 2627, -239, -268];

/// The driver-level facts about a failed statement (Spring: `SQLException` with
/// `getSQLState`, `getErrorCode`, `getNextException`, and the class name).
#[derive(Clone, Debug, Default)]
pub struct SqlError {
    /// SQLSTATE.
    pub sql_state: Option<String>,
    /// Vendor error code.
    pub error_code: i32,
    /// Driver message.
    pub message: String,
    /// Whether this is a `BatchUpdateException`.
    pub batch: bool,
    /// The chained exception (`getNextException`).
    pub next: Option<Box<SqlError>>,
    /// Driver exception class name (MySQL timeouts are recognized by name).
    pub class_name: Option<String>,
}

impl SqlError {
    /// A plain `SQLException(reason, sqlState, vendorCode)`.
    pub fn new(message: impl Into<String>, sql_state: Option<&str>, error_code: i32) -> Self {
        SqlError {
            sql_state: sql_state.map(str::to_string),
            error_code,
            message: message.into(),
            ..Default::default()
        }
    }

    /// From an sqlx error.
    pub fn from_sqlx(e: &sqlx::Error) -> Self {
        match e {
            sqlx::Error::Database(db) => SqlError {
                sql_state: db.code().map(|c| c.into_owned()),
                error_code: db
                    .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
                    .map_or(0, |error| i32::from(error.number())),
                message: db.message().to_string(),
                ..Default::default()
            },
            sqlx::Error::PoolTimedOut => SqlError {
                sql_state: Some("08001".into()),
                message: "pool timed out while waiting for an open connection".into(),
                ..Default::default()
            },
            sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::PoolClosed => SqlError {
                sql_state: Some("08006".into()),
                message: e.to_string(),
                ..Default::default()
            },
            other => SqlError {
                message: other.to_string(),
                ..Default::default()
            },
        }
    }
}

/// Spring: `SQLExceptionTranslator`.
pub trait SqlExceptionTranslator: Send + Sync {
    /// Spring: `translate(task, sql, ex)`; `None` if it cannot classify the error.
    fn translate(&self, task: &str, sql: Option<&str>, ex: &SqlError) -> Option<DataAccessError>;
}

/// Spring: `org.springframework.jdbc.support.SQLStateSQLExceptionTranslator`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SqlStateSqlExceptionTranslator;

fn build_message(task: &str, sql: Option<&str>, ex: &SqlError) -> String {
    match sql {
        Some(s) => format!("{task}; SQL [{s}]; {}", ex.message),
        None => format!("{task}; {}", ex.message),
    }
}

/// Spring: `SQLStateSQLExceptionTranslator.indicatesDuplicateKey`.
pub fn indicates_duplicate_key(sql_state: Option<&str>, error_code: i32) -> bool {
    sql_state == Some("23505")
        || (sql_state == Some("23000") && DUPLICATE_KEY_ERROR_CODES.contains(&error_code))
}

impl SqlExceptionTranslator for SqlStateSqlExceptionTranslator {
    fn translate(&self, task: &str, sql: Option<&str>, ex: &SqlError) -> Option<DataAccessError> {
        let mut sql_ex = ex;
        let sql_state = if ex.batch {
            if let Some(n) = &ex.next
                && n.sql_state.is_some()
            {
                sql_ex = n;
            }
            sql_ex.sql_state.clone()
        } else {
            ex.sql_state
                .clone()
                .or_else(|| ex.next.as_ref().and_then(|n| n.sql_state.clone()))
        };
        if let Some(state) = sql_state.as_deref().filter(|s| s.len() >= 2) {
            let class = &state[..2];
            let msg = || build_message(task, sql, sql_ex);
            if BAD_SQL_GRAMMAR_CODES.contains(&class) {
                return Some(DataAccessError::BadSqlGrammar {
                    task: task.into(),
                    sql: sql.unwrap_or("").into(),
                    message: ex.message.clone(),
                    sql_state: Some(state.into()),
                });
            } else if DATA_INTEGRITY_VIOLATION_CODES.contains(&class) {
                if indicates_duplicate_key(Some(state), sql_ex.error_code) {
                    return Some(DataAccessError::DuplicateKey(msg()));
                }
                return Some(DataAccessError::DataIntegrityViolation(msg()));
            } else if PESSIMISTIC_LOCKING_FAILURE_CODES.contains(&class) {
                if state == "40001" {
                    return Some(DataAccessError::CannotAcquireLock(msg()));
                }
                return Some(DataAccessError::PessimisticLockingFailure(msg()));
            } else if DATA_ACCESS_RESOURCE_FAILURE_CODES.contains(&class) {
                if state == "57014" {
                    return Some(DataAccessError::QueryTimeout(msg()));
                }
                return Some(DataAccessError::DataAccessResourceFailure(msg()));
            } else if TRANSIENT_DATA_ACCESS_RESOURCE_CODES.contains(&class) {
                return Some(DataAccessError::TransientDataAccessResource(msg()));
            }
        }
        if sql_ex
            .class_name
            .as_deref()
            .is_some_and(|n| n.contains("Timeout"))
        {
            return Some(DataAccessError::QueryTimeout(build_message(
                task, sql, sql_ex,
            )));
        }
        None
    }
}

/// Translates or falls back to `UncategorizedSQLException`
/// (Spring: `AbstractFallbackSQLExceptionTranslator#translate`).
pub fn translate(
    translator: &dyn SqlExceptionTranslator,
    task: &str,
    sql: Option<&str>,
    ex: &SqlError,
) -> DataAccessError {
    translator
        .translate(task, sql, ex)
        .unwrap_or_else(|| DataAccessError::UncategorizedSql {
            task: task.into(),
            sql: sql.unwrap_or("").into(),
            message: ex.message.clone(),
            sql_state: ex.sql_state.clone(),
        })
}

/// Translates an sqlx error with the default translator.
pub fn translate_sqlx(task: &str, sql: Option<&str>, e: &sqlx::Error) -> DataAccessError {
    match e {
        sqlx::Error::RowNotFound => DataAccessError::EmptyResult { expected: 1 },
        sqlx::Error::ColumnNotFound(c) => {
            DataAccessError::InvalidResultSetAccess(format!("column not found: {c}"))
        }
        sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => {
            DataAccessError::TypeMismatch(e.to_string())
        }
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
            DataAccessError::CannotGetJdbcConnection(format!(
                "Failed to obtain JDBC Connection: {e}"
            ))
        }
        _ => translate(
            &SqlStateSqlExceptionTranslator,
            task,
            sql,
            &SqlError::from_sqlx(e),
        ),
    }
}
