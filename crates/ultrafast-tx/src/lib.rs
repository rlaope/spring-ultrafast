//! Replaces Spring Framework's `spring-tx` module.
//!
//! Transaction management: [`PlatformTransactionManager`] (with Spring's propagation engine
//! in [`TransactionManagerSpi`]), [`TransactionTemplate`], `#[transactional]` with all seven
//! propagation modes, isolation levels, read-only, timeout and rollback rules, and
//! [`TransactionSynchronization`] callbacks.
//!
//! Transaction state is carried in a tokio task-local (Spring: thread-locals in
//! `TransactionSynchronizationManager`), see [`sync`].
//!
//! ```text
//! use ultrafast_tx::transactional;
//!
//! #[transactional(propagation = "REQUIRES_NEW", rollback_for(MyError))]
//! async fn transfer(&self, from: i64, to: i64) -> Result<(), MyError> { ... }
//! ```
//!
//! The DataSource-backed manager lives in `ultrafast-jdbc` (`DataSourceTransactionManager`).

pub mod dao;
pub mod definition;
pub mod error;
pub mod interceptor;
pub mod manager;
pub mod registry;
pub mod rules;
pub mod status;
pub mod sync;

pub use dao::{DataAccessError, DataAccessUtils, PersistenceExceptionTranslator};
pub use definition::{Isolation, Propagation, TIMEOUT_DEFAULT, TransactionDefinition};
pub use error::TransactionError;
pub use interceptor::{
    TransactionTemplate, TxError, current_transaction_attribute, current_transaction_status,
    invoke_within_transaction, invoke_within_transaction_infallible,
};
pub use manager::{
    BoxFuture, ManagerFlags, ManagerSettings, PlatformTransactionManager, SynchronizationMode,
    TransactionExecutionListener, TransactionManagerSpi,
};
pub use registry::{
    SharedTransactionManager, TransactionManagerPostProcessor, determine_transaction_manager,
    register_transaction_manager, with_transaction_context, with_transaction_manager,
};
pub use rules::{ExceptionClass, RollbackRule, Thrown, TransactionAttribute};
pub use status::{Savepoint, SuspendedObject, TransactionObject, TransactionStatus, TxObject};
pub use sync::{CompletionStatus, ResourceKey, TransactionSynchronization, detached, scoped};

/// Spring: `@Transactional`. See the crate docs and `ultrafast_tx_macros::transactional`.
pub use ultrafast_tx_macros::transactional;

/// Items used by the `#[transactional]` expansion. Not public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::definition::{Isolation, Propagation, TransactionDefinition};
    pub use crate::interceptor::{__panic_on_error, __transactional};
    pub use crate::rules::{Probe, ProbeAny, ProbeAsRef, ProbeDyn, ProbeDynSendSync, ProbeError};
    pub use crate::rules::{RollbackRule, TransactionAttribute};
    pub use std::sync::LazyLock;

    /// Pins the output type of the method body future (so `?` infers its error type).
    pub fn typed<R, F: core::future::Future<Output = R>>(f: F) -> F {
        f
    }
}
