#![allow(non_snake_case)]
//! Ports of Spring's `AnnotationTransactionAttributeSourceTests` (spring-tx). Spring asks the
//! attribute source for a method's `TransactionAttribute`; here every `#[transactional]`
//! method records its attribute, read back inside the call with
//! `current_transaction_attribute()`.

mod common;

use std::sync::Arc;

use common::CallCountingTransactionManager;
use ultrafast_tx::{
    Isolation, Propagation, RollbackRule, SharedTransactionManager, Thrown, TransactionAttribute,
    TransactionError, current_transaction_attribute, transactional, with_transaction_manager,
};

/// Spring: `java.lang.Exception`.
#[derive(Debug)]
struct Exception;
impl std::fmt::Display for Exception {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Exception")
    }
}
impl std::error::Error for Exception {}

/// Spring: `java.io.IOException`.
#[derive(Debug)]
struct IoException;
impl std::fmt::Display for IoException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IOException")
    }
}
impl std::error::Error for IoException {}

type Attr = Option<Arc<TransactionAttribute>>;

async fn run<F: std::future::Future>(f: F) -> F::Output {
    let tm: SharedTransactionManager = Arc::new(CallCountingTransactionManager::default());
    with_transaction_manager(tm, f).await
}

fn rules(attr: &TransactionAttribute) -> &[RollbackRule] {
    &attr.rollback_rules
}

/// Spring: `Empty` — no `@Transactional` anywhere.
struct Empty;
impl Empty {
    async fn get_age(&self) -> Attr {
        current_transaction_attribute()
    }
}

/// Spring: `TestBean1` — `@Transactional(rollbackFor = Exception.class)` on `getAge`.
struct TestBean1;
impl TestBean1 {
    #[transactional(rollback_for(Exception))]
    async fn get_age(&self) -> Attr {
        current_transaction_attribute()
    }
}

/// Spring: `TestBean3.getAge` — every attribute set on the method.
struct TestBean3;
impl TestBean3 {
    #[transactional(
        propagation = "REQUIRES_NEW",
        isolation = "REPEATABLE_READ",
        timeout = 5,
        read_only,
        rollback_for(Exception),
        no_rollback_for(IoException)
    )]
    async fn get_age(&self) -> Attr {
        current_transaction_attribute()
    }
}

/// Spring: `TestBean4` — class-level `@Transactional(rollbackFor = Exception.class,
/// noRollbackFor = IOException.class)`.
struct TestBean4;
#[transactional(rollback_for(Exception), no_rollback_for(IoException))]
impl TestBean4 {
    pub async fn get_age(&self) -> Attr {
        current_transaction_attribute()
    }
}

/// Spring: `TestBean11` — class-level labels, overridden on `setAge`.
struct TestBean11;
#[transactional(label = "retryable", label = "long-running")]
impl TestBean11 {
    pub async fn get_age(&self) -> Attr {
        current_transaction_attribute()
    }
    #[transactional(label = "short-running")]
    pub async fn set_age(&self, _age: i32) -> Attr {
        current_transaction_attribute()
    }
}

#[tokio::test]
async fn annotation_transaction_attribute_source_tests__null_or_empty() {
    run(async {
        assert!(Empty.get_age().await.is_none());
        // Try again in case of caching.
        assert!(Empty.get_age().await.is_none());
    })
    .await;
}

#[tokio::test]
async fn annotation_transaction_attribute_source_tests__transaction_attribute_declared_on_class_method()
 {
    let actual = run(TestBean1.get_age()).await.expect("attribute");
    assert_eq!(rules(&actual), [RollbackRule::of::<Exception>()]);
}

#[tokio::test]
async fn annotation_transaction_attribute_source_tests__rollback_rules_are_applied() {
    let actual = run(TestBean3.get_age()).await.expect("attribute");
    assert_eq!(
        rules(&actual),
        [
            RollbackRule::of::<Exception>(),
            RollbackRule::no_rollback_of::<IoException>()
        ]
    );
    assert!(actual.rollback_on(&Thrown::of_error(&Exception)));
    assert!(!actual.rollback_on(&Thrown::of_error(&IoException)));
    assert_eq!(actual.definition.propagation, Propagation::RequiresNew);
    assert_eq!(actual.definition.isolation, Isolation::RepeatableRead);
    assert_eq!(actual.definition.timeout, 5);
    assert!(actual.definition.read_only);
    // Asked again (Spring: via the declaring class), the same attribute.
    let actual2 = run(TestBean3.get_age()).await.expect("attribute");
    assert_eq!(*actual2, *actual);
}

#[tokio::test]
async fn annotation_transaction_attribute_source_tests__labels_are_applied() {
    let actual = run(TestBean11.get_age()).await.expect("attribute");
    let mut labels = actual.labels.clone();
    labels.sort();
    assert_eq!(labels, ["long-running", "retryable"]);
    let actual2 = run(TestBean11.set_age(1)).await.expect("attribute");
    assert_eq!(actual2.labels, ["short-running"]);
}

#[tokio::test]
async fn annotation_transaction_attribute_source_tests__defaults_to_class_transaction_attribute() {
    let actual = run(TestBean4.get_age()).await.expect("attribute");
    assert_eq!(
        rules(&actual),
        [
            RollbackRule::of::<Exception>(),
            RollbackRule::no_rollback_of::<IoException>()
        ]
    );
    let _: Option<TransactionError> = None;
}
