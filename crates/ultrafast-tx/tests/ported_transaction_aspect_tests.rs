#![allow(non_snake_case)]
//! Ports of the remaining `AbstractTransactionAspectTests` methods (spring-tx):
//! participation in an existing transaction and a manager whose commit/rollback fails
//! (`TransactionSystemException` replaces the application exception). Spring runs them
//! through a `TransactionInterceptor` proxy; here through `invoke_within_transaction`,
//! the function `#[transactional]` expands to.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Plain, TestTransactionManager};
use ultrafast_tx::{
    BoxFuture, ManagerSettings, PlatformTransactionManager, RollbackRule, Thrown,
    TransactionAttribute, TransactionDefinition, TransactionError, TransactionManagerSpi,
    TransactionStatus, TxError, TxObject, current_transaction_status, invoke_within_transaction,
    invoke_within_transaction_infallible,
};

#[derive(Debug, PartialEq)]
struct AppError(&'static str);

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for AppError {}

/// Spring: a mocked `PlatformTransactionManager` whose `rollback(status)` or
/// `commit(status)` throws `TransactionSystemException("system exception")`.
#[derive(Default)]
struct FailingCompletionManager {
    settings: ManagerSettings,
    fail_commit: bool,
    fail_rollback: bool,
    commits: AtomicUsize,
    rollbacks: AtomicUsize,
}

impl TransactionManagerSpi for FailingCompletionManager {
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
        Box::pin(async { Ok(()) })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.commits.fetch_add(1, Ordering::SeqCst);
            if self.fail_commit {
                return Err(TransactionError::system_msg("system exception"));
            }
            Ok(())
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollbacks.fetch_add(1, Ordering::SeqCst);
            if self.fail_rollback {
                return Err(TransactionError::system_msg("system exception"));
            }
            Ok(())
        })
    }
}

/// Spring: `DefaultTransactionAttribute` whose `rollbackOn` returns `should_rollback`.
fn attribute(should_rollback: bool) -> TransactionAttribute {
    let rule = if should_rollback {
        RollbackRule::of::<AppError>()
    } else {
        RollbackRule::no_rollback_of::<AppError>()
    };
    TransactionAttribute::with_rules(TransactionDefinition::with_defaults(), vec![rule])
}

/// Spring: `doTestRollbackOnException(ex, shouldRollback, rollbackException = true)`.
async fn do_test_rollback_on_exception_with_rollback_exception(should_rollback: bool) {
    let tm = FailingCompletionManager {
        fail_commit: !should_rollback,
        fail_rollback: should_rollback,
        ..Default::default()
    };
    let attr = attribute(should_rollback);
    assert_eq!(
        attr.rollback_on(&Thrown::of_error(&AppError("ex"))),
        should_rollback
    );
    let r: Result<(), TxError<AppError>> = invoke_within_transaction(
        &tm,
        &attr,
        || async { Err(AppError("ex")) },
        |e| Thrown::of_error(e),
    )
    .await;
    match r {
        Err(TxError::Transaction(t)) => {
            assert_eq!(
                t.spring_name(),
                "TransactionSystemException",
                "Caught wrong exception"
            );
            assert!(t.to_string().contains("system exception"), "{t}");
        }
        other => panic!("Caught wrong exception: {other:?}"),
    }
    if should_rollback {
        assert_eq!(tm.rollbacks.load(Ordering::SeqCst), 1);
        assert_eq!(tm.commits.load(Ordering::SeqCst), 0);
    } else {
        assert_eq!(tm.commits.load(Ordering::SeqCst), 1);
        assert_eq!(tm.rollbacks.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__rollback_on_checked_exception_with_rollback_exception()
{
    do_test_rollback_on_exception_with_rollback_exception(true).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__no_rollback_on_checked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception_with_rollback_exception(false).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__rollback_on_unchecked_exception_with_rollback_exception()
 {
    // Rust has no checked/unchecked split: the same rule decides; the panic path of an
    // unchecked exception with a failing rollback is covered below.
    do_test_rollback_on_exception_with_rollback_exception(true).await;
    let tm = FailingCompletionManager {
        fail_rollback: true,
        ..Default::default()
    };
    let attr = TransactionAttribute::new();
    let caught = tokio::spawn(async move {
        let _ = invoke_within_transaction_infallible(&tm, &attr, || async {
            panic!("unchecked");
        })
        .await;
    })
    .await
    .unwrap_err();
    // The original panic is resumed after the (failing) rollback.
    assert!(caught.is_panic());
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__no_rollback_on_unchecked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception_with_rollback_exception(false).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__transaction_should_succeed_with_not_new() {
    // The manager reports an existing transaction: the call participates (not new), and the
    // interceptor still calls commit(status), which does not commit physically.
    let tm = TestTransactionManager::new(true, true);
    let attr = TransactionAttribute::new();
    assert!(current_transaction_status().is_err());
    let name = invoke_within_transaction_infallible(&tm, &attr, || async {
        let status = current_transaction_status().unwrap();
        assert!(!status.is_new_transaction());
        "name"
    })
    .await
    .unwrap();
    assert_eq!(name, "name");
    assert!(current_transaction_status().is_err());
    let (begin, commit, rollback, rollback_only) = tm.flags();
    assert!(!begin, "no new transaction begun");
    assert!(!commit, "participating commit is not a physical commit");
    assert!(!rollback);
    assert!(!rollback_only);
    let _: &dyn PlatformTransactionManager = &tm;
}
