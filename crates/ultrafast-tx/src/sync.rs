//! Spring's `TransactionSynchronizationManager`, carried in a tokio task-local instead of
//! Java thread-locals.
//!
//! The state lives in a task-local slot that [`scoped`] establishes. `TransactionTemplate`,
//! `#[transactional]` and the JDBC template enter it on demand, so user code rarely calls
//! [`scoped`] directly. Like Spring's thread-bound state, it does not cross `tokio::spawn`:
//! a spawned task starts outside any transaction.

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use crate::definition::Isolation;
use crate::error::TransactionError;

/// Identity of a transactional resource (Spring binds resources by object identity, e.g.
/// the `DataSource`). Build one with [`ResourceKey::of_arc`] or a fixed number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResourceKey(pub usize);

impl ResourceKey {
    /// Key from the address of a shared value.
    pub fn of_arc<T: ?Sized>(a: &Arc<T>) -> Self {
        ResourceKey(Arc::as_ptr(a) as *const () as usize)
    }
}

/// A bound resource (Spring: the value bound by `bindResource`, e.g. a `ConnectionHolder`).
pub type Resource = Arc<dyn Any + Send + Sync>;

/// Spring: `TransactionSynchronization.STATUS_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionStatus {
    /// `STATUS_COMMITTED`.
    Committed,
    /// `STATUS_ROLLED_BACK`.
    RolledBack,
    /// `STATUS_UNKNOWN`.
    Unknown,
}

/// Spring: `org.springframework.transaction.support.TransactionSynchronization`.
///
/// Callbacks are synchronous like Spring's. Register with [`register_synchronization`] while
/// a synchronization is active (inside a transaction).
pub trait TransactionSynchronization: Send + Sync {
    /// Spring: `getOrder` (lower runs first).
    fn order(&self) -> i32 {
        i32::MAX
    }
    /// Spring: `suspend`.
    fn suspend(&self) {}
    /// Spring: `resume`.
    fn resume(&self) {}
    /// Spring: `flush`.
    fn flush(&self) {}
    /// Spring: `beforeCommit(readOnly)`.
    fn before_commit(&self, _read_only: bool) -> Result<(), TransactionError> {
        Ok(())
    }
    /// Spring: `beforeCompletion`.
    fn before_completion(&self) {}
    /// Spring: `afterCommit`.
    fn after_commit(&self) -> Result<(), TransactionError> {
        Ok(())
    }
    /// Spring: `afterCompletion(status)`.
    fn after_completion(&self, _status: CompletionStatus) {}
}

/// The task-scoped state (Spring: the thread-locals of `TransactionSynchronizationManager`).
#[derive(Default)]
pub(crate) struct SyncState {
    pub(crate) resources: HashMap<ResourceKey, Resource>,
    pub(crate) synchronizations: Option<Vec<Arc<dyn TransactionSynchronization>>>,
    pub(crate) name: Option<String>,
    pub(crate) read_only: bool,
    pub(crate) isolation: Option<Isolation>,
    pub(crate) actual_active: bool,
    /// Spring: `TransactionAspectSupport.transactionInfoHolder` (interceptor stack).
    pub(crate) info: Vec<(
        Arc<crate::status::TransactionStatus>,
        Arc<crate::rules::TransactionAttribute>,
    )>,
}

tokio::task_local! {
    static TX_SCOPE: Arc<Mutex<SyncState>>;
}

/// Runs `f` inside a transaction scope; reuses the current one if there is one.
///
/// Spring has no equivalent: thread-locals exist implicitly. Here the scope is the tokio
/// task-local slot the transaction state lives in.
pub async fn scoped<F: Future>(f: F) -> F::Output {
    if in_scope() {
        f.await
    } else {
        TX_SCOPE.scope(Arc::default(), f).await
    }
}

/// Runs `f` in a fresh, empty transaction scope (nothing bound, no synchronization), even
/// if the caller is inside a transaction. Useful for work that must not join it.
pub async fn detached<F: Future>(f: F) -> F::Output {
    TX_SCOPE.scope(Arc::default(), f).await
}

/// Whether the current task runs inside a transaction scope.
pub fn in_scope() -> bool {
    TX_SCOPE.try_with(|_| ()).is_ok()
}

pub(crate) fn with_state<R>(f: impl FnOnce(&mut SyncState) -> R) -> Option<R> {
    TX_SCOPE
        .try_with(|s| {
            let mut g = s.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut g)
        })
        .ok()
}

fn require_scope<R>(f: impl FnOnce(&mut SyncState) -> R) -> Result<R, TransactionError> {
    with_state(f).ok_or_else(|| {
        TransactionError::IllegalState(
            "No transaction scope: run inside TransactionTemplate, #[transactional] or \
             ultrafast_tx::scoped"
                .into(),
        )
    })
}

/// Spring: `TransactionSynchronizationManager.getResourceMap`.
pub fn get_resource_map() -> HashMap<ResourceKey, Resource> {
    with_state(|s| s.resources.clone()).unwrap_or_default()
}

/// Spring: `TransactionSynchronizationManager.hasResource`.
pub fn has_resource(key: ResourceKey) -> bool {
    with_state(|s| s.resources.contains_key(&key)).unwrap_or(false)
}

/// Spring: `TransactionSynchronizationManager.getResource`.
pub fn get_resource(key: ResourceKey) -> Option<Resource> {
    with_state(|s| s.resources.get(&key).cloned()).flatten()
}

/// Typed [`get_resource`].
pub fn get_resource_as<T: Any + Send + Sync>(key: ResourceKey) -> Option<Arc<T>> {
    get_resource(key).and_then(|r| r.downcast::<T>().ok())
}

/// Spring: `TransactionSynchronizationManager.bindResource`.
pub fn bind_resource(key: ResourceKey, value: Resource) -> Result<(), TransactionError> {
    require_scope(|s| {
        if s.resources.contains_key(&key) {
            return Err(TransactionError::IllegalState(format!(
                "Already value bound for key [{key:?}] bound to thread"
            )));
        }
        s.resources.insert(key, value);
        Ok(())
    })?
}

/// Spring: `TransactionSynchronizationManager.unbindResource`.
pub fn unbind_resource(key: ResourceKey) -> Result<Resource, TransactionError> {
    unbind_resource_if_possible(key).ok_or_else(|| {
        TransactionError::IllegalState(format!("No value for key [{key:?}] bound to thread"))
    })
}

/// Spring: `TransactionSynchronizationManager.unbindResourceIfPossible`.
pub fn unbind_resource_if_possible(key: ResourceKey) -> Option<Resource> {
    with_state(|s| s.resources.remove(&key)).flatten()
}

/// Spring: `TransactionSynchronizationManager.isSynchronizationActive`.
pub fn is_synchronization_active() -> bool {
    with_state(|s| s.synchronizations.is_some()).unwrap_or(false)
}

/// Spring: `TransactionSynchronizationManager.initSynchronization`.
pub fn init_synchronization() -> Result<(), TransactionError> {
    require_scope(|s| {
        if s.synchronizations.is_some() {
            return Err(TransactionError::IllegalState(
                "Cannot activate transaction synchronization - already active".into(),
            ));
        }
        s.synchronizations = Some(Vec::new());
        Ok(())
    })?
}

/// Spring: `TransactionSynchronizationManager.registerSynchronization`.
pub fn register_synchronization(
    sync: Arc<dyn TransactionSynchronization>,
) -> Result<(), TransactionError> {
    let ok = with_state(|s| match &mut s.synchronizations {
        Some(v) => {
            v.push(sync);
            true
        }
        None => false,
    })
    .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err(TransactionError::IllegalState(
            "Transaction synchronization is not active".into(),
        ))
    }
}

/// Spring: `TransactionSynchronizationManager.getSynchronizations` (sorted by order,
/// stable).
pub fn get_synchronizations() -> Result<Vec<Arc<dyn TransactionSynchronization>>, TransactionError>
{
    let v = with_state(|s| s.synchronizations.clone()).flatten();
    match v {
        Some(mut v) => {
            v.sort_by_key(|s| s.order());
            Ok(v)
        }
        None => Err(TransactionError::IllegalState(
            "Transaction synchronization is not active".into(),
        )),
    }
}

/// Spring: `TransactionSynchronizationManager.clearSynchronization`.
pub fn clear_synchronization() -> Result<(), TransactionError> {
    let had = with_state(|s| s.synchronizations.take().is_some()).unwrap_or(false);
    if had {
        Ok(())
    } else {
        Err(TransactionError::IllegalState(
            "Cannot deactivate transaction synchronization - not active".into(),
        ))
    }
}

/// Spring: `TransactionSynchronizationManager.getCurrentTransactionName`.
pub fn get_current_transaction_name() -> Option<String> {
    with_state(|s| s.name.clone()).flatten()
}

/// Spring: `TransactionSynchronizationManager.setCurrentTransactionName`.
pub fn set_current_transaction_name(name: Option<String>) {
    with_state(|s| s.name = name);
}

/// Spring: `TransactionSynchronizationManager.isCurrentTransactionReadOnly`.
pub fn is_current_transaction_read_only() -> bool {
    with_state(|s| s.read_only).unwrap_or(false)
}

/// Spring: `TransactionSynchronizationManager.setCurrentTransactionReadOnly`.
pub fn set_current_transaction_read_only(v: bool) {
    with_state(|s| s.read_only = v);
}

/// Spring: `TransactionSynchronizationManager.getCurrentTransactionIsolationLevel`.
pub fn get_current_transaction_isolation_level() -> Option<Isolation> {
    with_state(|s| s.isolation).flatten()
}

/// Spring: `TransactionSynchronizationManager.setCurrentTransactionIsolationLevel`.
pub fn set_current_transaction_isolation_level(v: Option<Isolation>) {
    with_state(|s| s.isolation = v);
}

/// Spring: `TransactionSynchronizationManager.isActualTransactionActive`.
pub fn is_actual_transaction_active() -> bool {
    with_state(|s| s.actual_active).unwrap_or(false)
}

/// Spring: `TransactionSynchronizationManager.setActualTransactionActive`.
pub fn set_actual_transaction_active(v: bool) {
    with_state(|s| s.actual_active = v);
}

/// Spring: `TransactionSynchronizationManager.clear`.
pub fn clear() {
    with_state(|s| {
        s.synchronizations = None;
        s.name = None;
        s.read_only = false;
        s.isolation = None;
        s.actual_active = false;
    });
}
