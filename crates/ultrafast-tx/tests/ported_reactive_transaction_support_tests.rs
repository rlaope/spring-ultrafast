#![allow(non_snake_case)]
//! Ports of Spring's `ReactiveTransactionSupportTests` and `TransactionalOperatorTests`
//! (spring-tx). ultrafast has one async `PlatformTransactionManager` (Spring's reactive
//! `ReactiveTransactionManager` and imperative one in one contract) and `TransactionTemplate`
//! plays `TransactionalOperator`: `Mono`/`Flux` sources are Rust futures here, and
//! cancellation is dropping the future.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::{Plain, TestListener, TestTransactionManager};
use ultrafast_tx::{
    BoxFuture, ManagerFlags, ManagerSettings, PlatformTransactionManager, Propagation,
    SharedTransactionManager, SynchronizationMode, TransactionDefinition, TransactionError,
    TransactionManagerSpi, TransactionStatus, TransactionTemplate, TxError, TxObject, scoped,
};

fn def(p: Propagation) -> TransactionDefinition {
    TransactionDefinition::new(p)
}

/// Spring: `ReactiveTestTransactionManager(existing, commitFailure, rollbackFailure)`.
struct FailingManager {
    settings: ManagerSettings,
    fail_commit: bool,
    fail_rollback: bool,
    begin: AtomicBool,
    commit: AtomicBool,
    rollback: AtomicBool,
    cleanup: AtomicBool,
}

impl FailingManager {
    fn new(fail_commit: bool, fail_rollback: bool) -> Self {
        FailingManager {
            settings: ManagerSettings::with_flags(ManagerFlags {
                synchronization: SynchronizationMode::Never,
                ..Default::default()
            }),
            fail_commit,
            fail_rollback,
            begin: AtomicBool::new(false),
            commit: AtomicBool::new(false),
            rollback: AtomicBool::new(false),
            cleanup: AtomicBool::new(false),
        }
    }
    fn flags(&self) -> (bool, bool, bool, bool) {
        (
            self.begin.load(Ordering::SeqCst),
            self.commit.load(Ordering::SeqCst),
            self.rollback.load(Ordering::SeqCst),
            self.cleanup.load(Ordering::SeqCst),
        )
    }
}

impl TransactionManagerSpi for FailingManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        Ok(Arc::new(Plain))
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a TxObject,
        _def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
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
            if self.fail_commit {
                return Err(TransactionError::system_msg("Forced failure on commit"));
            }
            Ok(())
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollback.store(true, Ordering::SeqCst);
            if self.fail_rollback {
                return Err(TransactionError::system_msg("Forced failure on rollback"));
            }
            Ok(())
        })
    }
    fn do_cleanup_after_completion(&self, _tx: &TxObject) {
        self.cleanup.store(true, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------ ReactiveTransactionSupportTests

#[tokio::test]
async fn reactive_transaction_support_tests__no_existing_transaction() {
    scoped(async {
        let tm = TestTransactionManager::new(false, true);
        let s = tm
            .get_transaction(Some(&def(Propagation::Supports)))
            .await
            .unwrap();
        assert!(!s.has_transaction());
        let s = tm
            .get_transaction(Some(&def(Propagation::Required)))
            .await
            .unwrap();
        assert!(s.has_transaction());
        assert!(s.is_new_transaction());
        let e = tm
            .get_transaction(Some(&def(Propagation::Mandatory)))
            .await
            .unwrap_err();
        assert_eq!(e.spring_name(), "IllegalTransactionStateException");
    })
    .await;
}

#[tokio::test]
async fn reactive_transaction_support_tests__existing_transaction() {
    scoped(async {
        let tm = TestTransactionManager::new(true, true);
        for p in [
            Propagation::Supports,
            Propagation::Required,
            Propagation::Mandatory,
        ] {
            let s = tm.get_transaction(Some(&def(p))).await.unwrap();
            assert!(s.transaction().is_some());
            assert!(!s.is_new_transaction());
        }
    })
    .await;
}

/// Begin, then commit / rollback / rollback-only + commit, with a listener.
async fn complete(existing: bool, action: &str) -> (TestTransactionManager, Arc<TestListener>) {
    let tm = TestTransactionManager::new(existing, true);
    let tl = Arc::new(TestListener::default());
    tm.settings().add_listener(tl.clone());
    scoped(async {
        let s = tm
            .get_transaction(Some(&TransactionDefinition::with_defaults()))
            .await
            .unwrap();
        match action {
            "commit" => tm.commit(&s).await.unwrap(),
            "rollback" => tm.rollback(&s).await.unwrap(),
            _ => {
                s.set_rollback_only();
                tm.commit(&s).await.unwrap();
            }
        }
    })
    .await;
    (tm, tl)
}

#[tokio::test]
async fn reactive_transaction_support_tests__commit_without_existing_transaction() {
    let (tm, tl) = complete(false, "commit").await;
    assert_eq!(tm.flags(), (true, true, false, false));
    assert_eq!(tl.get(), [true, true, true, true, false, false]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__rollback_without_existing_transaction() {
    let (tm, tl) = complete(false, "rollback").await;
    assert_eq!(tm.flags(), (true, false, true, false));
    assert_eq!(tl.get(), [true, true, false, false, true, true]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__rollback_only_without_existing_transaction() {
    let (tm, tl) = complete(false, "rollback-only").await;
    assert_eq!(tm.flags(), (true, false, true, false));
    assert_eq!(tl.get(), [true, true, false, false, true, true]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__commit_with_existing_transaction() {
    let (tm, tl) = complete(true, "commit").await;
    assert_eq!(tm.flags(), (false, false, false, false));
    assert_eq!(tl.get(), [false; 6]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__rollback_with_existing_transaction() {
    let (tm, tl) = complete(true, "rollback").await;
    assert_eq!(
        tm.flags(),
        (false, false, false, true),
        "setRollbackOnly called"
    );
    assert_eq!(tl.get(), [false; 6]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__rollback_only_with_existing_transaction() {
    let (tm, tl) = complete(true, "rollback-only").await;
    assert_eq!(
        tm.flags(),
        (false, false, false, true),
        "setRollbackOnly called"
    );
    assert_eq!(tl.get(), [false; 6]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__transaction_template() {
    let tm = Arc::new(FailingManager::new(false, false));
    let shared: SharedTransactionManager = tm.clone();
    let tt = TransactionTemplate::new(shared);
    let v = tt
        .execute(|_s| async { Ok::<_, ()>("Walter") })
        .await
        .unwrap();
    assert_eq!(v, "Walter");
    assert_eq!(tm.flags(), (true, true, false, true));
}

#[tokio::test]
async fn reactive_transaction_support_tests__transaction_template_with_exception() {
    let tm = Arc::new(FailingManager::new(false, false));
    let shared: SharedTransactionManager = tm.clone();
    let tt = TransactionTemplate::new(shared);
    let r: Result<(), _> = tt
        .execute(|_s| async { Err("Some application exception") })
        .await;
    assert!(matches!(
        r,
        Err(TxError::Application("Some application exception"))
    ));
    assert_eq!(tm.flags(), (true, false, true, true));
}

#[tokio::test]
async fn reactive_transaction_support_tests__error_in_commit_does_initiate_rollback_after_commit() {
    let tm = Arc::new(FailingManager::new(true, false));
    tm.settings.update(|f| f.rollback_on_commit_failure = true);
    let tl = Arc::new(TestListener::default());
    tm.settings.add_listener(tl.clone());
    let shared: SharedTransactionManager = tm.clone();
    let r = TransactionTemplate::new(shared)
        .execute(|_s| async { Ok::<_, ()>("bar") })
        .await;
    match r {
        Err(TxError::Transaction(e)) => assert!(e.to_string().contains("Forced failure on commit")),
        other => panic!("expected the commit failure, got {other:?}"),
    }
    assert_eq!(tm.flags(), (true, true, true, true));
    // beforeBegin, afterBegin, beforeCommit; no afterCommit; afterRollback.
    assert_eq!(tl.get(), [true, true, true, false, false, true]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__begin_failure() {
    let tm = TestTransactionManager::new(false, false);
    let tl = Arc::new(TestListener::default());
    tm.settings().add_listener(tl.clone());
    let e = scoped(async {
        tm.get_transaction(Some(&TransactionDefinition::with_defaults()))
            .await
            .unwrap_err()
    })
    .await;
    assert_eq!(e.spring_name(), "CannotCreateTransactionException");
    assert_eq!(tl.get(), [true, true, false, false, false, false]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__commit_failure() {
    let tm = Arc::new(FailingManager::new(true, false));
    let tl = Arc::new(TestListener::default());
    tm.settings.add_listener(tl.clone());
    let e = scoped(async {
        let s = tm
            .get_transaction(Some(&TransactionDefinition::with_defaults()))
            .await
            .unwrap();
        tm.commit(&s).await.unwrap_err()
    })
    .await;
    assert_eq!(e.spring_name(), "TransactionSystemException");
    assert_eq!(tl.get(), [true, true, true, true, false, false]);
}

#[tokio::test]
async fn reactive_transaction_support_tests__rollback_failure() {
    let tm = Arc::new(FailingManager::new(false, true));
    let tl = Arc::new(TestListener::default());
    tm.settings.add_listener(tl.clone());
    let e = scoped(async {
        let s = tm
            .get_transaction(Some(&TransactionDefinition::with_defaults()))
            .await
            .unwrap();
        tm.rollback(&s).await.unwrap_err()
    })
    .await;
    assert_eq!(e.spring_name(), "TransactionSystemException");
    assert_eq!(tl.get(), [true, true, false, false, true, true]);
}

// ------------------------------------------------------------------ TransactionalOperatorTests

fn operator(tm: &Arc<FailingManager>) -> TransactionTemplate {
    let shared: SharedTransactionManager = tm.clone();
    TransactionTemplate::new(shared)
}

#[tokio::test]
async fn transactional_operator_tests__commit_with_mono() {
    let tm = Arc::new(FailingManager::new(false, false));
    let v = operator(&tm)
        .execute(|_s| async { Ok::<_, ()>(true) })
        .await
        .unwrap();
    assert!(v);
    let (_, commit, rollback, _) = tm.flags();
    assert!(commit);
    assert!(!rollback);
}

#[tokio::test]
async fn transactional_operator_tests__mono_subscription_not_cancelled() {
    let tm = Arc::new(FailingManager::new(false, false));
    let cancelled = Arc::new(AtomicBool::new(true));
    let c = cancelled.clone();
    let v = operator(&tm)
        .execute(|_s| async move {
            let r = Ok::<_, ()>(true);
            c.store(false, Ordering::SeqCst);
            r
        })
        .await
        .unwrap();
    assert!(v);
    let (_, commit, rollback, _) = tm.flags();
    assert!(commit);
    assert!(!rollback);
    assert!(
        !cancelled.load(Ordering::SeqCst),
        "the source ran to completion"
    );
}

/// Dropping a pending source (Spring: cancelling the subscription) rolls back.
async fn cancel_pending() -> (Arc<FailingManager>, bool) {
    struct OnDrop(Arc<AtomicBool>);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let tm = Arc::new(FailingManager::new(false, false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let c = cancelled.clone();
    let op = operator(&tm);
    let fut = op.execute(|_s| async move {
        let _guard = OnDrop(c);
        std::future::pending::<Result<(), ()>>().await
    });
    let timed_out = tokio::time::timeout(Duration::from_millis(50), fut).await;
    assert!(timed_out.is_err(), "the source never completes");
    (tm, cancelled.load(Ordering::SeqCst))
}

#[tokio::test]
async fn transactional_operator_tests__cancellation_propagated_to_mono() {
    let (tm, cancelled) = cancel_pending().await;
    let (begin, commit, _, cleanup) = tm.flags();
    assert!(begin);
    assert!(!commit);
    // The abandoned transaction is released (Spring: rolled back) without a commit.
    assert!(cleanup);
    assert!(cancelled);
}

#[tokio::test]
async fn transactional_operator_tests__rollback_with_mono() {
    let tm = Arc::new(FailingManager::new(false, false));
    let r: Result<(), _> = operator(&tm)
        .execute(|_s| async { Err("IllegalStateException") })
        .await;
    assert!(matches!(
        r,
        Err(TxError::Application("IllegalStateException"))
    ));
    let (_, commit, rollback, _) = tm.flags();
    assert!(!commit);
    assert!(rollback);
}

#[tokio::test]
async fn transactional_operator_tests__commit_failure_with_mono() {
    let tm = Arc::new(FailingManager::new(true, false));
    let r = operator(&tm)
        .execute(|_s| async { Ok::<_, ()>(true) })
        .await;
    match r {
        Err(TxError::Transaction(e)) => assert_eq!(e.spring_name(), "TransactionSystemException"),
        other => panic!("expected the commit failure, got {other:?}"),
    }
    let (_, commit, rollback, _) = tm.flags();
    assert!(commit, "commit subscribed once");
    assert!(!rollback, "rollback not subscribed");
}

#[tokio::test]
async fn transactional_operator_tests__commit_with_flux() {
    let tm = Arc::new(FailingManager::new(false, false));
    let v = operator(&tm)
        .execute(|_s| async { Ok::<_, ()>(vec![1, 2, 3, 4]) })
        .await
        .unwrap();
    assert_eq!(v.len(), 4);
    let (_, commit, rollback, _) = tm.flags();
    assert!(commit);
    assert!(!rollback);
}

#[tokio::test]
async fn transactional_operator_tests__rollback_with_flux() {
    let tm = Arc::new(FailingManager::new(false, false));
    let r: Result<Vec<i32>, _> = operator(&tm)
        .execute(|_s| async { Err("IllegalStateException") })
        .await;
    assert!(r.is_err());
    let (_, commit, rollback, _) = tm.flags();
    assert!(!commit);
    assert!(rollback);
}

#[tokio::test]
async fn transactional_operator_tests__commit_failure_with_flux() {
    let tm = Arc::new(FailingManager::new(true, false));
    let r = operator(&tm)
        .execute(|_s| async { Ok::<_, ()>(vec![1, 2, 3, 4]) })
        .await;
    assert!(matches!(r, Err(TxError::Transaction(_))));
    let (_, commit, rollback, _) = tm.flags();
    assert!(commit);
    assert!(!rollback);
}

#[tokio::test]
async fn transactional_operator_tests__cancellation_propagated_to_flux() {
    let (tm, cancelled) = cancel_pending().await;
    let (begin, commit, _, cleanup) = tm.flags();
    assert!(begin);
    assert!(!commit);
    assert!(cleanup);
    assert!(cancelled);
}

/// The action fails and the rollback fails too: the rollback failure is reported.
async fn rollback_failure(items: usize) {
    let tm = Arc::new(FailingManager::new(false, true));
    let r: Result<Vec<i32>, _> = operator(&tm)
        .execute(|_s| async move {
            let produced: Vec<i32> = (1..=items as i32).collect();
            assert_eq!(produced.len(), items);
            Err("IllegalStateException")
        })
        .await;
    match r {
        Err(TxError::Transaction(e)) => {
            assert_eq!(e.spring_name(), "TransactionSystemException");
            assert!(e.to_string().contains("Forced failure on rollback"), "{e}");
        }
        other => panic!("expected the rollback failure, got {other:?}"),
    }
    let (_, commit, rollback, _) = tm.flags();
    assert!(!commit, "commit not subscribed");
    assert!(rollback, "rollback subscribed once");
}

#[tokio::test]
async fn transactional_operator_tests__rollback_failure_with_mono() {
    rollback_failure(0).await;
}

#[tokio::test]
async fn transactional_operator_tests__rollback_failure_with_flux() {
    rollback_failure(3).await;
}
