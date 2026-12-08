#![allow(non_snake_case)]
//! Ports of Spring's `AbstractReactiveTransactionAspectTests` (spring-tx). Spring's
//! reactive `TestBean` returns `Mono`/`Publisher`; here its methods are `async fn`s and the
//! `ReactiveTransactionManager` is ultrafast's one async `PlatformTransactionManager`, driven
//! through `invoke_within_transaction` (what `#[transactional]` expands to).

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{CallCountingTransactionManager, Plain, TestTransactionManager};
use ultrafast_tx::{
    BoxFuture, ManagerSettings, RollbackRule, Thrown, TransactionAttribute, TransactionDefinition,
    TransactionError, TransactionManagerSpi, TransactionStatus, TxError, TxObject,
    current_transaction_status, invoke_within_transaction, invoke_within_transaction_infallible,
};

#[derive(Debug, PartialEq)]
struct AppError(&'static str);
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for AppError {}

/// Spring: `DefaultTestBean`.
#[derive(Default)]
struct DefaultTestBean {
    name: Mutex<Option<String>>,
}

impl DefaultTestBean {
    async fn get_name(&self) -> Option<String> {
        self.name.lock().unwrap().clone()
    }
    async fn set_name(&self, name: &str) {
        *self.name.lock().unwrap() = Some(name.to_string());
    }
    async fn exceptional(&self, t: Option<AppError>) -> Result<(), AppError> {
        match t {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

/// A manager whose commit or rollback fails (Spring: `rtm.commit/rollback` returning
/// `Mono.error(new TransactionSystemException("system exception"))`), or whose begin fails.
#[derive(Default)]
struct ScriptedManager {
    settings: ManagerSettings,
    fail_begin: bool,
    commit_error: Option<TransactionError>,
    rollback_error: Option<TransactionError>,
    commits: AtomicUsize,
    rollbacks: AtomicUsize,
}

impl TransactionManagerSpi for ScriptedManager {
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
            if self.fail_begin {
                return Err(TransactionError::CannotCreateTransaction {
                    message: "foobar".into(),
                    source: None,
                });
            }
            Ok(())
        })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.commit_error.clone().map_or(Ok(()), Err)
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollbacks.fetch_add(1, Ordering::SeqCst);
            self.rollback_error.clone().map_or(Ok(()), Err)
        })
    }
}

fn counting() -> CallCountingTransactionManager {
    CallCountingTransactionManager::default()
}

fn txatt() -> TransactionAttribute {
    TransactionAttribute::new()
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__no_transaction() {
    let rtm = counting();
    let tb = DefaultTestBean::default();
    assert!(current_transaction_status().is_err());
    assert_eq!(tb.get_name().await, None);
    assert!(current_transaction_status().is_err());
    // expect no calls
    assert_eq!(rtm.counts(), (0, 0, 0, 0));
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__transaction_should_succeed() {
    let rtm = counting();
    let tb = DefaultTestBean::default();
    let name = invoke_within_transaction_infallible(&rtm, &txatt(), || tb.get_name())
        .await
        .unwrap();
    assert_eq!(name, None);
    assert_eq!(rtm.counts(), (1, 1, 0, 0));
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__two_transactions_should_succeed() {
    let rtm = counting();
    let tb = DefaultTestBean::default();
    invoke_within_transaction_infallible(&rtm, &txatt(), || tb.get_name())
        .await
        .unwrap();
    invoke_within_transaction_infallible(&rtm, &txatt(), || tb.set_name("myName"))
        .await
        .unwrap();
    assert_eq!(rtm.counts(), (2, 2, 0, 0));
    assert_eq!(tb.get_name().await.as_deref(), Some("myName"));
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__transaction_should_succeed_with_not_new() {
    let rtm = TestTransactionManager::new(true, true);
    let tb = DefaultTestBean::default();
    invoke_within_transaction_infallible(&rtm, &txatt(), || async {
        assert!(!current_transaction_status().unwrap().is_new_transaction());
        tb.get_name().await
    })
    .await
    .unwrap();
    // commit(status) is called; participating, so no physical begin/commit.
    let (begin, commit, rollback, _) = rtm.flags();
    assert!(!begin && !commit && !rollback);
}

fn rule_attr(should_rollback: bool) -> TransactionAttribute {
    let rule = if should_rollback {
        RollbackRule::of::<AppError>()
    } else {
        RollbackRule::no_rollback_of::<AppError>()
    };
    TransactionAttribute::with_rules(TransactionDefinition::with_defaults(), vec![rule])
}

/// Spring: `doTestRollbackOnException(ex, shouldRollback, rollbackException)`.
async fn do_test_rollback_on_exception(should_rollback: bool, rollback_exception: bool) {
    let rtm = ScriptedManager {
        commit_error: (rollback_exception && !should_rollback)
            .then(|| TransactionError::system_msg("system exception")),
        rollback_error: (rollback_exception && should_rollback)
            .then(|| TransactionError::system_msg("system exception")),
        ..Default::default()
    };
    let tb = DefaultTestBean::default();
    let r: Result<(), TxError<AppError>> = invoke_within_transaction(
        &rtm,
        &rule_attr(should_rollback),
        || tb.exceptional(Some(AppError("ex"))),
        |e| Thrown::of_error(e),
    )
    .await;
    match r {
        Err(TxError::Transaction(t)) if rollback_exception => {
            assert_eq!(t.spring_name(), "TransactionSystemException");
        }
        Err(TxError::Application(e)) if !rollback_exception => assert_eq!(e, AppError("ex")),
        other => panic!("Caught wrong exception: {other:?}"),
    }
    let (commits, rollbacks) = (
        rtm.commits.load(Ordering::SeqCst),
        rtm.rollbacks.load(Ordering::SeqCst),
    );
    if should_rollback {
        assert_eq!((commits, rollbacks), (0, 1));
    } else {
        assert_eq!((commits, rollbacks), (1, 0));
    }
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__rollback_on_checked_exception() {
    do_test_rollback_on_exception(true, false).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__no_rollback_on_checked_exception() {
    do_test_rollback_on_exception(false, false).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__rollback_on_unchecked_exception() {
    do_test_rollback_on_exception(true, false).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__no_rollback_on_unchecked_exception() {
    do_test_rollback_on_exception(false, false).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__rollback_on_checked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception(true, true).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__no_rollback_on_checked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception(false, true).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__rollback_on_unchecked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception(true, true).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__no_rollback_on_unchecked_exception_with_rollback_exception()
 {
    do_test_rollback_on_exception(false, true).await;
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__cannot_create_transaction() {
    let rtm = ScriptedManager {
        fail_begin: true,
        ..Default::default()
    };
    let r = invoke_within_transaction_infallible(&rtm, &txatt(), || async {
        panic!("Shouldn't have invoked target method when couldn't create transaction");
    })
    .await;
    let e: TransactionError = r.unwrap_err();
    assert_eq!(e.spring_name(), "CannotCreateTransactionException");
}

#[tokio::test]
async fn abstract_reactive_transaction_aspect_tests__cannot_commit_transaction() {
    let rtm = ScriptedManager {
        commit_error: Some(TransactionError::UnexpectedRollback("foobar".into())),
        ..Default::default()
    };
    let tb = DefaultTestBean::default();
    let name = "new name";
    let e = invoke_within_transaction_infallible(&rtm, &txatt(), || tb.set_name(name))
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "UnexpectedRollbackException");
    // Should have invoked target and changed name.
    assert_eq!(tb.get_name().await.as_deref(), Some(name));
}
