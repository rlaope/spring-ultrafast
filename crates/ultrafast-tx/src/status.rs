//! `TransactionStatus` (Spring: `DefaultTransactionStatus`).

use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::definition::Isolation;
use crate::sync::TransactionSynchronization;

/// A transaction object created by a transaction manager's `do_get_transaction`.
///
/// Spring: the opaque `Object transaction` of `AbstractPlatformTransactionManager`, plus
/// `SmartTransactionObject` for the global rollback-only flag.
pub trait TransactionObject: Send + Sync + 'static {
    /// Spring: `SmartTransactionObject#isRollbackOnly` (global rollback-only marker, e.g. set
    /// on the shared connection holder by a participating transaction).
    fn is_rollback_only(&self) -> bool {
        false
    }
    /// Spring: `SmartTransactionObject#flush`.
    fn flush(&self) {}
    /// Downcasting support.
    fn as_any(&self) -> &dyn Any;
}

/// Shared transaction object.
pub type TxObject = Arc<dyn TransactionObject>;
/// Suspended resources returned by `do_suspend`.
pub type SuspendedObject = Box<dyn Any + Send + Sync>;
/// A savepoint created by the manager (Spring: `Object savepoint`).
pub type Savepoint = Box<dyn Any + Send + Sync>;

/// Spring: `AbstractPlatformTransactionManager.SuspendedResourcesHolder`.
pub struct SuspendedResourcesHolder {
    pub(crate) resources: Option<SuspendedObject>,
    pub(crate) synchronizations: Option<Vec<Arc<dyn TransactionSynchronization>>>,
    pub(crate) name: Option<String>,
    pub(crate) read_only: bool,
    pub(crate) isolation: Option<Isolation>,
    pub(crate) was_active: bool,
}

/// Spring: `org.springframework.transaction.support.DefaultTransactionStatus`
/// (`TransactionStatus` + `SavepointManager` state).
///
/// Handed to `TransactionTemplate` callbacks and returned by `get_transaction`; flags use
/// interior mutability so a shared `&TransactionStatus` can be marked rollback-only.
pub struct TransactionStatus {
    pub(crate) name: Option<String>,
    pub(crate) transaction: Option<TxObject>,
    pub(crate) new_transaction: bool,
    pub(crate) new_synchronization: bool,
    pub(crate) nested: bool,
    pub(crate) read_only: bool,
    pub(crate) suspended: Mutex<Option<SuspendedResourcesHolder>>,
    pub(crate) rollback_only: AtomicBool,
    pub(crate) completed: AtomicBool,
    pub(crate) savepoint: Mutex<Option<Savepoint>>,
}

impl TransactionStatus {
    /// Spring: `new DefaultTransactionStatus(...)`, for transaction managers that implement
    /// [`crate::PlatformTransactionManager`] directly instead of through
    /// [`crate::TransactionManagerSpi`].
    pub fn new(
        name: Option<String>,
        transaction: Option<TxObject>,
        new_transaction: bool,
        new_synchronization: bool,
        nested: bool,
        read_only: bool,
    ) -> Self {
        TransactionStatus {
            name,
            transaction,
            new_transaction,
            new_synchronization,
            nested,
            read_only,
            suspended: Mutex::new(None),
            rollback_only: AtomicBool::new(false),
            completed: AtomicBool::new(false),
            savepoint: Mutex::new(None),
        }
    }

    /// Marks the status completed (for direct `PlatformTransactionManager` impls).
    pub fn set_completed(&self) {
        self.completed.store(true, Ordering::SeqCst);
    }

    /// Spring: `getTransactionName`.
    pub fn transaction_name(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    /// Spring: `hasTransaction` (an actual transaction object exists).
    pub fn has_transaction(&self) -> bool {
        self.transaction.is_some()
    }

    /// Spring: `getTransaction`.
    pub fn transaction(&self) -> Option<&TxObject> {
        self.transaction.as_ref()
    }

    /// Typed access to the transaction object.
    pub fn transaction_as<T: 'static>(&self) -> Option<&T> {
        self.transaction
            .as_ref()
            .and_then(|t| t.as_any().downcast_ref::<T>())
    }

    /// Spring: `isNewTransaction` (an actual new transaction, not participation).
    pub fn is_new_transaction(&self) -> bool {
        self.has_transaction() && self.new_transaction
    }

    /// Spring: `isNewSynchronization`.
    pub fn is_new_synchronization(&self) -> bool {
        self.new_synchronization
    }

    /// Spring: `isNested`.
    pub fn is_nested(&self) -> bool {
        self.nested
    }

    /// Spring: `isReadOnly`.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Spring: `setRollbackOnly` (local marker; the outermost scope rolls back).
    pub fn set_rollback_only(&self) {
        self.rollback_only.store(true, Ordering::SeqCst);
    }

    /// Spring: `isLocalRollbackOnly`.
    pub fn is_local_rollback_only(&self) -> bool {
        self.rollback_only.load(Ordering::SeqCst)
    }

    /// Spring: `isGlobalRollbackOnly`.
    pub fn is_global_rollback_only(&self) -> bool {
        self.transaction
            .as_ref()
            .is_some_and(|t| t.is_rollback_only())
    }

    /// Spring: `isRollbackOnly` (local or global).
    pub fn is_rollback_only(&self) -> bool {
        self.is_local_rollback_only() || self.is_global_rollback_only()
    }

    /// Spring: `isCompleted`.
    pub fn is_completed(&self) -> bool {
        self.completed.load(Ordering::SeqCst)
    }

    /// Spring: `hasSavepoint`.
    pub fn has_savepoint(&self) -> bool {
        self.savepoint
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }

    /// Spring: `flush`.
    pub fn flush(&self) {
        if let Some(t) = &self.transaction {
            t.flush();
        }
    }

    pub(crate) fn take_savepoint(&self) -> Option<Savepoint> {
        self.savepoint
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    pub(crate) fn set_savepoint(&self, sp: Savepoint) {
        *self.savepoint.lock().unwrap_or_else(|p| p.into_inner()) = Some(sp);
    }
}

impl fmt::Debug for TransactionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransactionStatus")
            .field("name", &self.name)
            .field("has_transaction", &self.has_transaction())
            .field("new_transaction", &self.new_transaction)
            .field("new_synchronization", &self.new_synchronization)
            .field("nested", &self.nested)
            .field("read_only", &self.read_only)
            .field("rollback_only", &self.is_local_rollback_only())
            .field("completed", &self.is_completed())
            .finish()
    }
}
