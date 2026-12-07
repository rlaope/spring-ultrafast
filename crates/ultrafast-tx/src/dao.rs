//! Spring's `org.springframework.dao` package (it ships in spring-tx): the
//! `DataAccessException` hierarchy and `DataAccessUtils`.

use std::fmt::Display;
use std::sync::Arc;

use crate::error::SharedError;

/// Spring: `org.springframework.dao.DataAccessException` and its subclasses, flattened into one
/// enum. `Display` starts with the Spring exception name. [`DataAccessError::is_a`] answers
/// Spring's `instanceof` questions along the original hierarchy.
#[derive(Clone, Debug, thiserror::Error)]
pub enum DataAccessError {
    /// Spring: `BadSqlGrammarException` (SQLSTATE class 07, 21, 2A, 37, 42, 65).
    #[error("BadSqlGrammarException: {task}; bad SQL grammar [{sql}]: {message}")]
    BadSqlGrammar {
        /// What was being done.
        task: String,
        /// The offending SQL.
        sql: String,
        /// Driver message.
        message: String,
        /// SQLSTATE.
        sql_state: Option<String>,
    },
    /// Spring: `DuplicateKeyException`.
    #[error("DuplicateKeyException: {0}")]
    DuplicateKey(String),
    /// Spring: `DataIntegrityViolationException`.
    #[error("DataIntegrityViolationException: {0}")]
    DataIntegrityViolation(String),
    /// Spring: `CannotAcquireLockException`.
    #[error("CannotAcquireLockException: {0}")]
    CannotAcquireLock(String),
    /// Spring: `PessimisticLockingFailureException`.
    #[error("PessimisticLockingFailureException: {0}")]
    PessimisticLockingFailure(String),
    /// Spring: `QueryTimeoutException`.
    #[error("QueryTimeoutException: {0}")]
    QueryTimeout(String),
    /// Spring: `DataAccessResourceFailureException`.
    #[error("DataAccessResourceFailureException: {0}")]
    DataAccessResourceFailure(String),
    /// Spring: `TransientDataAccessResourceException`.
    #[error("TransientDataAccessResourceException: {0}")]
    TransientDataAccessResource(String),
    /// Spring: `CannotGetJdbcConnectionException`.
    #[error("CannotGetJdbcConnectionException: {0}")]
    CannotGetJdbcConnection(String),
    /// Spring: `EmptyResultDataAccessException` (expected 1, actual 0).
    #[error("EmptyResultDataAccessException: Incorrect result size: expected {expected}, actual 0")]
    EmptyResult {
        /// Expected size.
        expected: usize,
    },
    /// Spring: `IncorrectResultSizeDataAccessException`.
    #[error(
        "IncorrectResultSizeDataAccessException: Incorrect result size: expected {expected}{}",
        actual.map(|a| format!(", actual {a}")).unwrap_or_default()
    )]
    IncorrectResultSize {
        /// Expected size.
        expected: usize,
        /// Actual size, when known.
        actual: Option<usize>,
    },
    /// Spring: `TypeMismatchDataAccessException`.
    #[error("TypeMismatchDataAccessException: {0}")]
    TypeMismatch(String),
    /// Spring: `DataRetrievalFailureException`.
    #[error("DataRetrievalFailureException: {0}")]
    DataRetrievalFailure(String),
    /// Spring: `InvalidResultSetAccessException`.
    #[error("InvalidResultSetAccessException: {0}")]
    InvalidResultSetAccess(String),
    /// Spring: `InvalidDataAccessApiUsageException`.
    #[error("InvalidDataAccessApiUsageException: {0}")]
    InvalidDataAccessApiUsage(String),
    /// Spring: `InvalidDataAccessResourceUsageException`.
    #[error("InvalidDataAccessResourceUsageException: {0}")]
    InvalidDataAccessResourceUsage(String),
    /// Spring: `UncategorizedSQLException`.
    #[error("UncategorizedSQLException: {task}; SQL [{sql}]; {message}")]
    UncategorizedSql {
        /// What was being done.
        task: String,
        /// The SQL.
        sql: String,
        /// Driver message.
        message: String,
        /// SQLSTATE.
        sql_state: Option<String>,
    },
    /// Spring: `UncategorizedDataAccessException` for any other cause.
    #[error("UncategorizedDataAccessException: {message}")]
    Uncategorized {
        /// Message.
        message: String,
        /// Cause.
        #[source]
        source: Option<SharedError>,
    },
}

impl DataAccessError {
    /// The Spring exception class simple name.
    pub fn spring_name(&self) -> &'static str {
        use DataAccessError::*;
        match self {
            BadSqlGrammar { .. } => "BadSqlGrammarException",
            DuplicateKey(_) => "DuplicateKeyException",
            DataIntegrityViolation(_) => "DataIntegrityViolationException",
            CannotAcquireLock(_) => "CannotAcquireLockException",
            PessimisticLockingFailure(_) => "PessimisticLockingFailureException",
            QueryTimeout(_) => "QueryTimeoutException",
            DataAccessResourceFailure(_) => "DataAccessResourceFailureException",
            TransientDataAccessResource(_) => "TransientDataAccessResourceException",
            CannotGetJdbcConnection(_) => "CannotGetJdbcConnectionException",
            EmptyResult { .. } => "EmptyResultDataAccessException",
            IncorrectResultSize { .. } => "IncorrectResultSizeDataAccessException",
            TypeMismatch(_) => "TypeMismatchDataAccessException",
            DataRetrievalFailure(_) => "DataRetrievalFailureException",
            InvalidResultSetAccess(_) => "InvalidResultSetAccessException",
            InvalidDataAccessApiUsage(_) => "InvalidDataAccessApiUsageException",
            InvalidDataAccessResourceUsage(_) => "InvalidDataAccessResourceUsageException",
            UncategorizedSql { .. } => "UncategorizedSQLException",
            Uncategorized { .. } => "UncategorizedDataAccessException",
        }
    }

    /// The Spring superclasses of this error, most specific first (excluding the class
    /// itself), up to `DataAccessException`.
    pub fn spring_superclasses(&self) -> &'static [&'static str] {
        use DataAccessError::*;
        match self {
            BadSqlGrammar { .. } => &[
                "InvalidDataAccessResourceUsageException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            DuplicateKey(_) => &[
                "DataIntegrityViolationException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            DataIntegrityViolation(_) => {
                &["NonTransientDataAccessException", "DataAccessException"]
            }
            CannotAcquireLock(_) => &[
                "PessimisticLockingFailureException",
                "ConcurrencyFailureException",
                "TransientDataAccessException",
                "DataAccessException",
            ],
            PessimisticLockingFailure(_) => &[
                "ConcurrencyFailureException",
                "TransientDataAccessException",
                "DataAccessException",
            ],
            QueryTimeout(_) => &["TransientDataAccessException", "DataAccessException"],
            DataAccessResourceFailure(_) => &[
                "NonTransientDataAccessResourceException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            TransientDataAccessResource(_) => {
                &["TransientDataAccessException", "DataAccessException"]
            }
            CannotGetJdbcConnection(_) => &[
                "DataAccessResourceFailureException",
                "NonTransientDataAccessResourceException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            EmptyResult { .. } => &[
                "IncorrectResultSizeDataAccessException",
                "DataRetrievalFailureException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            IncorrectResultSize { .. } => &[
                "DataRetrievalFailureException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            TypeMismatch(_) => &[
                "InvalidDataAccessResourceUsageException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            DataRetrievalFailure(_) => &["NonTransientDataAccessException", "DataAccessException"],
            InvalidResultSetAccess(_) => &[
                "InvalidDataAccessResourceUsageException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            InvalidDataAccessApiUsage(_) => {
                &["NonTransientDataAccessException", "DataAccessException"]
            }
            InvalidDataAccessResourceUsage(_) => {
                &["NonTransientDataAccessException", "DataAccessException"]
            }
            UncategorizedSql { .. } => &[
                "UncategorizedDataAccessException",
                "NonTransientDataAccessException",
                "DataAccessException",
            ],
            Uncategorized { .. } => &["NonTransientDataAccessException", "DataAccessException"],
        }
    }

    /// Spring `instanceof`: whether this error is the named Spring class or a subclass.
    pub fn is_a(&self, spring_class: &str) -> bool {
        self.spring_name() == spring_class || self.spring_superclasses().contains(&spring_class)
    }

    /// Spring: `IncorrectResultSizeDataAccessException#getExpectedSize`.
    pub fn expected_size(&self) -> Option<usize> {
        match self {
            DataAccessError::EmptyResult { expected } => Some(*expected),
            DataAccessError::IncorrectResultSize { expected, .. } => Some(*expected),
            _ => None,
        }
    }

    /// Spring: `IncorrectResultSizeDataAccessException#getActualSize` (`-1` unknown -> `None`).
    pub fn actual_size(&self) -> Option<usize> {
        match self {
            DataAccessError::EmptyResult { .. } => Some(0),
            DataAccessError::IncorrectResultSize { actual, .. } => *actual,
            _ => None,
        }
    }

    /// `UncategorizedDataAccessException` wrapping any error.
    pub fn uncategorized(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        DataAccessError::Uncategorized {
            message: message.into(),
            source: Some(Arc::new(source)),
        }
    }

    /// SQLSTATE carried by the error, when known.
    pub fn sql_state(&self) -> Option<&str> {
        match self {
            DataAccessError::BadSqlGrammar { sql_state, .. }
            | DataAccessError::UncategorizedSql { sql_state, .. } => sql_state.as_deref(),
            _ => None,
        }
    }
}

fn size(expected: usize, actual: usize) -> DataAccessError {
    if actual == 0 {
        DataAccessError::EmptyResult { expected }
    } else {
        DataAccessError::IncorrectResultSize {
            expected,
            actual: Some(actual),
        }
    }
}

/// A result element as seen by `DataAccessUtils`: `None` plays Java's `null`.
///
/// Implemented for `Option<T>` (nullable) and plain values (never null).
pub trait ResultValue {
    /// The non-null value type.
    type Value: Clone;
    /// The value, `None` for SQL `NULL`.
    fn value(&self) -> Option<&Self::Value>;
}

impl<T: Clone> ResultValue for Option<T> {
    type Value = T;
    fn value(&self) -> Option<&T> {
        self.as_ref()
    }
}

macro_rules! plain_result_value {
    ($($t:ty),*) => {$(
        impl ResultValue for $t {
            type Value = $t;
            fn value(&self) -> Option<&$t> { Some(self) }
        }
    )*};
}
plain_result_value!(
    i8,
    i16,
    i32,
    i64,
    u8,
    u16,
    u32,
    u64,
    f32,
    f64,
    bool,
    String,
    &'static str
);

/// Numeric access for `int_result` / `long_result` (Spring: `Number` check).
pub trait AsNumber {
    /// The value as `i64`, `None` if it is not a number.
    fn as_i64(&self) -> Option<i64>;
}
macro_rules! num {
    ($($t:ty),*) => {$( impl AsNumber for $t { fn as_i64(&self) -> Option<i64> { i64::try_from(*self).ok() } } )*};
}
num!(i8, i16, i32, i64, u8, u16, u32, u64);
impl AsNumber for String {
    fn as_i64(&self) -> Option<i64> {
        None
    }
}
impl AsNumber for &'static str {
    fn as_i64(&self) -> Option<i64> {
        None
    }
}

/// Spring: `org.springframework.dao.support.DataAccessUtils`.
pub struct DataAccessUtils;

impl DataAccessUtils {
    /// Spring: `singleResult(Collection)`: `None` for empty (or a null element), error for > 1.
    pub fn single_result<R: ResultValue>(
        results: &[R],
    ) -> Result<Option<R::Value>, DataAccessError> {
        match results.len() {
            0 => Ok(None),
            1 => Ok(results[0].value().cloned()),
            n => Err(size(1, n)),
        }
    }

    /// Spring: `singleResult(Iterator)` / `singleResult(Stream)`: stops after the second
    /// element, so the actual size is unknown.
    pub fn single_result_iter<R: ResultValue>(
        mut results: impl Iterator<Item = R>,
    ) -> Result<Option<R::Value>, DataAccessError> {
        let first = results.next();
        if results.next().is_some() {
            return Err(DataAccessError::IncorrectResultSize {
                expected: 1,
                actual: None,
            });
        }
        Ok(first.and_then(|r| r.value().cloned()))
    }

    /// Spring: `optionalResult(Collection)`.
    pub fn optional_result<R: ResultValue>(
        results: &[R],
    ) -> Result<Option<R::Value>, DataAccessError> {
        Self::single_result(results)
    }

    /// Spring: `optionalResult(Iterator)`.
    pub fn optional_result_iter<R: ResultValue>(
        results: impl Iterator<Item = R>,
    ) -> Result<Option<R::Value>, DataAccessError> {
        Self::single_result_iter(results)
    }

    /// Spring: `requiredSingleResult`: exactly one non-null element.
    pub fn required_single_result<R: ResultValue>(
        results: &[R],
    ) -> Result<R::Value, DataAccessError> {
        match results.len() {
            1 => results[0].value().cloned().ok_or_else(|| {
                DataAccessError::TypeMismatch("Result contains a single null value".into())
            }),
            n => Err(size(1, n)),
        }
    }

    /// Spring: `uniqueResult`: all elements must be the same (Java: identity; here:
    /// equality).
    pub fn unique_result<R: ResultValue>(results: &[R]) -> Result<Option<R::Value>, DataAccessError>
    where
        R::Value: PartialEq,
    {
        let Some(first) = results.first() else {
            return Ok(None);
        };
        if results.iter().any(|r| r.value() != first.value()) {
            return Err(size(1, results.len()));
        }
        Ok(first.value().cloned())
    }

    /// Spring: `requiredUniqueResult`.
    pub fn required_unique_result<R: ResultValue>(
        results: &[R],
    ) -> Result<R::Value, DataAccessError>
    where
        R::Value: PartialEq,
    {
        if results.is_empty() {
            return Err(size(1, 0));
        }
        Self::unique_result(results)?.ok_or_else(|| {
            DataAccessError::TypeMismatch("Result contains a single null value".into())
        })
    }

    /// Spring: `objectResult(results, String.class)`: the unique result's string form.
    pub fn string_result<R: ResultValue>(results: &[R]) -> Result<String, DataAccessError>
    where
        R::Value: PartialEq + Display,
    {
        Ok(Self::required_unique_result(results)?.to_string())
    }

    /// Spring: `longResult`.
    pub fn long_result<R: ResultValue>(results: &[R]) -> Result<i64, DataAccessError>
    where
        R::Value: PartialEq + AsNumber,
    {
        Self::required_unique_result(results)?
            .as_i64()
            .ok_or_else(|| DataAccessError::TypeMismatch("Result object is not a number".into()))
    }

    /// Spring: `intResult`.
    pub fn int_result<R: ResultValue>(results: &[R]) -> Result<i32, DataAccessError>
    where
        R::Value: PartialEq + AsNumber,
    {
        let v = Self::long_result(results)?;
        i32::try_from(v)
            .map_err(|_| DataAccessError::TypeMismatch(format!("{v} does not fit an int")))
    }

    /// Spring: `translateIfNecessary(RuntimeException, PersistenceExceptionTranslator)`.
    pub fn translate_if_necessary<E>(
        error: E,
        translator: &dyn PersistenceExceptionTranslator<E>,
    ) -> Result<DataAccessError, E> {
        match translator.translate_exception_if_possible(&error) {
            Some(t) => Ok(t),
            None => Err(error),
        }
    }
}

/// Spring: `org.springframework.dao.support.PersistenceExceptionTranslator`.
pub trait PersistenceExceptionTranslator<E>: Send + Sync {
    /// Translate if this translator knows the error, `None` otherwise.
    fn translate_exception_if_possible(&self, e: &E) -> Option<DataAccessError>;
}

impl DataAccessError {
    /// Spring: `getMessage()` (the `Display` text without the leading exception name).
    pub fn message(&self) -> String {
        let s = self.to_string();
        match s.split_once(": ") {
            Some((_, m)) => m.to_string(),
            None => s,
        }
    }
}
