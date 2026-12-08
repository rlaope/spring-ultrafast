#![allow(non_snake_case)]
//! Ports of Spring's `TransactionInterceptorTests` `determineTransactionManager*` methods
//! (spring-tx). Spring's interceptor-held manager is `with_transaction_manager`; the bean
//! factory lookup is the registry filled by `register_transaction_manager` (what the
//! `TransactionManagerPostProcessor` does for `dyn PlatformTransactionManager` beans).
//! The registry is process-global, so the tests of this binary run one at a time.

mod common;

use std::sync::Arc;

use common::CallCountingTransactionManager;
use ultrafast_tx::{
    SharedTransactionManager, TransactionError, determine_transaction_manager,
    register_transaction_manager, with_transaction_manager,
};

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.blocking_lock()
}

async fn serial_async() -> tokio::sync::MutexGuard<'static, ()> {
    SERIAL.lock().await
}

fn tm() -> SharedTransactionManager {
    Arc::new(CallCountingTransactionManager::default())
}

/// Spring: `associateTransactionManager(beanFactory, name)`.
fn associate(name: &str) -> SharedTransactionManager {
    let t = tm();
    register_transaction_manager(name, &t);
    t
}

#[tokio::test]
async fn transaction_interceptor_tests__determine_transaction_manager_with_no_bean_factory() {
    let _g = serial_async().await;
    let transaction_manager = tm();
    let found = with_transaction_manager(transaction_manager.clone(), async {
        determine_transaction_manager(None)
    })
    .await
    .unwrap();
    assert!(Arc::ptr_eq(&found, &transaction_manager));
}

#[tokio::test]
async fn transaction_interceptor_tests__determine_transaction_manager_with_no_bean_factory_and_no_transaction_attribute()
 {
    let _g = serial_async().await;
    let transaction_manager = tm();
    // Even with other managers known to the lookup, the interceptor's own manager wins.
    let _other = associate("otherTransactionManager");
    let found = with_transaction_manager(transaction_manager.clone(), async {
        determine_transaction_manager(None)
    })
    .await
    .unwrap();
    assert!(Arc::ptr_eq(&found, &transaction_manager));
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_with_no_transaction_attribute() {
    let _g = serial();
    // Spring returns null (no manager anywhere); ultrafast reports the missing manager.
    let e = determine_transaction_manager(None)
        .err()
        .expect("no manager");
    assert!(
        matches!(e, TransactionError::NoTransactionManager(_)),
        "{e}"
    );
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_with_qualifier_unknown() {
    let _g = serial();
    let e = determine_transaction_manager(Some("fooTransactionManager"))
        .err()
        .expect("unknown qualifier");
    assert!(matches!(e, TransactionError::NoTransactionManager(_)));
    let msg = e.to_string();
    assert!(msg.contains("NoSuchBeanDefinitionException"), "{msg}");
    assert!(msg.contains("'fooTransactionManager'"), "{msg}");
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_with_qualifier_and_default_name() {
    let _g = serial();
    let _default = associate("defaultTransactionManager");
    let foo = associate("fooTransactionManager");
    let found = determine_transaction_manager(Some("fooTransactionManager")).unwrap();
    assert!(Arc::ptr_eq(&found, &foo));
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_with_qualifier_several_times() {
    let _g = serial();
    let tx_manager = associate("fooTransactionManager");
    let actual = determine_transaction_manager(Some("fooTransactionManager")).unwrap();
    assert!(Arc::ptr_eq(&actual, &tx_manager));
    let actual2 = determine_transaction_manager(Some("fooTransactionManager")).unwrap();
    assert!(Arc::ptr_eq(&actual2, &tx_manager));
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_with_bean_name_several_times() {
    let _g = serial();
    let tx_manager = associate("fooTransactionManager");
    let actual = determine_transaction_manager(None).unwrap();
    assert!(Arc::ptr_eq(&actual, &tx_manager));
    let actual2 = determine_transaction_manager(None).unwrap();
    assert!(Arc::ptr_eq(&actual2, &tx_manager));
}

#[test]
fn transaction_interceptor_tests__determine_transaction_manager_default_several_times() {
    let _g = serial();
    let tx_manager = associate("transactionManager");
    let _other = associate("otherTransactionManager");
    // Several managers: the one under the default bean name wins, every time.
    let actual = determine_transaction_manager(None).unwrap();
    assert!(Arc::ptr_eq(&actual, &tx_manager));
    let actual2 = determine_transaction_manager(None).unwrap();
    assert!(Arc::ptr_eq(&actual2, &tx_manager));
}
