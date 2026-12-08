#![allow(non_snake_case)]
//! Ports of `EnableTransactionManagementTests` (spring-tx) that resolve the transaction
//! manager when a `#[transactional]` method is invoked. Spring registers the managers as
//! beans of an `AnnotationConfigApplicationContext`; here they are registered under their
//! bean names with `register_transaction_manager` (what `TransactionManagerPostProcessor`
//! does for `dyn PlatformTransactionManager` beans). The registry is process-global, so the
//! tests of this binary run one at a time.

mod common;

use std::sync::Arc;

use common::CallCountingTransactionManager;
use ultrafast_tx::{
    SharedTransactionManager, TransactionError, register_transaction_manager, transactional,
};

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn bean(
    name: &str,
) -> (
    Arc<CallCountingTransactionManager>,
    SharedTransactionManager,
) {
    let tm = Arc::new(CallCountingTransactionManager::default());
    let shared: SharedTransactionManager = tm.clone();
    register_transaction_manager(name, &shared);
    (tm, shared)
}

fn counts(tm: &CallCountingTransactionManager) -> (usize, usize, usize) {
    let (b, c, r, _) = tm.counts();
    (b, c, r)
}

#[derive(Debug)]
struct Failure(String);
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Failure {}
impl From<TransactionError> for Failure {
    fn from(e: TransactionError) -> Self {
        Failure(e.to_string())
    }
}

/// Spring: `TransactionalTestBean`.
struct TransactionalTestBean;
impl TransactionalTestBean {
    #[transactional(read_only, timeout = 5, label = "LABEL")]
    async fn find_all_foos(&self) -> Result<(), Failure> {
        Ok(())
    }
    #[transactional("qualifiedTransactionManager")]
    async fn save_qualified_foo(&self) -> Result<(), Failure> {
        Ok(())
    }
    #[transactional(transaction_manager = "qualifiedTransactionManager")]
    async fn save_qualified_foo_with_attribute_alias(&self) -> Result<(), Failure> {
        Ok(())
    }
}

#[tokio::test]
async fn enable_transaction_management_tests__tx_manager_is_resolved_on_invocation_of_transactional_method()
 {
    let _g = SERIAL.lock().await;
    let (tx_manager, _keep) = bean("txManager");
    // Invoke a transactional method, causing the manager to be resolved.
    TransactionalTestBean.find_all_foos().await.unwrap();
    assert_eq!(counts(&tx_manager), (1, 1, 0));
    let last = tx_manager.last_definition.lock().unwrap().clone().unwrap();
    assert!(last.read_only);
    assert_eq!(last.timeout, 5);
}

#[tokio::test]
async fn enable_transaction_management_tests__tx_manager_is_resolved_correctly_when_multiple_managers_are_present()
 {
    let _g = SERIAL.lock().await;
    // Spring: the second manager is @Primary. ultrafast's rule for several candidates is the
    // single one named `transactionManager`; anything else is ambiguous.
    let (other, _k1) = bean("txManager");
    let (primary, _k2) = bean("transactionManager");
    TransactionalTestBean.find_all_foos().await.unwrap();
    assert_eq!(counts(&other), (0, 0, 0));
    assert_eq!(counts(&primary), (1, 1, 0));
}

#[tokio::test]
async fn enable_transaction_management_tests__transaction_manager_as_manual_singleton() {
    let _g = SERIAL.lock().await;
    let (tx_manager, _k1) = bean("qualifiedTransactionManager");
    let (_other, _k2) = bean("otherTransactionManager");
    let b = TransactionalTestBean;
    b.save_qualified_foo().await.unwrap();
    assert_eq!(counts(&tx_manager), (1, 1, 0));
    b.save_qualified_foo_with_attribute_alias().await.unwrap();
    assert_eq!(counts(&tx_manager), (2, 2, 0));
    // Unqualified with two managers and none named `transactionManager`: ambiguous.
    let e = b.find_all_foos().await.unwrap_err();
    assert!(e.0.contains("NoUniqueBeanDefinitionException"), "{e}");
    assert_eq!(counts(&tx_manager), (2, 2, 0));
}
