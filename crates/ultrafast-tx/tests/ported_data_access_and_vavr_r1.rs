#![allow(non_snake_case)]
//! R1 ports (spring-tx): `DataAccessUtilsTests#withDate` and the Vavr `Try` methods of
//! `AnnotationTransactionInterceptorTests`. A Vavr `Try<String>` is a `Result<String, E>`
//! here: `#[transactional]` inspects the returned `Result` the way Spring inspects
//! `Try.isFailure()`.

mod common;

use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

use common::CallCountingTransactionManager;
use ultrafast_tx::dao::{AsNumber, ResultValue};
use ultrafast_tx::sync;
use ultrafast_tx::{
    DataAccessUtils as U, SharedTransactionManager, TransactionError, transactional,
    with_transaction_manager,
};

// ------------------------------------------------------------- DataAccessUtilsTests#withDate

/// Spring: `java.util.Date` (not a number, `toString()` gives its text form).
#[derive(Clone, Debug, PartialEq)]
struct Date(SystemTime);

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Date({:?})", self.0)
    }
}

impl AsNumber for Date {
    fn as_i64(&self) -> Option<i64> {
        None
    }
}

impl ResultValue for Date {
    type Value = Date;
    fn value(&self) -> Option<&Date> {
        Some(self)
    }
}

#[test]
fn data_access_utils_tests__with_date() {
    let date = Date(SystemTime::now());
    let col = vec![date.clone()];

    assert_eq!(U::unique_result(&col).unwrap(), Some(date.clone()));
    assert_eq!(U::required_unique_result(&col).unwrap(), date);
    assert_eq!(U::string_result(&col).unwrap(), date.to_string());
    assert_eq!(U::required_single_result(&col).unwrap(), date);
    assert_eq!(U::single_result(&col).unwrap(), Some(date.clone()));
    assert_eq!(
        U::single_result_iter(col.iter().cloned()).unwrap(),
        Some(date.clone())
    );
    assert_eq!(U::optional_result(&col).unwrap(), Some(date.clone()));
    assert_eq!(
        U::optional_result_iter(col.iter().cloned()).unwrap(),
        Some(date.clone())
    );
    let e = U::int_result(&col).unwrap_err();
    assert!(e.is_a("TypeMismatchDataAccessException"), "{e}");
    let e = U::long_result(&col).unwrap_err();
    assert!(e.is_a("TypeMismatchDataAccessException"), "{e}");
}

// ------------------------------------------- AnnotationTransactionInterceptorTests (Vavr Try)

#[derive(Debug)]
enum Failure {
    IllegalState,
    Exception,
    Tx(#[allow(dead_code)] String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Failure {}
impl From<TransactionError> for Failure {
    fn from(e: TransactionError) -> Self {
        Failure::Tx(e.to_string())
    }
}

fn assert_tx() {
    assert!(sync::is_actual_transaction_active());
    assert!(!sync::is_current_transaction_read_only());
}

fn ptm() -> (
    Arc<CallCountingTransactionManager>,
    SharedTransactionManager,
) {
    let tm = Arc::new(CallCountingTransactionManager::default());
    let shared: SharedTransactionManager = tm.clone();
    (tm, shared)
}

/// Spring: `TestWithVavrTry` (class-level `@Transactional`).
struct TestWithVavrTry;
#[transactional]
impl TestWithVavrTry {
    pub async fn do_something(&self) -> Result<String, Failure> {
        assert_tx();
        Ok("ok".into())
    }
    pub async fn do_something_erroneous(&self) -> Result<String, Failure> {
        assert_tx();
        Err(Failure::IllegalState)
    }
    #[transactional(rollback_for(Failure))]
    pub async fn do_something_erroneous_with_checked_exception_and_rollback_rule(
        &self,
    ) -> Result<String, Failure> {
        assert_tx();
        Err(Failure::Exception)
    }
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_vavr_try_success() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        assert_eq!(TestWithVavrTry.do_something().await.unwrap(), "ok");
    })
    .await;
    let (begun, commits, rollbacks, _) = tm.counts();
    assert_eq!((begun, commits, rollbacks), (1, 1, 0));
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_vavr_try_runtime_exception() {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let e = TestWithVavrTry.do_something_erroneous().await.unwrap_err();
        assert!(matches!(e, Failure::IllegalState), "{e}");
    })
    .await;
    let (begun, commits, rollbacks, _) = tm.counts();
    assert_eq!((begun, commits, rollbacks), (1, 0, 1));
}

#[tokio::test]
async fn annotation_transaction_interceptor_tests__with_vavr_try_checked_exception_and_rollback_rule()
 {
    let (tm, shared) = ptm();
    with_transaction_manager(shared, async {
        let e = TestWithVavrTry
            .do_something_erroneous_with_checked_exception_and_rollback_rule()
            .await
            .unwrap_err();
        assert!(matches!(e, Failure::Exception), "{e}");
    })
    .await;
    let (begun, commits, rollbacks, _) = tm.counts();
    assert_eq!((begun, commits, rollbacks), (1, 0, 1));
}
