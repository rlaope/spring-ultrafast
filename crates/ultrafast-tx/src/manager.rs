//! `PlatformTransactionManager` and the propagation engine (Spring:
//! `AbstractPlatformTransactionManager`), async.
//!
//! A concrete manager implements [`TransactionManagerSpi`] (Spring's `doGetTransaction`,
//! `doBegin`, `doCommit`, ... template methods). Every `TransactionManagerSpi` is a
//! [`PlatformTransactionManager`] through a blanket impl that runs Spring's algorithm:
//! all seven propagation modes, suspension and resumption, savepoint-based nesting,
//! synchronization callbacks and execution listeners.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::definition::{Isolation, Propagation, TIMEOUT_DEFAULT, TransactionDefinition};
use crate::error::TransactionError;
use crate::status::{
    Savepoint, SuspendedObject, SuspendedResourcesHolder, TransactionStatus, TxObject,
};
use crate::sync::{self, CompletionStatus, TransactionSynchronization};

/// A boxed, `Send` future (object-safe async trait methods).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Spring: `AbstractPlatformTransactionManager.SYNCHRONIZATION_*`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SynchronizationMode {
    /// `SYNCHRONIZATION_ALWAYS` (default): also for "empty" transactions.
    #[default]
    Always,
    /// `SYNCHRONIZATION_ON_ACTUAL_TRANSACTION`.
    OnActualTransaction,
    /// `SYNCHRONIZATION_NEVER`.
    Never,
}

impl SynchronizationMode {
    /// All modes with their Spring constant names and values.
    pub const CONSTANTS: [(&'static str, i32, SynchronizationMode); 3] = [
        ("SYNCHRONIZATION_ALWAYS", 0, SynchronizationMode::Always),
        (
            "SYNCHRONIZATION_ON_ACTUAL_TRANSACTION",
            1,
            SynchronizationMode::OnActualTransaction,
        ),
        ("SYNCHRONIZATION_NEVER", 2, SynchronizationMode::Never),
    ];

    /// Spring: `setTransactionSynchronizationName`.
    pub fn from_name(name: &str) -> Result<Self, TransactionError> {
        Self::CONSTANTS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|c| c.2)
            .ok_or_else(|| {
                TransactionError::IllegalArgument(format!(
                    "Only transaction synchronization constants allowed: '{name}'"
                ))
            })
    }

    /// Spring's integer value.
    pub fn code(self) -> i32 {
        Self::CONSTANTS
            .iter()
            .find(|c| c.2 == self)
            .map(|c| c.1)
            .unwrap_or(0)
    }
}

/// Spring: `org.springframework.transaction.TransactionExecutionListener`.
pub trait TransactionExecutionListener: Send + Sync {
    /// Spring: `beforeBegin`.
    fn before_begin(&self, _status: &TransactionStatus) {}
    /// Spring: `afterBegin` (`error` set when begin failed).
    fn after_begin(&self, _status: &TransactionStatus, _error: Option<&TransactionError>) {}
    /// Spring: `beforeCommit`.
    fn before_commit(&self, _status: &TransactionStatus) {}
    /// Spring: `afterCommit`.
    fn after_commit(&self, _status: &TransactionStatus, _error: Option<&TransactionError>) {}
    /// Spring: `beforeRollback`.
    fn before_rollback(&self, _status: &TransactionStatus) {}
    /// Spring: `afterRollback`.
    fn after_rollback(&self, _status: &TransactionStatus, _error: Option<&TransactionError>) {}
}

/// Configuration flags of `AbstractPlatformTransactionManager`.
#[derive(Clone, Copy, Debug)]
pub struct ManagerFlags {
    /// Spring: `transactionSynchronization`.
    pub synchronization: SynchronizationMode,
    /// Spring: `defaultTimeout` (seconds, `-1` none).
    pub default_timeout: i32,
    /// Spring: `nestedTransactionAllowed`.
    pub nested_transaction_allowed: bool,
    /// Spring: `validateExistingTransaction`.
    pub validate_existing_transaction: bool,
    /// Spring: `globalRollbackOnParticipationFailure`.
    pub global_rollback_on_participation_failure: bool,
    /// Spring: `failEarlyOnGlobalRollbackOnly`.
    pub fail_early_on_global_rollback_only: bool,
    /// Spring: `rollbackOnCommitFailure`.
    pub rollback_on_commit_failure: bool,
}

impl Default for ManagerFlags {
    fn default() -> Self {
        ManagerFlags {
            synchronization: SynchronizationMode::Always,
            default_timeout: TIMEOUT_DEFAULT,
            nested_transaction_allowed: false,
            validate_existing_transaction: false,
            global_rollback_on_participation_failure: true,
            fail_early_on_global_rollback_only: false,
            rollback_on_commit_failure: false,
        }
    }
}

/// Mutable settings shared by a manager (Spring: the setters of
/// `AbstractPlatformTransactionManager`).
#[derive(Default)]
pub struct ManagerSettings {
    flags: Mutex<ManagerFlags>,
    listeners: Mutex<Vec<Arc<dyn TransactionExecutionListener>>>,
}

impl ManagerSettings {
    /// Settings with the given flags.
    pub fn with_flags(flags: ManagerFlags) -> Self {
        ManagerSettings {
            flags: Mutex::new(flags),
            listeners: Mutex::default(),
        }
    }

    /// Current flags.
    pub fn flags(&self) -> ManagerFlags {
        *self.flags.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Updates the flags.
    pub fn update(&self, f: impl FnOnce(&mut ManagerFlags)) {
        f(&mut self.flags.lock().unwrap_or_else(|p| p.into_inner()));
    }

    /// Spring: `setTransactionSynchronizationName`.
    pub fn set_transaction_synchronization_name(&self, name: &str) -> Result<(), TransactionError> {
        let m = SynchronizationMode::from_name(name)?;
        self.update(|f| f.synchronization = m);
        Ok(())
    }

    /// Spring: `addListener`.
    pub fn add_listener(&self, l: Arc<dyn TransactionExecutionListener>) {
        self.listeners
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(l);
    }

    fn listeners(&self) -> Vec<Arc<dyn TransactionExecutionListener>> {
        self.listeners
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// The resource-specific template methods of `AbstractPlatformTransactionManager`.
///
/// Spring: `doGetTransaction`, `isExistingTransaction`, `doBegin`, `doSuspend`, `doResume`,
/// `doCommit`, `doRollback`, `doSetRollbackOnly`, `doCleanupAfterCompletion` and the
/// `SavepointManager` methods of the transaction object.
pub trait TransactionManagerSpi: Send + Sync + 'static {
    /// Shared settings.
    fn settings(&self) -> &ManagerSettings;

    /// Spring: `doGetTransaction` (reads the currently bound resources).
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError>;

    /// Spring: `isExistingTransaction`.
    fn is_existing_transaction(&self, _tx: &TxObject) -> bool {
        false
    }

    /// Spring: `useSavepointForNestedTransaction`.
    fn use_savepoint_for_nested_transaction(&self) -> bool {
        true
    }

    /// Spring: `doBegin`.
    fn do_begin<'a>(
        &'a self,
        tx: &'a TxObject,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>>;

    /// Spring: `doSuspend` (unbind resources and return them).
    fn do_suspend(&self, _tx: &TxObject) -> Result<SuspendedObject, TransactionError> {
        Err(TransactionError::TransactionSuspensionNotSupported(
            "Transaction manager does not support transaction suspension".into(),
        ))
    }

    /// Spring: `doResume` (rebind suspended resources).
    fn do_resume(
        &self,
        _tx: Option<&TxObject>,
        _suspended: SuspendedObject,
    ) -> Result<(), TransactionError> {
        Err(TransactionError::TransactionSuspensionNotSupported(
            "Transaction manager does not support transaction suspension".into(),
        ))
    }

    /// Spring: `doCommit`.
    fn do_commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>>;

    /// Spring: `doRollback`.
    fn do_rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>>;

    /// Spring: `doSetRollbackOnly` (participation failure marks the global transaction).
    fn do_set_rollback_only(&self, _status: &TransactionStatus) -> Result<(), TransactionError> {
        Err(TransactionError::IllegalTransactionState(
            "Participating in existing transactions is not supported - when \
             'isExistingTransaction' returns true, appropriate 'doSetRollbackOnly' behavior \
             must be provided"
                .into(),
        ))
    }

    /// Spring: `doCleanupAfterCompletion` (unbind and release resources). Also called when
    /// a transaction scope is dropped before completion (cancellation), so it must not
    /// block.
    fn do_cleanup_after_completion(&self, _tx: &TxObject) {}

    /// Spring: `SavepointManager#createSavepoint`.
    fn create_savepoint<'a>(
        &'a self,
        _status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<Savepoint, TransactionError>> {
        Box::pin(async {
            Err(TransactionError::NestedTransactionNotSupported(
                "Transaction object does not support savepoints".into(),
            ))
        })
    }

    /// Spring: `SavepointManager#rollbackToSavepoint`.
    fn rollback_to_savepoint<'a>(
        &'a self,
        _status: &'a TransactionStatus,
        _savepoint: &'a Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async {
            Err(TransactionError::NestedTransactionNotSupported(
                "Transaction object does not support savepoints".into(),
            ))
        })
    }

    /// Spring: `SavepointManager#releaseSavepoint`.
    fn release_savepoint<'a>(
        &'a self,
        _status: &'a TransactionStatus,
        _savepoint: Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Spring: `org.springframework.transaction.PlatformTransactionManager`.
///
/// Must be called inside a transaction scope ([`crate::scoped`]); `TransactionTemplate`
/// and `#[transactional]` enter one automatically.
pub trait PlatformTransactionManager: Send + Sync + 'static {
    /// Spring: `getTransaction(TransactionDefinition)`; `None` uses the defaults.
    fn get_transaction<'a>(
        &'a self,
        def: Option<&'a TransactionDefinition>,
    ) -> BoxFuture<'a, Result<Arc<TransactionStatus>, TransactionError>>;

    /// Spring: `commit(TransactionStatus)`.
    fn commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>>;

    /// Spring: `rollback(TransactionStatus)`.
    fn rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>>;

    /// Releases a status whose scope was dropped before commit/rollback (task cancelled):
    /// clears synchronization, releases resources and resumes suspended ones. No-op for a
    /// completed status.
    fn abandon(&self, status: &TransactionStatus);
}

impl<M: TransactionManagerSpi> PlatformTransactionManager for M {
    fn get_transaction<'a>(
        &'a self,
        def: Option<&'a TransactionDefinition>,
    ) -> BoxFuture<'a, Result<Arc<TransactionStatus>, TransactionError>> {
        Box::pin(get_transaction(self, def))
    }

    fn commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(commit(self, status))
    }

    fn rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            if status.is_completed() {
                return Err(already_completed());
            }
            process_rollback(self, status, false).await
        })
    }

    fn abandon(&self, status: &TransactionStatus) {
        if !status.is_completed() {
            if status.new_synchronization {
                let _ = sync::get_synchronizations().map(|s| {
                    let _ = sync::clear_synchronization();
                    invoke_after_completion(&s, CompletionStatus::RolledBack);
                });
            }
            cleanup_after_completion(self, status);
        }
    }
}

fn already_completed() -> TransactionError {
    TransactionError::IllegalTransactionState(
        "Transaction is already completed - do not call commit or rollback more than once per \
         transaction"
            .into(),
    )
}

fn new_status(
    def: &TransactionDefinition,
    tx: Option<TxObject>,
    new_transaction: bool,
    new_synchronization: bool,
    nested: bool,
    suspended: Option<SuspendedResourcesHolder>,
) -> TransactionStatus {
    let actual_new_sync = new_synchronization && !sync::is_synchronization_active();
    TransactionStatus {
        name: def.name.clone(),
        transaction: tx,
        new_transaction,
        new_synchronization: actual_new_sync,
        nested,
        read_only: def.read_only,
        suspended: Mutex::new(suspended),
        rollback_only: AtomicBool::new(false),
        completed: AtomicBool::new(false),
        savepoint: Mutex::new(None),
    }
}

fn prepare_synchronization(status: &TransactionStatus, def: &TransactionDefinition) {
    if status.new_synchronization {
        sync::set_actual_transaction_active(status.has_transaction());
        sync::set_current_transaction_isolation_level(
            (def.isolation != Isolation::Default).then_some(def.isolation),
        );
        sync::set_current_transaction_read_only(def.read_only);
        sync::set_current_transaction_name(def.name.clone());
        let _ = sync::init_synchronization();
    }
}

async fn get_transaction<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    def: Option<&TransactionDefinition>,
) -> Result<Arc<TransactionStatus>, TransactionError> {
    if !sync::in_scope() {
        return Err(TransactionError::IllegalState(
            "No transaction scope: call get_transaction inside ultrafast_tx::scoped (or use \
             TransactionTemplate / #[transactional])"
                .into(),
        ));
    }
    let defaults = TransactionDefinition::with_defaults();
    let def = def.unwrap_or(&defaults);
    let tx = m.do_get_transaction()?;
    let flags = m.settings().flags();

    if m.is_existing_transaction(&tx) {
        return handle_existing_transaction(m, def, tx, flags)
            .await
            .map(Arc::new);
    }
    if def.timeout < TIMEOUT_DEFAULT {
        return Err(TransactionError::InvalidTimeout {
            message: "Invalid transaction timeout".into(),
            timeout: def.timeout,
        });
    }
    match def.propagation {
        Propagation::Mandatory => Err(TransactionError::IllegalTransactionState(
            "No existing transaction found for transaction marked with propagation 'mandatory'"
                .into(),
        )),
        Propagation::Required | Propagation::RequiresNew | Propagation::Nested => {
            let suspended = suspend(m, None)?;
            match start_transaction(m, def, tx, false, suspended, flags).await {
                Ok(s) => Ok(Arc::new(s)),
                Err((e, suspended)) => {
                    resume(m, None, suspended)?;
                    Err(e)
                }
            }
        }
        Propagation::Supports | Propagation::NotSupported | Propagation::Never => {
            let new_sync = flags.synchronization == SynchronizationMode::Always;
            let status = new_status(def, None, true, new_sync, false, None);
            prepare_synchronization(&status, def);
            Ok(Arc::new(status))
        }
    }
}

async fn handle_existing_transaction<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    def: &TransactionDefinition,
    tx: TxObject,
    flags: ManagerFlags,
) -> Result<TransactionStatus, TransactionError> {
    match def.propagation {
        Propagation::Never => Err(TransactionError::IllegalTransactionState(
            "Existing transaction found for transaction marked with propagation 'never'".into(),
        )),
        Propagation::NotSupported => {
            let suspended = suspend(m, Some(&tx))?;
            let new_sync = flags.synchronization == SynchronizationMode::Always;
            let status = new_status(def, None, false, new_sync, false, suspended);
            prepare_synchronization(&status, def);
            Ok(status)
        }
        Propagation::RequiresNew => {
            let suspended = suspend(m, Some(&tx))?;
            match start_transaction(m, def, tx.clone(), false, suspended, flags).await {
                Ok(s) => Ok(s),
                Err((e, suspended)) => {
                    // Spring: resumeAfterBeginException; the begin failure wins.
                    let _ = resume(m, Some(&tx), suspended);
                    Err(e)
                }
            }
        }
        Propagation::Nested => {
            if !flags.nested_transaction_allowed {
                return Err(TransactionError::NestedTransactionNotSupported(
                    "Transaction manager does not allow nested transactions by default - \
                     specify 'nestedTransactionAllowed' property with value 'true'"
                        .into(),
                ));
            }
            if m.use_savepoint_for_nested_transaction() {
                let status = new_status(def, Some(tx), false, false, true, None);
                let listeners = m.settings().listeners();
                listeners.iter().for_each(|l| l.before_begin(&status));
                match m.create_savepoint(&status).await {
                    Ok(sp) => {
                        status.set_savepoint(sp);
                        listeners.iter().for_each(|l| l.after_begin(&status, None));
                        Ok(status)
                    }
                    Err(e) => {
                        listeners
                            .iter()
                            .for_each(|l| l.after_begin(&status, Some(&e)));
                        Err(e)
                    }
                }
            } else {
                start_transaction(m, def, tx, true, None, flags)
                    .await
                    .map_err(|(e, _)| e)
            }
        }
        Propagation::Required | Propagation::Supports | Propagation::Mandatory => {
            if flags.validate_existing_transaction {
                if def.isolation != Isolation::Default {
                    let current = sync::get_current_transaction_isolation_level();
                    if current != Some(def.isolation) {
                        return Err(TransactionError::IllegalTransactionState(format!(
                            "Participating transaction with definition [{def}] specifies \
                             isolation level which is incompatible with existing transaction: {}",
                            current.map_or("(unknown)", |i| i.constant_name())
                        )));
                    }
                }
                if !def.read_only && sync::is_current_transaction_read_only() {
                    return Err(TransactionError::IllegalTransactionState(format!(
                        "Participating transaction with definition [{def}] is not marked as \
                         read-only but existing transaction is"
                    )));
                }
            }
            let new_sync = flags.synchronization != SynchronizationMode::Never;
            let status = new_status(def, Some(tx), false, new_sync, false, None);
            prepare_synchronization(&status, def);
            Ok(status)
        }
    }
}

type StartError = (TransactionError, Option<SuspendedResourcesHolder>);

async fn start_transaction<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    def: &TransactionDefinition,
    tx: TxObject,
    nested: bool,
    suspended: Option<SuspendedResourcesHolder>,
    flags: ManagerFlags,
) -> Result<TransactionStatus, StartError> {
    let new_sync = flags.synchronization != SynchronizationMode::Never;
    let mut def_eff;
    let def = if def.timeout == TIMEOUT_DEFAULT && flags.default_timeout != TIMEOUT_DEFAULT {
        def_eff = def.clone();
        def_eff.timeout = flags.default_timeout;
        &def_eff
    } else {
        def
    };
    let status = new_status(def, Some(tx.clone()), true, new_sync, nested, suspended);
    let listeners = m.settings().listeners();
    listeners.iter().for_each(|l| l.before_begin(&status));
    if let Err(e) = m.do_begin(&tx, def).await {
        listeners
            .iter()
            .for_each(|l| l.after_begin(&status, Some(&e)));
        let suspended = status
            .suspended
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        return Err((e, suspended));
    }
    prepare_synchronization(&status, def);
    listeners.iter().for_each(|l| l.after_begin(&status, None));
    Ok(status)
}

fn do_suspend_synchronization() -> Vec<Arc<dyn TransactionSynchronization>> {
    let syncs = sync::get_synchronizations().unwrap_or_default();
    for s in &syncs {
        s.suspend();
    }
    let _ = sync::clear_synchronization();
    syncs
}

fn do_resume_synchronization(syncs: Vec<Arc<dyn TransactionSynchronization>>) {
    let _ = sync::init_synchronization();
    for s in syncs {
        s.resume();
        let _ = sync::register_synchronization(s);
    }
}

fn suspend<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    tx: Option<&TxObject>,
) -> Result<Option<SuspendedResourcesHolder>, TransactionError> {
    if sync::is_synchronization_active() {
        let syncs = do_suspend_synchronization();
        let resources = match tx {
            Some(t) => match m.do_suspend(t) {
                Ok(r) => Some(r),
                Err(e) => {
                    do_resume_synchronization(syncs);
                    return Err(e);
                }
            },
            None => None,
        };
        let name = sync::get_current_transaction_name();
        sync::set_current_transaction_name(None);
        let read_only = sync::is_current_transaction_read_only();
        sync::set_current_transaction_read_only(false);
        let isolation = sync::get_current_transaction_isolation_level();
        sync::set_current_transaction_isolation_level(None);
        let was_active = sync::is_actual_transaction_active();
        sync::set_actual_transaction_active(false);
        Ok(Some(SuspendedResourcesHolder {
            resources,
            synchronizations: Some(syncs),
            name,
            read_only,
            isolation,
            was_active,
        }))
    } else if let Some(t) = tx {
        let resources = m.do_suspend(t)?;
        Ok(Some(SuspendedResourcesHolder {
            resources: Some(resources),
            synchronizations: None,
            name: None,
            read_only: false,
            isolation: None,
            was_active: false,
        }))
    } else {
        Ok(None)
    }
}

fn resume<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    tx: Option<&TxObject>,
    holder: Option<SuspendedResourcesHolder>,
) -> Result<(), TransactionError> {
    if let Some(h) = holder {
        if let Some(r) = h.resources {
            m.do_resume(tx, r)?;
        }
        if let Some(syncs) = h.synchronizations {
            sync::set_actual_transaction_active(h.was_active);
            sync::set_current_transaction_isolation_level(h.isolation);
            sync::set_current_transaction_read_only(h.read_only);
            sync::set_current_transaction_name(h.name);
            do_resume_synchronization(syncs);
        }
    }
    Ok(())
}

async fn commit<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    status: &TransactionStatus,
) -> Result<(), TransactionError> {
    if status.is_completed() {
        return Err(already_completed());
    }
    if status.is_local_rollback_only() {
        return process_rollback(m, status, false).await;
    }
    if status.is_global_rollback_only() {
        return process_rollback(m, status, true).await;
    }
    process_commit(m, status).await
}

fn trigger_before_commit(status: &TransactionStatus) -> Result<(), TransactionError> {
    if status.new_synchronization {
        for s in sync::get_synchronizations().unwrap_or_default() {
            s.before_commit(status.read_only)?;
        }
    }
    Ok(())
}

fn trigger_before_completion(status: &TransactionStatus) {
    if status.new_synchronization {
        for s in sync::get_synchronizations().unwrap_or_default() {
            s.before_completion();
        }
    }
}

fn trigger_after_commit(status: &TransactionStatus) -> Result<(), TransactionError> {
    if status.new_synchronization {
        for s in sync::get_synchronizations().unwrap_or_default() {
            s.after_commit()?;
        }
    }
    Ok(())
}

fn trigger_after_completion(status: &TransactionStatus, completion: CompletionStatus) {
    if status.new_synchronization {
        let syncs = sync::get_synchronizations().unwrap_or_default();
        let _ = sync::clear_synchronization();
        // No transaction, or a new one for this scope: invoke immediately. (Spring hands
        // participating callbacks to an outer JTA transaction; there is none here.)
        invoke_after_completion(&syncs, completion);
    }
}

fn invoke_after_completion(syncs: &[Arc<dyn TransactionSynchronization>], c: CompletionStatus) {
    for s in syncs {
        s.after_completion(c);
    }
}

async fn process_commit<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    status: &TransactionStatus,
) -> Result<(), TransactionError> {
    let flags = m.settings().flags();
    let listeners = m.settings().listeners();
    let mut commit_listener_invoked = false;

    // Phase 1: synchronization callbacks (Spring's RuntimeException path on failure).
    let phase1 = trigger_before_commit(status);
    if let Err(e) = phase1 {
        trigger_before_completion(status);
        let r = do_rollback_on_commit_exception(m, status, flags, &listeners).await;
        cleanup_after_completion(m, status);
        return Err(r.err().unwrap_or(e));
    }
    trigger_before_completion(status);

    // Phase 2: the actual commit (Spring's TransactionException path on failure).
    let mut unexpected = false;
    let result: Result<(), TransactionError> = async {
        if status.has_savepoint() {
            unexpected = status.is_global_rollback_only();
            listeners.iter().for_each(|l| l.before_commit(status));
            commit_listener_invoked = true;
            if let Some(sp) = status.take_savepoint() {
                m.release_savepoint(status, sp).await?;
            }
        } else if status.is_new_transaction() {
            unexpected = status.is_global_rollback_only();
            listeners.iter().for_each(|l| l.before_commit(status));
            commit_listener_invoked = true;
            m.do_commit(status).await?;
        } else if flags.fail_early_on_global_rollback_only {
            unexpected = status.is_global_rollback_only();
        }
        Ok(())
    }
    .await;

    if let Err(e) = result {
        if flags.rollback_on_commit_failure {
            let _ = do_rollback_on_commit_exception(m, status, flags, &listeners).await;
        } else {
            trigger_after_completion(status, CompletionStatus::Unknown);
            if commit_listener_invoked {
                listeners
                    .iter()
                    .for_each(|l| l.after_commit(status, Some(&e)));
            }
        }
        cleanup_after_completion(m, status);
        return Err(e);
    }
    if unexpected {
        let e = TransactionError::UnexpectedRollback(
            "Transaction silently rolled back because it has been marked as rollback-only".into(),
        );
        trigger_after_completion(status, CompletionStatus::RolledBack);
        listeners
            .iter()
            .for_each(|l| l.after_rollback(status, None));
        cleanup_after_completion(m, status);
        return Err(e);
    }

    // Phase 3: afterCommit callbacks; an error propagates but the transaction is committed.
    let after = trigger_after_commit(status);
    trigger_after_completion(status, CompletionStatus::Committed);
    if commit_listener_invoked {
        listeners.iter().for_each(|l| l.after_commit(status, None));
    }
    cleanup_after_completion(m, status);
    after
}

async fn process_rollback<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    status: &TransactionStatus,
    unexpected: bool,
) -> Result<(), TransactionError> {
    let flags = m.settings().flags();
    let listeners = m.settings().listeners();
    let mut unexpected_rollback = unexpected;
    let mut rollback_listener_invoked = false;

    trigger_before_completion(status);
    let result: Result<(), TransactionError> = async {
        if status.has_savepoint() {
            listeners.iter().for_each(|l| l.before_rollback(status));
            rollback_listener_invoked = true;
            if let Some(sp) = status.take_savepoint() {
                m.rollback_to_savepoint(status, &sp).await?;
                m.release_savepoint(status, sp).await?;
            }
        } else if status.is_new_transaction() {
            listeners.iter().for_each(|l| l.before_rollback(status));
            rollback_listener_invoked = true;
            m.do_rollback(status).await?;
        } else {
            if status.has_transaction()
                && (status.is_local_rollback_only()
                    || flags.global_rollback_on_participation_failure)
            {
                m.do_set_rollback_only(status)?;
            }
            if !flags.fail_early_on_global_rollback_only {
                unexpected_rollback = false;
            }
        }
        Ok(())
    }
    .await;

    if let Err(e) = result {
        trigger_after_completion(status, CompletionStatus::Unknown);
        if rollback_listener_invoked {
            listeners
                .iter()
                .for_each(|l| l.after_rollback(status, Some(&e)));
        }
        cleanup_after_completion(m, status);
        return Err(e);
    }
    trigger_after_completion(status, CompletionStatus::RolledBack);
    if rollback_listener_invoked {
        listeners
            .iter()
            .for_each(|l| l.after_rollback(status, None));
    }
    cleanup_after_completion(m, status);
    if unexpected_rollback {
        return Err(TransactionError::UnexpectedRollback(
            "Transaction rolled back because it has been marked as rollback-only".into(),
        ));
    }
    Ok(())
}

async fn do_rollback_on_commit_exception<M: TransactionManagerSpi + ?Sized>(
    m: &M,
    status: &TransactionStatus,
    flags: ManagerFlags,
    listeners: &[Arc<dyn TransactionExecutionListener>],
) -> Result<(), TransactionError> {
    let r = if status.is_new_transaction() {
        m.do_rollback(status).await
    } else if status.has_transaction() && flags.global_rollback_on_participation_failure {
        m.do_set_rollback_only(status)
    } else {
        Ok(())
    };
    match r {
        Err(e) => {
            trigger_after_completion(status, CompletionStatus::Unknown);
            listeners
                .iter()
                .for_each(|l| l.after_rollback(status, Some(&e)));
            Err(e)
        }
        Ok(()) => {
            trigger_after_completion(status, CompletionStatus::RolledBack);
            listeners
                .iter()
                .for_each(|l| l.after_rollback(status, None));
            Ok(())
        }
    }
}

fn cleanup_after_completion<M: TransactionManagerSpi + ?Sized>(m: &M, status: &TransactionStatus) {
    status.completed.store(true, Ordering::SeqCst);
    if status.new_synchronization {
        sync::clear();
    }
    if status.is_new_transaction() {
        if let Some(tx) = &status.transaction {
            m.do_cleanup_after_completion(tx);
        }
    }
    let suspended = status
        .suspended
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    if suspended.is_some() {
        let _ = resume(m, status.transaction.as_ref(), suspended);
    }
}
