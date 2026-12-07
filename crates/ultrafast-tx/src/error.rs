//! Spring's `TransactionException` hierarchy.

use std::sync::Arc;

/// A shared, cloneable error source.
pub type SharedError = Arc<dyn std::error::Error + Send + Sync>;

/// Spring: `org.springframework.transaction.TransactionException` and its subclasses.
///
/// `Display` starts with the Spring exception name, like the rest of spring-ultrafast.
#[derive(Clone, Debug, thiserror::Error)]
pub enum TransactionError {
    /// Spring: `IllegalTransactionStateException`.
    #[error("IllegalTransactionStateException: {0}")]
    IllegalTransactionState(String),
    /// Spring: `CannotCreateTransactionException`.
    #[error("CannotCreateTransactionException: {message}")]
    CannotCreateTransaction {
        /// Message.
        message: String,
        /// Cause.
        #[source]
        source: Option<SharedError>,
    },
    /// Spring: `NestedTransactionNotSupportedException`.
    #[error("NestedTransactionNotSupportedException: {0}")]
    NestedTransactionNotSupported(String),
    /// Spring: `TransactionSuspensionNotSupportedException`.
    #[error("TransactionSuspensionNotSupportedException: {0}")]
    TransactionSuspensionNotSupported(String),
    /// Spring: `UnexpectedRollbackException`.
    #[error("UnexpectedRollbackException: {0}")]
    UnexpectedRollback(String),
    /// Spring: `TransactionSystemException` (commit/rollback failure in the resource).
    #[error("TransactionSystemException: {message}")]
    TransactionSystem {
        /// Message.
        message: String,
        /// Cause.
        #[source]
        source: Option<SharedError>,
    },
    /// Spring: `TransactionTimedOutException`.
    #[error("TransactionTimedOutException: {0}")]
    TransactionTimedOut(String),
    /// Spring: `InvalidTimeoutException`.
    #[error("InvalidTimeoutException: {message} (timeout {timeout})")]
    InvalidTimeout {
        /// Message.
        message: String,
        /// The rejected timeout.
        timeout: i32,
    },
    /// Spring: `InvalidIsolationLevelException`.
    #[error("InvalidIsolationLevelException: {0}")]
    InvalidIsolationLevel(String),
    /// Spring: `NoTransactionException`.
    #[error("NoTransactionException: {0}")]
    NoTransaction(String),
    /// Spring: `TransactionUsageException`.
    #[error("TransactionUsageException: {0}")]
    TransactionUsage(String),
    /// Spring: `NoSuchBeanDefinitionException` / `IllegalStateException` raised when no
    /// `TransactionManager` can be determined for a `@Transactional` method.
    #[error("{0}")]
    NoTransactionManager(String),
    /// Spring: `IllegalArgumentException` from a setter or parser.
    #[error("IllegalArgumentException: {0}")]
    IllegalArgument(String),
    /// Spring: `IllegalStateException` (e.g. synchronization not active).
    #[error("IllegalStateException: {0}")]
    IllegalState(String),
}

impl TransactionError {
    /// `CannotCreateTransactionException` with a cause.
    pub fn cannot_create(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        TransactionError::CannotCreateTransaction {
            message: message.into(),
            source: Some(Arc::new(source)),
        }
    }

    /// `TransactionSystemException` with a cause.
    pub fn system(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        TransactionError::TransactionSystem {
            message: message.into(),
            source: Some(Arc::new(source)),
        }
    }

    /// `TransactionSystemException` without a cause.
    pub fn system_msg(message: impl Into<String>) -> Self {
        TransactionError::TransactionSystem {
            message: message.into(),
            source: None,
        }
    }

    /// The Spring exception class simple name.
    pub fn spring_name(&self) -> &'static str {
        match self {
            TransactionError::IllegalTransactionState(_) => "IllegalTransactionStateException",
            TransactionError::CannotCreateTransaction { .. } => "CannotCreateTransactionException",
            TransactionError::NestedTransactionNotSupported(_) => {
                "NestedTransactionNotSupportedException"
            }
            TransactionError::TransactionSuspensionNotSupported(_) => {
                "TransactionSuspensionNotSupportedException"
            }
            TransactionError::UnexpectedRollback(_) => "UnexpectedRollbackException",
            TransactionError::TransactionSystem { .. } => "TransactionSystemException",
            TransactionError::TransactionTimedOut(_) => "TransactionTimedOutException",
            TransactionError::InvalidTimeout { .. } => "InvalidTimeoutException",
            TransactionError::InvalidIsolationLevel(_) => "InvalidIsolationLevelException",
            TransactionError::NoTransaction(_) => "NoTransactionException",
            TransactionError::TransactionUsage(_) => "TransactionUsageException",
            TransactionError::NoTransactionManager(_) => "NoSuchBeanDefinitionException",
            TransactionError::IllegalArgument(_) => "IllegalArgumentException",
            TransactionError::IllegalState(_) => "IllegalStateException",
        }
    }
}

impl From<TransactionError> for crate::dao::DataAccessError {
    /// A `TransactionException` surfacing through a data access call.
    fn from(e: TransactionError) -> Self {
        crate::dao::DataAccessError::uncategorized(e.to_string(), e)
    }
}
