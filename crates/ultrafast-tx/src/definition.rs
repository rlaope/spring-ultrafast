//! Transaction definitions: propagation, isolation, timeout, read-only.

use std::fmt;

use crate::error::TransactionError;

/// Spring: `org.springframework.transaction.annotation.Propagation` (and the
/// `TransactionDefinition.PROPAGATION_*` constants).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Propagation {
    /// Support a current transaction; create a new one if none exists (default).
    #[default]
    Required,
    /// Support a current transaction; execute non-transactionally if none exists.
    Supports,
    /// Support a current transaction; fail if none exists.
    Mandatory,
    /// Create a new transaction, suspending the current one if one exists.
    RequiresNew,
    /// Execute non-transactionally, suspending the current transaction if one exists.
    NotSupported,
    /// Execute non-transactionally; fail if a transaction exists.
    Never,
    /// Execute within a nested transaction (a savepoint) if a current transaction exists,
    /// otherwise behave like `Required`.
    Nested,
}

impl Propagation {
    /// All modes in Spring's constant order.
    pub const ALL: [Propagation; 7] = [
        Propagation::Required,
        Propagation::Supports,
        Propagation::Mandatory,
        Propagation::RequiresNew,
        Propagation::NotSupported,
        Propagation::Never,
        Propagation::Nested,
    ];

    /// Spring's integer constant (`PROPAGATION_REQUIRED = 0` ... `PROPAGATION_NESTED = 6`).
    pub fn code(self) -> i32 {
        self as i32
    }

    /// From Spring's integer constant.
    pub fn from_code(code: i32) -> Result<Self, TransactionError> {
        Propagation::ALL
            .into_iter()
            .find(|p| p.code() == code)
            .ok_or_else(|| {
                TransactionError::IllegalArgument(format!(
                    "Only values of propagation constants allowed: {code}"
                ))
            })
    }

    /// The constant name, e.g. `PROPAGATION_REQUIRES_NEW`.
    pub fn constant_name(self) -> &'static str {
        match self {
            Propagation::Required => "PROPAGATION_REQUIRED",
            Propagation::Supports => "PROPAGATION_SUPPORTS",
            Propagation::Mandatory => "PROPAGATION_MANDATORY",
            Propagation::RequiresNew => "PROPAGATION_REQUIRES_NEW",
            Propagation::NotSupported => "PROPAGATION_NOT_SUPPORTED",
            Propagation::Never => "PROPAGATION_NEVER",
            Propagation::Nested => "PROPAGATION_NESTED",
        }
    }

    /// Parses `PROPAGATION_X`, `X` or the camel-case enum name (`RequiresNew`).
    pub fn from_name(name: &str) -> Result<Self, TransactionError> {
        let n = name.trim();
        Propagation::ALL
            .into_iter()
            .find(|p| {
                let c = p.constant_name();
                n == c || n == &c["PROPAGATION_".len()..] || n == format!("{p:?}")
            })
            .ok_or_else(|| {
                TransactionError::IllegalArgument(format!(
                    "Only propagation behavior constants allowed: '{name}'"
                ))
            })
    }
}

/// Spring: `org.springframework.transaction.annotation.Isolation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Isolation {
    /// Use the default isolation level of the underlying datastore.
    #[default]
    Default,
    /// `READ UNCOMMITTED`.
    ReadUncommitted,
    /// `READ COMMITTED`.
    ReadCommitted,
    /// `REPEATABLE READ`.
    RepeatableRead,
    /// `SERIALIZABLE`.
    Serializable,
}

impl Isolation {
    /// All levels in Spring's constant order.
    pub const ALL: [Isolation; 5] = [
        Isolation::Default,
        Isolation::ReadUncommitted,
        Isolation::ReadCommitted,
        Isolation::RepeatableRead,
        Isolation::Serializable,
    ];

    /// Spring's integer constant (`ISOLATION_DEFAULT = -1`, JDBC levels otherwise).
    pub fn code(self) -> i32 {
        match self {
            Isolation::Default => -1,
            Isolation::ReadUncommitted => 1,
            Isolation::ReadCommitted => 2,
            Isolation::RepeatableRead => 4,
            Isolation::Serializable => 8,
        }
    }

    /// From Spring's integer constant.
    pub fn from_code(code: i32) -> Result<Self, TransactionError> {
        Isolation::ALL
            .into_iter()
            .find(|i| i.code() == code)
            .ok_or_else(|| {
                TransactionError::IllegalArgument(format!(
                    "Only values of isolation constants allowed: {code}"
                ))
            })
    }

    /// The constant name, e.g. `ISOLATION_READ_COMMITTED`.
    pub fn constant_name(self) -> &'static str {
        match self {
            Isolation::Default => "ISOLATION_DEFAULT",
            Isolation::ReadUncommitted => "ISOLATION_READ_UNCOMMITTED",
            Isolation::ReadCommitted => "ISOLATION_READ_COMMITTED",
            Isolation::RepeatableRead => "ISOLATION_REPEATABLE_READ",
            Isolation::Serializable => "ISOLATION_SERIALIZABLE",
        }
    }

    /// Parses `ISOLATION_X`, `X` or the camel-case enum name.
    pub fn from_name(name: &str) -> Result<Self, TransactionError> {
        let n = name.trim();
        Isolation::ALL
            .into_iter()
            .find(|i| {
                let c = i.constant_name();
                n == c || n == &c["ISOLATION_".len()..] || n == format!("{i:?}")
            })
            .ok_or_else(|| {
                TransactionError::IllegalArgument(format!(
                    "Only isolation constants allowed: '{name}'"
                ))
            })
    }

    /// The SQL clause for `SET TRANSACTION ISOLATION LEVEL ...`, `None` for `Default`.
    pub fn sql(self) -> Option<&'static str> {
        match self {
            Isolation::Default => None,
            Isolation::ReadUncommitted => Some("READ UNCOMMITTED"),
            Isolation::ReadCommitted => Some("READ COMMITTED"),
            Isolation::RepeatableRead => Some("REPEATABLE READ"),
            Isolation::Serializable => Some("SERIALIZABLE"),
        }
    }
}

/// Spring: `TransactionDefinition.TIMEOUT_DEFAULT`.
pub const TIMEOUT_DEFAULT: i32 = -1;
/// Spring: `DefaultTransactionDefinition.PREFIX_TIMEOUT`.
pub const PREFIX_TIMEOUT: &str = "timeout_";
/// Spring: `DefaultTransactionDefinition.READ_ONLY_MARKER`.
pub const READ_ONLY_MARKER: &str = "readOnly";

/// Spring: `org.springframework.transaction.support.DefaultTransactionDefinition`
/// (implements `TransactionDefinition`).
///
/// Equality follows Spring: two definitions are equal when their descriptions
/// (`Display`) are equal, so the name does not take part.
#[derive(Clone, Debug)]
pub struct TransactionDefinition {
    /// Propagation behavior.
    pub propagation: Propagation,
    /// Isolation level.
    pub isolation: Isolation,
    /// Timeout in seconds, [`TIMEOUT_DEFAULT`] for none.
    pub timeout: i32,
    /// Read-only hint.
    pub read_only: bool,
    /// Transaction name (Spring uses the method identification).
    pub name: Option<String>,
}

impl Default for TransactionDefinition {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl TransactionDefinition {
    /// Spring: `TransactionDefinition.withDefaults()`.
    pub fn with_defaults() -> Self {
        TransactionDefinition {
            propagation: Propagation::Required,
            isolation: Isolation::Default,
            timeout: TIMEOUT_DEFAULT,
            read_only: false,
            name: None,
        }
    }

    /// Spring: `new DefaultTransactionDefinition(propagationBehavior)`.
    pub fn new(propagation: Propagation) -> Self {
        TransactionDefinition {
            propagation,
            ..Self::with_defaults()
        }
    }

    /// Builder-style isolation.
    pub fn isolation(mut self, isolation: Isolation) -> Self {
        self.isolation = isolation;
        self
    }

    /// Builder-style timeout (seconds).
    pub fn timeout(mut self, secs: i32) -> Self {
        self.timeout = secs;
        self
    }

    /// Builder-style read-only flag.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Builder-style name.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Spring: `setPropagationBehaviorName`.
    pub fn set_propagation_behavior_name(&mut self, name: &str) -> Result<(), TransactionError> {
        if !name.starts_with("PROPAGATION_") {
            return Err(TransactionError::IllegalArgument(format!(
                "Only propagation behavior constants allowed: '{name}'"
            )));
        }
        self.propagation = Propagation::from_name(name)?;
        Ok(())
    }

    /// Spring: `setPropagationBehavior(int)`.
    pub fn set_propagation_behavior(&mut self, code: i32) -> Result<(), TransactionError> {
        self.propagation = Propagation::from_code(code)?;
        Ok(())
    }

    /// Spring: `setIsolationLevelName`.
    pub fn set_isolation_level_name(&mut self, name: &str) -> Result<(), TransactionError> {
        if !name.starts_with("ISOLATION_") {
            return Err(TransactionError::IllegalArgument(format!(
                "Only isolation constants allowed: '{name}'"
            )));
        }
        self.isolation = Isolation::from_name(name)?;
        Ok(())
    }

    /// Spring: `setIsolationLevel(int)`.
    pub fn set_isolation_level(&mut self, code: i32) -> Result<(), TransactionError> {
        self.isolation = Isolation::from_code(code)?;
        Ok(())
    }

    /// Spring: `setTimeout(int)`; rejects values below [`TIMEOUT_DEFAULT`].
    pub fn set_timeout(&mut self, secs: i32) -> Result<(), TransactionError> {
        if secs < TIMEOUT_DEFAULT {
            return Err(TransactionError::IllegalArgument(
                "Timeout must be a positive integer or TIMEOUT_DEFAULT".into(),
            ));
        }
        self.timeout = secs;
        Ok(())
    }
}

impl fmt::Display for TransactionDefinition {
    /// Spring: `DefaultTransactionDefinition#getDefinitionDescription`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{},{}",
            self.propagation.constant_name(),
            self.isolation.constant_name()
        )?;
        if self.timeout != TIMEOUT_DEFAULT {
            write!(f, ",{PREFIX_TIMEOUT}{}", self.timeout)?;
        }
        if self.read_only {
            write!(f, ",{READ_ONLY_MARKER}")?;
        }
        Ok(())
    }
}

impl PartialEq for TransactionDefinition {
    fn eq(&self, other: &Self) -> bool {
        self.to_string() == other.to_string()
    }
}
