#![allow(non_snake_case)]
//! Ports of Spring's `AbstractTransactionAspectTests` (run through `#[transactional]`, the
//! Rust equivalent of the `TransactionInterceptor` proxy) and `TransactionAspectTests`
//! (spring-aspects, `AnnotationTransactionAspect`: annotation-driven weaving, which is what
//! the macro does at compile time).

mod common;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use common::CallCountingTransactionManager;
use ultrafast_tx::{
    Propagation, SharedTransactionManager, TransactionError, current_transaction_attribute,
    current_transaction_status, transactional, with_transaction_manager,
};

#[derive(Debug, PartialEq)]
enum AppError {
    Checked(&'static str),
    Unchecked(&'static str),
    Tx(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AppError {}

impl From<TransactionError> for AppError {
    fn from(e: TransactionError) -> Self {
        AppError::Tx(e.to_string())
    }
}

#[derive(Debug, PartialEq)]
struct Warning;
impl std::fmt::Display for Warning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("warning")
    }
}
impl std::error::Error for Warning {}
impl From<TransactionError> for Warning {
    fn from(_: TransactionError) -> Self {
        Warning
    }
}

#[derive(Default)]
struct TestBean {
    name: std::sync::Mutex<String>,
}

impl TestBean {
    fn get_name_plain(&self) -> String {
        self.name.lock().unwrap().clone()
    }

    #[transactional]
    async fn get_name(&self) -> String {
        self.name.lock().unwrap().clone()
    }

    #[transactional]
    async fn set_name(&self, n: &str) {
        *self.name.lock().unwrap() = n.to_string();
    }

    #[transactional]
    async fn exceptional(&self, e: Option<AppError>) -> Result<(), AppError> {
        match e {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    #[transactional(no_rollback_for(AppError))]
    async fn exceptional_no_rollback(&self, e: AppError) -> Result<(), AppError> {
        Err(e)
    }

    #[transactional]
    async fn outer_calls_plain(&self) -> String {
        assert!(current_transaction_status().unwrap().has_transaction());
        self.get_name_plain()
    }

    #[transactional]
    async fn outer_calls_nested(&self) -> Result<String, AppError> {
        let attr = current_transaction_attribute().unwrap();
        assert_eq!(attr.definition.propagation, Propagation::Required);
        Ok(self.inner_nested().await)
    }

    #[transactional(propagation = "NESTED")]
    async fn inner_nested(&self) -> String {
        let s = current_transaction_status().unwrap();
        assert!(s.has_transaction());
        assert_eq!(
            current_transaction_attribute()
                .unwrap()
                .definition
                .propagation,
            Propagation::Nested
        );
        "innerName".into()
    }

    #[transactional]
    async fn programmatic_rollback(&self) -> String {
        current_transaction_status().unwrap().set_rollback_only();
        "jenny".into()
    }
}

fn manager() -> (
    Arc<CallCountingTransactionManager>,
    SharedTransactionManager,
) {
    let tm = Arc::new(CallCountingTransactionManager::default());
    let shared: SharedTransactionManager = tm.clone();
    (tm, shared)
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__no_transaction() {
    let (tm, shared) = manager();
    with_transaction_manager(shared, async {
        let tb = TestBean::default();
        assert!(current_transaction_status().is_err());
        tb.get_name_plain();
        assert!(current_transaction_status().is_err());
    })
    .await;
    assert_eq!(tm.counts(), (0, 0, 0, 0));
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__transaction_should_succeed() {
    let (tm, shared) = manager();
    with_transaction_manager(shared, async {
        let tb = TestBean::default();
        tb.get_name().await;
        assert!(current_transaction_status().is_err());
    })
    .await;
    assert_eq!(tm.counts(), (1, 1, 0, 0));
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__two_transactions_should_succeed() {
    let (tm, shared) = manager();
    with_transaction_manager(shared, async {
        let tb = TestBean::default();
        tb.get_name().await;
        tb.set_name("myName").await;
        assert_eq!(tb.get_name_plain(), "myName");
    })
    .await;
    assert_eq!(tm.counts(), (2, 2, 0, 0));
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__enclosing_transaction_with_non_transaction_method_on_advised_inside()
 {
    let (tm, shared) = manager();
    with_transaction_manager(shared, async {
        let tb = TestBean::default();
        *tb.name.lock().unwrap() = "innerName".into();
        assert_eq!(tb.outer_calls_plain().await, "innerName");
    })
    .await;
    assert_eq!(tm.counts(), (1, 1, 0, 0));
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__enclosing_transaction_with_nested_transaction_on_advised_inside()
 {
    let (tm, shared) = manager();
    with_transaction_manager(shared, async {
        let tb = TestBean::default();
        assert_eq!(tb.outer_calls_nested().await.unwrap(), "innerName");
    })
    .await;
    // One physical transaction; the nested one is a savepoint released on commit.
    assert_eq!(tm.counts(), (1, 1, 0, 0));
}

async fn do_test_rollback_on_exception(err: AppError, should_rollback: bool) {
    let (tm, shared) = manager();
    let expected = format!("{err:?}");
    let r = with_transaction_manager(shared, async move {
        let tb = TestBean::default();
        if should_rollback {
            tb.exceptional(Some(err)).await
        } else {
            tb.exceptional_no_rollback(err).await
        }
    })
    .await;
    assert_eq!(
        format!("{:?}", r.unwrap_err()),
        expected,
        "Caught wrong exception"
    );
    if should_rollback {
        assert_eq!(tm.counts(), (1, 0, 1, 0));
    } else {
        assert_eq!(tm.counts(), (1, 1, 0, 0));
    }
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__rollback_on_checked_exception() {
    do_test_rollback_on_exception(AppError::Checked("x"), true).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__no_rollback_on_checked_exception() {
    do_test_rollback_on_exception(AppError::Checked("x"), false).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__rollback_on_unchecked_exception() {
    do_test_rollback_on_exception(AppError::Unchecked("x"), true).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__no_rollback_on_unchecked_exception() {
    do_test_rollback_on_exception(AppError::Unchecked("x"), false).await;
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__programmatic_rollback() {
    let (tm, shared) = manager();
    let name = with_transaction_manager(shared, async {
        TestBean::default().programmatic_rollback().await
    })
    .await;
    assert_eq!(name, "jenny");
    // Spring verifies commit(status) is called; the manager then rolls back because the
    // status is rollback-only.
    assert_eq!(tm.counts(), (1, 0, 1, 0));
}

struct FailingBegin;
impl ultrafast_tx::TransactionManagerSpi for FailingBegin {
    fn settings(&self) -> &ultrafast_tx::ManagerSettings {
        static S: std::sync::OnceLock<ultrafast_tx::ManagerSettings> = std::sync::OnceLock::new();
        S.get_or_init(Default::default)
    }
    fn do_get_transaction(&self) -> Result<ultrafast_tx::TxObject, TransactionError> {
        Ok(Arc::new(common::Plain))
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a ultrafast_tx::TxObject,
        _d: &'a ultrafast_tx::TransactionDefinition,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async {
            Err(TransactionError::CannotCreateTransaction {
                message: "foobar".into(),
                source: None,
            })
        })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a ultrafast_tx::TransactionStatus,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Err(TransactionError::UnexpectedRollback("foobar".into())) })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a ultrafast_tx::TransactionStatus,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
}

struct FailingCommit(CallCountingTransactionManager);
impl ultrafast_tx::TransactionManagerSpi for FailingCommit {
    fn settings(&self) -> &ultrafast_tx::ManagerSettings {
        self.0.settings_mut()
    }
    fn do_get_transaction(&self) -> Result<ultrafast_tx::TxObject, TransactionError> {
        Ok(Arc::new(common::Plain))
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a ultrafast_tx::TxObject,
        _d: &'a ultrafast_tx::TransactionDefinition,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a ultrafast_tx::TransactionStatus,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Err(TransactionError::UnexpectedRollback("foobar".into())) })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a ultrafast_tx::TransactionStatus,
    ) -> ultrafast_tx::BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Default)]
struct Target {
    calls: std::sync::atomic::AtomicUsize,
}
impl Target {
    #[transactional]
    async fn get_name(&self) -> Result<String, AppError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok("x".into())
    }
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__cannot_create_transaction() {
    let t = Target::default();
    let r = with_transaction_manager(Arc::new(FailingBegin), t.get_name()).await;
    match r {
        Err(AppError::Tx(m)) => assert!(m.starts_with("CannotCreateTransactionException")),
        other => panic!("unexpected {other:?}"),
    }
    // The target method is not invoked.
    assert_eq!(t.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn abstract_transaction_aspect_tests__cannot_commit_transaction() {
    let t = Target::default();
    let tm = Arc::new(FailingCommit(CallCountingTransactionManager::default()));
    let r = with_transaction_manager(tm, t.get_name()).await;
    match r {
        Err(AppError::Tx(m)) => assert!(m.starts_with("UnexpectedRollbackException")),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(t.calls.load(Ordering::SeqCst), 1);
}

// --------------------------------------------- spring-aspects TransactionAspectTests

/// `@Transactional` on the class (here: the impl block) covers its public methods.
#[derive(Default)]
struct TransactionalAnnotationOnlyOnClassWithNoInterface;

#[transactional]
impl TransactionalAnnotationOnlyOnClassWithNoInterface {
    pub async fn echo(&self, e: Option<AppError>) -> Result<(), AppError> {
        match e {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    #[allow(dead_code)]
    async fn non_transactional_method(&self) {}
}

struct MethodAnnotationOnClassWithNoInterface;
impl MethodAnnotationOnClassWithNoInterface {
    #[transactional(rollback_for(AppError), no_rollback_for(Warning))]
    async fn echo(&self, e: Option<AppError>) -> Result<(), AppError> {
        match e {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

struct ClassWithProtectedAnnotatedMember;
impl ClassWithProtectedAnnotatedMember {
    #[transactional]
    pub(crate) async fn do_in_transaction(&self) {}
}

struct ClassWithPrivateAnnotatedMember;
impl ClassWithPrivateAnnotatedMember {
    #[transactional]
    async fn do_something(&self) {}
}

struct NotTransactional;
impl NotTransactional {
    async fn noop(&self) {}
}

async fn aspect<F: std::future::Future>(f: F) -> (F::Output, (usize, usize, usize, usize)) {
    let (tm, shared) = manager();
    let r = with_transaction_manager(shared, f).await;
    (r, tm.counts())
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_class() {
    let (r, c) = aspect(TransactionalAnnotationOnlyOnClassWithNoInterface.echo(None)).await;
    r.unwrap();
    assert_eq!(c, (1, 1, 0, 0));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_protected_method() {
    let (_, c) = aspect(ClassWithProtectedAnnotatedMember.do_in_transaction()).await;
    assert_eq!(c, (1, 1, 0, 0));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_private_method() {
    let (_, c) = aspect(ClassWithPrivateAnnotatedMember.do_something()).await;
    assert_eq!(c, (1, 1, 0, 0));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_non_annotated_non_public_method_in_transactional_type()
{
    let (_, c) =
        aspect(TransactionalAnnotationOnlyOnClassWithNoInterface.non_transactional_method()).await;
    assert_eq!(c.0, 0);
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_method() {
    let (r, c) = aspect(MethodAnnotationOnClassWithNoInterface.echo(None)).await;
    r.unwrap();
    assert_eq!(c, (1, 1, 0, 0));
}

#[tokio::test]
async fn transaction_aspect_tests__not_transactional() {
    let (_, c) = aspect(NotTransactional.noop()).await;
    assert_eq!(c.0, 0);
}

#[tokio::test]
async fn transaction_aspect_tests__default_rollback_on_annotated_class() {
    let (r, c) = aspect(
        TransactionalAnnotationOnlyOnClassWithNoInterface.echo(Some(AppError::Unchecked("x"))),
    )
    .await;
    assert_eq!(r.unwrap_err(), AppError::Unchecked("x"));
    assert_eq!(c, (1, 0, 1, 0));
}

// ------------------------------------------------- panic rollback (spec T6, not Spring)

struct Panicker;
impl Panicker {
    #[transactional]
    async fn boom(&self) -> Result<(), AppError> {
        panic!("boom")
    }
}

#[tokio::test]
async fn panic_rolls_back_and_resumes_unwinding() {
    let (tm, shared) = manager();
    let joined = tokio::spawn(with_transaction_manager(shared, Panicker.boom())).await;
    assert!(joined.unwrap_err().is_panic());
    assert_eq!(tm.counts(), (1, 0, 1, 0));
}

#[tokio::test]
async fn requires_new_suspends_and_commits_independently() {
    struct S;
    impl S {
        #[transactional]
        async fn outer(&self) -> Result<(), AppError> {
            self.inner().await?;
            Err(AppError::Unchecked("outer fails"))
        }
        #[transactional(propagation = "REQUIRES_NEW")]
        async fn inner(&self) -> Result<(), AppError> {
            Ok(())
        }
    }
    let (tm, shared) = manager();
    let r = with_transaction_manager(shared, S.outer()).await;
    assert!(r.is_err());
    assert_eq!(tm.counts(), (2, 1, 1, 0));
}

#[tokio::test]
async fn participating_failure_marks_global_rollback_only() {
    struct S;
    impl S {
        #[transactional]
        async fn outer(&self) -> Result<(), AppError> {
            let _ = self.inner().await;
            Ok(())
        }
        #[transactional]
        async fn inner(&self) -> Result<(), AppError> {
            Err(AppError::Unchecked("inner"))
        }
    }
    let (tm, shared) = manager();
    let r = with_transaction_manager(shared, S.outer()).await;
    match r {
        Err(AppError::Tx(m)) => assert!(m.starts_with("UnexpectedRollbackException"), "{m}"),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(tm.counts(), (1, 0, 1, 0));
    let _ = tm.inflight.load(Ordering::SeqCst);
}
