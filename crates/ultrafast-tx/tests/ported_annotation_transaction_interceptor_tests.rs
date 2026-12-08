#![allow(non_snake_case)]
//! Ports of Spring's `AnnotationTransactionInterceptorTests` (spring-tx): class-level
//! `@Transactional` (here `#[transactional]` on an `impl` block, applied to every `pub async
//! fn`), method-level overrides, and rollback on failures. Spring's `CompletableFuture`
//! methods are `async fn`s returning `Result` here.

mod common;

use std::sync::Arc;

use common::CallCountingTransactionManager;
use ultrafast_tx::sync;
use ultrafast_tx::{
    SharedTransactionManager, TransactionError, transactional, with_transaction_manager,
};

#[derive(Debug)]
enum Failure {
    IllegalState,
    IllegalArgument,
    Exception,
    Tx(#[allow(dead_code)] String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Failure {}
impl From<TransactionError> for Failure {
    fn from(e: TransactionError) -> Self {
        Failure::Tx(e.to_string())
    }
}

fn assert_tx(read_only: bool) {
    assert!(sync::is_actual_transaction_active());
    assert_eq!(sync::is_current_transaction_read_only(), read_only);
}

fn ptm() -> (
    Arc<CallCountingTransactionManager>,
    SharedTransactionManager,
) {
    let tm = Arc::new(CallCountingTransactionManager::default());
    let shared: SharedTransactionManager = tm.clone();
    (tm, shared)
}

fn assert_get_transaction_and_commit_count(tm: &CallCountingTransactionManager, n: usize) {
    let (begun, commits, _, _) = tm.counts();
    assert_eq!((begun, commits), (n, n));
}

fn assert_get_transaction_and_rollback_count(tm: &CallCountingTransactionManager, n: usize) {
    let (begun, _, rollbacks, _) = tm.counts();
    assert_eq!((begun, rollbacks), (n, n));
}

struct TestClassLevelOnly;
#[transactional]
impl TestClassLevelOnly {
    pub async fn do_something(&self) {
        assert_tx(false);
    }
    pub async fn do_something_else(&self) {
        assert_tx(false);
    }
}

struct TestWithSingleMethodOverride;
#[transactional]
impl TestWithSingleMethodOverride {
    pub async fn do_something(&self) {
        assert_tx(false);
    }
    #[transactional(read_only)]
    pub async fn do_something_else(&self) {
        assert_tx(true);
    }
    pub async fn do_something_completely_else(&self) {
        assert_tx(false);
    }
}

struct TestWithSingleMethodOverrideInverted;
#[transactional(read_only)]
impl TestWithSingleMethodOverrideInverted {
    #[transactional]
    pub async fn do_something(&self) {
        assert_tx(false);
    }
    pub async fn do_something_else(&self) {
        assert_tx(true);
    }
    pub async fn do_something_completely_else(&self) {
        assert_tx(true);
    }
}

struct TestWithMultiMethodOverride;
#[transactional]
impl TestWithMultiMethodOverride {
    #[transactional(read_only)]
    pub async fn do_something(&self) {
        assert_tx(true);
    }
    #[transactional(read_only)]
    pub async fn do_something_else(&self) {
        assert_tx(true);
    }
    pub async fn do_something_completely_else(&self) {
        assert_tx(false);
    }
}

struct TestWithExceptions;
#[transactional]
impl TestWithExceptions {
    pub async fn do_something_erroneous(&self) -> Result<(), Failure> {
        assert_tx(false);
        Err(Failure::IllegalState)
    }
    pub async fn do_something_else_erroneous(&self) -> Result<(), Failure> {
        assert_tx(false);
        Err(Failure::IllegalArgument)
    }
    #[transactional(rollback_for(Failure))]
    pub async fn do_something_else_with_checked_exception_and_rollback_rule(
        &self,
    ) -> Result<(), Failure> {
        assert_tx(false);
        Err(Failure::Exception)
    }
}

struct TestWithCompletableFuture;
#[transactional]
impl TestWithCompletableFuture {
    pub async fn do_something(&self) -> Result<String, Failure> {
        assert_tx(false);
        Ok("ok".into())
    }
    pub async fn do_something_erroneous(&self) -> Result<String, Failure> {
        assert_tx(false);
        Err(Failure::IllegalState)
    }
    #[transactional(rollback_for(Failure))]
    pub async fn do_something_erroneous_with_checked_exception_and_rollback_rule(
        &self,
    ) -> Result<String, Failure> {
        assert_tx(false);
        Err(Failure::Exception)
    }
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__class_level_only() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let proxy = TestClassLevelOnly;
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 1);
        proxy.do_something_else().await;
        assert_get_transaction_and_commit_count(&tm, 2);
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 3);
        proxy.do_something_else().await;
        assert_get_transaction_and_commit_count(&tm, 4);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_single_method_override() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let proxy = TestWithSingleMethodOverride;
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 1);
        proxy.do_something_else().await;
        assert_get_transaction_and_commit_count(&tm, 2);
        proxy.do_something_completely_else().await;
        assert_get_transaction_and_commit_count(&tm, 3);
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 4);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_single_method_override_inverted() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let proxy = TestWithSingleMethodOverrideInverted;
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 1);
        proxy.do_something_else().await;
        assert_get_transaction_and_commit_count(&tm, 2);
        proxy.do_something_completely_else().await;
        assert_get_transaction_and_commit_count(&tm, 3);
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 4);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_multi_method_override() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let proxy = TestWithMultiMethodOverride;
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 1);
        proxy.do_something_else().await;
        assert_get_transaction_and_commit_count(&tm, 2);
        proxy.do_something_completely_else().await;
        assert_get_transaction_and_commit_count(&tm, 3);
        proxy.do_something().await;
        assert_get_transaction_and_commit_count(&tm, 4);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_rollback_on_runtime_exception() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let proxy = TestWithExceptions;
        let e = proxy.do_something_erroneous().await.unwrap_err();
        assert!(matches!(e, Failure::IllegalState), "{e}");
        assert_get_transaction_and_rollback_count(&tm, 1);
        let e = proxy.do_something_else_erroneous().await.unwrap_err();
        assert!(matches!(e, Failure::IllegalArgument), "{e}");
        assert_get_transaction_and_rollback_count(&tm, 2);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_rollback_on_checked_exception_and_rollback_rule()
 {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let e = TestWithExceptions
            .do_something_else_with_checked_exception_and_rollback_rule()
            .await
            .unwrap_err();
        assert!(matches!(e, Failure::Exception), "{e}");
        assert_get_transaction_and_rollback_count(&tm, 1);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_completable_future_success() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        assert_eq!(
            TestWithCompletableFuture.do_something().await.unwrap(),
            "ok"
        );
        assert_get_transaction_and_commit_count(&tm, 1);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_completable_future_runtime_exception() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let e = TestWithCompletableFuture
            .do_something_erroneous()
            .await
            .unwrap_err();
        assert!(matches!(e, Failure::IllegalState), "{e}");
        assert_get_transaction_and_rollback_count(&tm, 1);
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_completable_future_checked_exception_and_rollback_rule()
 {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let e = TestWithCompletableFuture
            .do_something_erroneous_with_checked_exception_and_rollback_rule()
            .await
            .unwrap_err();
        assert!(matches!(e, Failure::Exception), "{e}");
        assert_get_transaction_and_rollback_count(&tm, 1);
    })
    .await;
}
