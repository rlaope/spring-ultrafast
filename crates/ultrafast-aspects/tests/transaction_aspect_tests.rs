#![allow(non_snake_case)]
//! Port of Spring's `TransactionAspectTests` (spring-aspects,
//! `org.springframework.transaction.aspectj`): `AnnotationTransactionAspect` weaving
//! `@Transactional` into annotated classes and methods, including non-public ones.
//!
//! Rust has no class inheritance; a "subclass" is a type that delegates to the annotated
//! type (the inherited method is the annotated one), and an "annotated interface" is a
//! trait whose declaration carries the attribute, which, like in AspectJ mode, does not
//! make implementations transactional.

mod common;

use std::sync::Arc;

use common::CallCountingTransactionManager;
use ultrafast_aspects::{AnnotationTransactionAspect, transactional};
use ultrafast_tx::{SharedTransactionManager, TransactionError};

#[derive(Debug, PartialEq)]
pub enum Ex {
    /// Java checked `Exception`: commit by default (`no_rollback_for(CheckedException)`).
    Checked,
    /// Java `RuntimeException`: roll back.
    Runtime,
    Tx(String),
}

/// The "class" of a checked failure: `Ex::Checked` reports it as its `source()`, so the
/// rollback rule `no_rollback_for(CheckedException)` matches one level down.
#[derive(Debug)]
pub struct CheckedException;
impl std::fmt::Display for CheckedException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("checked")
    }
}
impl std::error::Error for CheckedException {}

impl std::fmt::Display for Ex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Ex {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Ex::Checked => Some(&CheckedException),
            _ => None,
        }
    }
}
impl From<TransactionError> for Ex {
    fn from(e: TransactionError) -> Self {
        Ex::Tx(e.to_string())
    }
}

/// Java's default rule: roll back on unchecked only. Rust errors all roll back by default,
/// so the checked case is spelled out with `no_rollback_for(CheckedException)`.
#[derive(Default)]
pub struct TransactionalAnnotationOnlyOnClassWithNoInterface;

#[transactional(no_rollback_for(CheckedException))]
impl TransactionalAnnotationOnlyOnClassWithNoInterface {
    pub async fn echo(&self, t: Option<Ex>) -> Result<(), Ex> {
        match t {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Non-public, not individually annotated: not transactional.
    #[allow(dead_code)]
    async fn non_transactional_method(&self) {}
}

#[derive(Default)]
pub struct MethodAnnotationOnClassWithNoInterface;

impl MethodAnnotationOnClassWithNoInterface {
    #[transactional(no_rollback_for(CheckedException))]
    pub async fn echo(&self, t: Option<Ex>) -> Result<(), Ex> {
        match t {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

pub struct ClassWithProtectedAnnotatedMember;
impl ClassWithProtectedAnnotatedMember {
    pub async fn do_something(&self) {
        self.do_in_transaction().await
    }
    #[transactional]
    pub(crate) async fn do_in_transaction(&self) {}
}

pub struct ClassWithPrivateAnnotatedMember;
impl ClassWithPrivateAnnotatedMember {
    pub async fn do_something(&self) {
        self.do_in_transaction().await
    }
    #[transactional]
    async fn do_in_transaction(&self) {}
}

/// "Subclass" that inherits the annotated `echo`.
#[derive(Default)]
pub struct SubclassOfClassWithTransactionalAnnotation(
    TransactionalAnnotationOnlyOnClassWithNoInterface,
);
impl SubclassOfClassWithTransactionalAnnotation {
    pub async fn echo(&self, t: Option<Ex>) -> Result<(), Ex> {
        self.0.echo(t).await
    }
}

#[derive(Default)]
pub struct SubclassOfClassWithTransactionalMethodAnnotation(MethodAnnotationOnClassWithNoInterface);
impl SubclassOfClassWithTransactionalMethodAnnotation {
    pub async fn echo(&self, t: Option<Ex>) -> Result<(), Ex> {
        self.0.echo(t).await
    }
}

/// Spring: `@Transactional interface ITransactional`. An attribute on a trait declaration
/// does not reach implementations (same as AspectJ mode).
pub trait ITransactional {
    fn echo(&self, t: Option<Ex>) -> impl std::future::Future<Output = Result<(), Ex>>;
}

pub struct ImplementsAnnotatedInterface;
impl ITransactional for ImplementsAnnotatedInterface {
    async fn echo(&self, t: Option<Ex>) -> Result<(), Ex> {
        match t {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

pub struct NotTransactional;
impl NotTransactional {
    pub async fn noop(&self) {}
}

async fn run<F: std::future::Future>(f: F) -> (F::Output, (usize, usize, usize, usize)) {
    let tm = Arc::new(CallCountingTransactionManager::default());
    let shared: SharedTransactionManager = tm.clone();
    let r = AnnotationTransactionAspect::with_transaction_manager(shared, f).await;
    (r, tm.counts())
}

/// Spring: `testRollback(toc, rollback)`: one transaction begun, then commit or rollback.
async fn test_rollback<F: std::future::Future<Output = Result<(), Ex>>>(
    f: F,
    rollback: bool,
    expected: Ex,
) {
    let (r, (begun, commits, rollbacks, _)) = run(f).await;
    assert_eq!(r.unwrap_err(), expected);
    assert_eq!(begun, 1);
    assert_eq!(commits, usize::from(!rollback));
    assert_eq!(rollbacks, usize::from(rollback));
}

/// Spring: `testNotTransactional(toc, expected)`.
async fn test_not_transactional<F: std::future::Future<Output = Result<(), Ex>>>(
    f: F,
    expected: Ex,
) {
    let (r, (begun, ..)) = run(f).await;
    assert_eq!(r.unwrap_err(), expected);
    assert_eq!(begun, 0);
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_class() {
    let (r, c) = run(TransactionalAnnotationOnlyOnClassWithNoInterface.echo(None)).await;
    r.unwrap();
    assert_eq!((c.0, c.1), (1, 1));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_protected_method() {
    let (_, c) = run(ClassWithProtectedAnnotatedMember.do_something()).await;
    assert_eq!((c.0, c.1), (1, 1));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_private_method() {
    let (_, c) = run(ClassWithPrivateAnnotatedMember.do_something()).await;
    assert_eq!((c.0, c.1), (1, 1));
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_non_annotated_non_public_method_in_transactional_type()
{
    let (_, c) =
        run(TransactionalAnnotationOnlyOnClassWithNoInterface.non_transactional_method()).await;
    assert_eq!(c.0, 0);
}

#[tokio::test]
async fn transaction_aspect_tests__commit_on_annotated_method() {
    let (r, c) = run(MethodAnnotationOnClassWithNoInterface.echo(None)).await;
    r.unwrap();
    assert_eq!((c.0, c.1), (1, 1));
}

#[tokio::test]
async fn transaction_aspect_tests__not_transactional() {
    let (_, c) = run(NotTransactional.noop()).await;
    assert_eq!(c.0, 0);
}

#[tokio::test]
async fn transaction_aspect_tests__default_commit_on_annotated_class() {
    test_rollback(
        TransactionalAnnotationOnlyOnClassWithNoInterface.echo(Some(Ex::Checked)),
        false,
        Ex::Checked,
    )
    .await;
}

#[tokio::test]
async fn transaction_aspect_tests__default_rollback_on_annotated_class() {
    test_rollback(
        TransactionalAnnotationOnlyOnClassWithNoInterface.echo(Some(Ex::Runtime)),
        true,
        Ex::Runtime,
    )
    .await;
}

#[tokio::test]
async fn transaction_aspect_tests__default_commit_on_subclass_of_annotated_class() {
    test_rollback(
        SubclassOfClassWithTransactionalAnnotation::default().echo(Some(Ex::Checked)),
        false,
        Ex::Checked,
    )
    .await;
}

#[tokio::test]
async fn transaction_aspect_tests__default_commit_on_subclass_of_class_with_transactional_method_annotated()
 {
    test_rollback(
        SubclassOfClassWithTransactionalMethodAnnotation::default().echo(Some(Ex::Checked)),
        false,
        Ex::Checked,
    )
    .await;
}

#[tokio::test]
async fn transaction_aspect_tests__no_commit_on_implementation_of_annotated_interface() {
    test_not_transactional(
        ImplementsAnnotatedInterface.echo(Some(Ex::Checked)),
        Ex::Checked,
    )
    .await;
}

#[tokio::test]
async fn transaction_aspect_tests__no_rollback_on_implementation_of_annotated_interface() {
    test_not_transactional(
        ImplementsAnnotatedInterface.echo(Some(Ex::Runtime)),
        Ex::Runtime,
    )
    .await;
}
