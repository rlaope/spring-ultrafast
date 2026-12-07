//! Shared test fixtures (Spring: `TestTransactionManager`, `CallCountingTransactionManager`,
//! `TestTransactionExecutionListener`).
#![allow(dead_code)]

use std::any::Any;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ultrafast_tx::{
    BoxFuture, ManagerFlags, ManagerSettings, SynchronizationMode, TransactionDefinition,
    TransactionError, TransactionExecutionListener, TransactionManagerSpi, TransactionObject,
    TransactionStatus, TxObject,
};

pub struct Plain;
impl TransactionObject for Plain {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Spring: `org.springframework.transaction.support.TestTransactionManager`.
pub struct TestTransactionManager {
    settings: ManagerSettings,
    existing: bool,
    can_create: bool,
    pub begin: AtomicBool,
    pub commit: AtomicBool,
    pub rollback: AtomicBool,
    pub rollback_only: AtomicBool,
    pub fail_rollback: Option<TransactionError>,
}

impl TestTransactionManager {
    pub fn new(existing: bool, can_create: bool) -> Self {
        TestTransactionManager {
            settings: ManagerSettings::with_flags(ManagerFlags {
                synchronization: SynchronizationMode::Never,
                ..Default::default()
            }),
            existing,
            can_create,
            begin: AtomicBool::new(false),
            commit: AtomicBool::new(false),
            rollback: AtomicBool::new(false),
            rollback_only: AtomicBool::new(false),
            fail_rollback: None,
        }
    }
    pub fn flags(&self) -> (bool, bool, bool, bool) {
        (
            self.begin.load(Ordering::SeqCst),
            self.commit.load(Ordering::SeqCst),
            self.rollback.load(Ordering::SeqCst),
            self.rollback_only.load(Ordering::SeqCst),
        )
    }
}

impl TransactionManagerSpi for TestTransactionManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        Ok(Arc::new(Plain))
    }
    fn is_existing_transaction(&self, _tx: &TxObject) -> bool {
        self.existing
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a TxObject,
        _def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            if !self.can_create {
                return Err(TransactionError::CannotCreateTransaction {
                    message: "Cannot create transaction".into(),
                    source: None,
                });
            }
            self.begin.store(true, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.commit.store(true, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollback.store(true, Ordering::SeqCst);
            match &self.fail_rollback {
                Some(e) => Err(e.clone()),
                None => Ok(()),
            }
        })
    }
    fn do_set_rollback_only(&self, _s: &TransactionStatus) -> Result<(), TransactionError> {
        self.rollback_only.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Spring: `TestTransactionExecutionListener`.
#[derive(Default)]
pub struct TestListener {
    pub before_begin: AtomicBool,
    pub after_begin: AtomicBool,
    pub before_commit: AtomicBool,
    pub after_commit: AtomicBool,
    pub before_rollback: AtomicBool,
    pub after_rollback: AtomicBool,
}

impl TestListener {
    pub fn get(&self) -> [bool; 6] {
        [
            self.before_begin.load(Ordering::SeqCst),
            self.after_begin.load(Ordering::SeqCst),
            self.before_commit.load(Ordering::SeqCst),
            self.after_commit.load(Ordering::SeqCst),
            self.before_rollback.load(Ordering::SeqCst),
            self.after_rollback.load(Ordering::SeqCst),
        ]
    }
}

impl TransactionExecutionListener for TestListener {
    fn before_begin(&self, _s: &TransactionStatus) {
        self.before_begin.store(true, Ordering::SeqCst);
    }
    fn after_begin(&self, _s: &TransactionStatus, _e: Option<&TransactionError>) {
        self.after_begin.store(true, Ordering::SeqCst);
    }
    fn before_commit(&self, _s: &TransactionStatus) {
        self.before_commit.store(true, Ordering::SeqCst);
    }
    fn after_commit(&self, _s: &TransactionStatus, _e: Option<&TransactionError>) {
        self.after_commit.store(true, Ordering::SeqCst);
    }
    fn before_rollback(&self, _s: &TransactionStatus) {
        self.before_rollback.store(true, Ordering::SeqCst);
    }
    fn after_rollback(&self, _s: &TransactionStatus, _e: Option<&TransactionError>) {
        self.after_rollback.store(true, Ordering::SeqCst);
    }
}

/// Spring: `org.springframework.transaction.testfixture.CallCountingTransactionManager`.
/// Supports real nesting: tracks whether a transaction is open in the current scope via a
/// bound resource, so REQUIRED joins and REQUIRES_NEW suspends.
pub struct CallCountingTransactionManager {
    settings: ManagerSettings,
    pub begun: AtomicUsize,
    pub commits: AtomicUsize,
    pub rollbacks: AtomicUsize,
    pub inflight: AtomicUsize,
    pub last_definition: Mutex<Option<TransactionDefinition>>,
    key: ultrafast_tx::ResourceKey,
}

pub struct CountingTx {
    pub existing: bool,
    pub rollback_only: Arc<AtomicBool>,
}
impl TransactionObject for CountingTx {
    fn is_rollback_only(&self) -> bool {
        self.rollback_only.load(Ordering::SeqCst)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

static NEXT_KEY: AtomicUsize = AtomicUsize::new(1);

impl Default for CallCountingTransactionManager {
    fn default() -> Self {
        CallCountingTransactionManager {
            settings: ManagerSettings::with_flags(ManagerFlags {
                nested_transaction_allowed: true,
                ..Default::default()
            }),
            begun: AtomicUsize::new(0),
            commits: AtomicUsize::new(0),
            rollbacks: AtomicUsize::new(0),
            inflight: AtomicUsize::new(0),
            last_definition: Mutex::new(None),
            key: ultrafast_tx::ResourceKey(NEXT_KEY.fetch_add(1, Ordering::SeqCst) | (1 << 40)),
        }
    }
}

impl CallCountingTransactionManager {
    pub fn clear(&self) {
        self.begun.store(0, Ordering::SeqCst);
        self.commits.store(0, Ordering::SeqCst);
        self.rollbacks.store(0, Ordering::SeqCst);
        self.inflight.store(0, Ordering::SeqCst);
    }
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        (
            self.begun.load(Ordering::SeqCst),
            self.commits.load(Ordering::SeqCst),
            self.rollbacks.load(Ordering::SeqCst),
            self.inflight.load(Ordering::SeqCst),
        )
    }
    pub fn settings_mut(&self) -> &ManagerSettings {
        &self.settings
    }
}

impl TransactionManagerSpi for CallCountingTransactionManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        let bound = ultrafast_tx::sync::get_resource_as::<Arc<AtomicBool>>(self.key);
        Ok(Arc::new(match bound {
            Some(flag) => CountingTx {
                existing: true,
                rollback_only: (*flag).clone(),
            },
            None => CountingTx {
                existing: false,
                rollback_only: Arc::new(AtomicBool::new(false)),
            },
        }))
    }
    fn is_existing_transaction(&self, tx: &TxObject) -> bool {
        tx.as_any()
            .downcast_ref::<CountingTx>()
            .is_some_and(|t| t.existing)
    }
    fn do_begin<'a>(
        &'a self,
        tx: &'a TxObject,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            *self.last_definition.lock().unwrap() = Some(def.clone());
            self.begun.fetch_add(1, Ordering::SeqCst);
            self.inflight.fetch_add(1, Ordering::SeqCst);
            let t = tx.as_any().downcast_ref::<CountingTx>().unwrap();
            ultrafast_tx::sync::bind_resource(self.key, Arc::new(t.rollback_only.clone()))?;
            Ok(())
        })
    }
    fn do_suspend(
        &self,
        _tx: &TxObject,
    ) -> Result<ultrafast_tx::SuspendedObject, TransactionError> {
        let r = ultrafast_tx::sync::unbind_resource(self.key)?;
        Ok(Box::new(r))
    }
    fn do_resume(
        &self,
        _tx: Option<&TxObject>,
        s: ultrafast_tx::SuspendedObject,
    ) -> Result<(), TransactionError> {
        let r = s.downcast::<ultrafast_tx::sync::Resource>().unwrap();
        ultrafast_tx::sync::bind_resource(self.key, *r)
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollbacks.fetch_add(1, Ordering::SeqCst);
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_set_rollback_only(&self, s: &TransactionStatus) -> Result<(), TransactionError> {
        if let Some(t) = s.transaction_as::<CountingTx>() {
            t.rollback_only.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
    fn do_cleanup_after_completion(&self, _tx: &TxObject) {
        let _ = ultrafast_tx::sync::unbind_resource_if_possible(self.key);
    }
    fn create_savepoint<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<ultrafast_tx::Savepoint, TransactionError>> {
        Box::pin(async { Ok(Box::new(()) as ultrafast_tx::Savepoint) })
    }
    fn rollback_to_savepoint<'a>(
        &'a self,
        _s: &'a TransactionStatus,
        _sp: &'a ultrafast_tx::Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
}
