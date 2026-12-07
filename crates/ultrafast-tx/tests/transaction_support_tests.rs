#![allow(non_snake_case)]
//! Port of Spring's `TransactionSupportTests` (spring-tx,
//! `org.springframework.transaction.support`).

mod common;

use std::sync::Arc;

use common::{TestListener, TestTransactionManager};
use ultrafast_tx::{
    Isolation, PlatformTransactionManager, Propagation, SynchronizationMode, TransactionDefinition,
    TransactionError, TransactionTemplate, TxError, scoped, sync,
};

fn def(p: Propagation) -> TransactionDefinition {
    TransactionDefinition::new(p)
}

fn post_conditions() {
    assert!(sync::get_resource_map().is_empty());
    assert!(!sync::is_synchronization_active());
}

#[tokio::test]
async fn transaction_support_tests__no_existing_transaction() {
    scoped(async {
        let tm = TestTransactionManager::new(false, true);
        let s1 = tm
            .get_transaction(Some(&def(Propagation::Supports)))
            .await
            .unwrap();
        assert!(!s1.has_transaction(), "Must not have transaction");
        let s2 = tm
            .get_transaction(Some(&def(Propagation::Required)))
            .await
            .unwrap();
        assert!(s2.has_transaction(), "Must have transaction");
        assert!(s2.is_new_transaction(), "Must be new transaction");
        let e = tm
            .get_transaction(Some(&def(Propagation::Mandatory)))
            .await
            .unwrap_err();
        assert!(matches!(e, TransactionError::IllegalTransactionState(_)));
        post_conditions();
    })
    .await;
}

#[tokio::test]
async fn transaction_support_tests__existing_transaction() {
    scoped(async {
        let tm = TestTransactionManager::new(true, true);
        for p in [
            Propagation::Supports,
            Propagation::Required,
            Propagation::Mandatory,
        ] {
            let s = tm.get_transaction(Some(&def(p))).await.unwrap();
            assert!(s.transaction().is_some(), "Must have transaction");
            assert!(!s.is_new_transaction(), "Must not be new transaction");
        }
        post_conditions();
    })
    .await;
}

async fn run_case(existing: bool, action: &str) -> ((bool, bool, bool, bool), [bool; 6]) {
    scoped(async {
        let tm = TestTransactionManager::new(existing, true);
        let tl = Arc::new(TestListener::default());
        tm.settings_ref().add_listener(tl.clone());
        let status = tm.get_transaction(None).await.unwrap();
        match action {
            "commit" => tm.commit(&status).await.unwrap(),
            "rollback" => tm.rollback(&status).await.unwrap(),
            "rollbackOnly" => {
                status.set_rollback_only();
                tm.commit(&status).await.unwrap()
            }
            _ => unreachable!(),
        }
        post_conditions();
        (tm.flags(), tl.get())
    })
    .await
}

trait SettingsRef {
    fn settings_ref(&self) -> &ultrafast_tx::ManagerSettings;
}
impl<T: ultrafast_tx::TransactionManagerSpi> SettingsRef for T {
    fn settings_ref(&self) -> &ultrafast_tx::ManagerSettings {
        self.settings()
    }
}

#[tokio::test]
async fn transaction_support_tests__commit_without_existing_transaction() {
    let (f, l) = run_case(false, "commit").await;
    assert_eq!(f, (true, true, false, false));
    assert_eq!(l, [true, true, true, true, false, false]);
}

#[tokio::test]
async fn transaction_support_tests__rollback_without_existing_transaction() {
    let (f, l) = run_case(false, "rollback").await;
    assert_eq!(f, (true, false, true, false));
    assert_eq!(l, [true, true, false, false, true, true]);
}

#[tokio::test]
async fn transaction_support_tests__rollback_only_without_existing_transaction() {
    let (f, l) = run_case(false, "rollbackOnly").await;
    assert_eq!(f, (true, false, true, false));
    assert_eq!(l, [true, true, false, false, true, true]);
}

#[tokio::test]
async fn transaction_support_tests__commit_with_existing_transaction() {
    let (f, l) = run_case(true, "commit").await;
    assert_eq!(f, (false, false, false, false));
    assert_eq!(l, [false; 6]);
}

#[tokio::test]
async fn transaction_support_tests__rollback_with_existing_transaction() {
    let (f, l) = run_case(true, "rollback").await;
    assert_eq!(f, (false, false, false, true));
    assert_eq!(l, [false; 6]);
}

#[tokio::test]
async fn transaction_support_tests__rollback_only_with_existing_transaction() {
    let (f, l) = run_case(true, "rollbackOnly").await;
    assert_eq!(f, (false, false, false, true));
    assert_eq!(l, [false; 6]);
}

#[tokio::test]
async fn transaction_support_tests__transaction_template() {
    let tm = Arc::new(TestTransactionManager::new(false, true));
    let template = TransactionTemplate::new(tm.clone());
    template
        .execute_without_result(|_s| async {})
        .await
        .unwrap();
    assert_eq!(tm.flags(), (true, true, false, false));
    sync::scoped(async { post_conditions() }).await;
}

#[tokio::test]
async fn transaction_support_tests__transaction_template_with_exception() {
    let tm = Arc::new(TestTransactionManager::new(false, true));
    let template = TransactionTemplate::new(tm.clone());
    let r: Result<(), TxError<&str>> = template
        .execute(|_s| async { Err("Some application exception") })
        .await;
    assert!(matches!(
        r,
        Err(TxError::Application("Some application exception"))
    ));
    assert_eq!(tm.flags(), (true, false, true, false));
}

#[tokio::test]
async fn transaction_support_tests__transaction_template_with_rollback_exception() {
    let tex = TransactionError::system_msg("system exception");
    let mut m = TestTransactionManager::new(false, true);
    m.fail_rollback = Some(tex);
    let tm = Arc::new(m);
    let template = TransactionTemplate::new(tm.clone());
    let r: Result<(), TxError<&str>> = template
        .execute(|_s| async { Err("Some application exception") })
        .await;
    // The rollback failure replaces the application exception (Spring: isSameAs(tex)).
    match r {
        Err(TxError::Transaction(TransactionError::TransactionSystem { message, .. })) => {
            assert_eq!(message, "system exception")
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(tm.flags(), (true, false, true, false));
}

#[tokio::test]
async fn transaction_support_tests__transaction_template_with_error() {
    let tm = Arc::new(TestTransactionManager::new(false, true));
    let template = TransactionTemplate::new(tm.clone());
    let t2 = template.clone();
    // Spring: an Error (here: a panic) rolls back and propagates.
    let joined = tokio::spawn(async move {
        t2.execute_without_result(|_s| async { panic!("Some application error") })
            .await
    })
    .await;
    assert!(joined.unwrap_err().is_panic());
    assert_eq!(tm.flags(), (true, false, true, false));
}

#[test]
fn transaction_support_tests__transaction_template_equality() {
    let tm1: Arc<TestTransactionManager> = Arc::new(TestTransactionManager::new(false, true));
    let tm2: Arc<TestTransactionManager> = Arc::new(TestTransactionManager::new(false, true));
    let t1 = TransactionTemplate::new(tm1);
    let t2 = TransactionTemplate::new(tm2.clone());
    let t3 = TransactionTemplate::new(tm2);
    assert_ne!(t2, t1);
    assert_ne!(t3, t1);
    assert_eq!(t3, t2);
}

// ----------------------------------------- AbstractPlatformTransactionManagerConfigurationTests

#[test]
fn transaction_support_tests__abstract_platform_transaction_manager_configuration_tests__set_transaction_synchronization_name_to_unsupported_values()
 {
    let tm = TestTransactionManager::new(false, true);
    for v in ["", "   ", "bogus"] {
        assert!(matches!(
            tm.settings_ref().set_transaction_synchronization_name(v),
            Err(TransactionError::IllegalArgument(_))
        ));
    }
}

#[test]
fn transaction_support_tests__abstract_platform_transaction_manager_configuration_tests__set_transaction_synchronization_name_to_all_supported_values()
 {
    let tm = TestTransactionManager::new(false, true);
    let mut unique = std::collections::HashSet::new();
    for (name, code, _) in SynchronizationMode::CONSTANTS {
        tm.settings_ref()
            .set_transaction_synchronization_name(name)
            .unwrap();
        let got = tm.settings_ref().flags().synchronization.code();
        assert_eq!(got, code);
        unique.insert(got);
    }
    assert_eq!(unique.len(), 3);
}

#[test]
fn transaction_support_tests__abstract_platform_transaction_manager_configuration_tests__set_transaction_synchronization()
 {
    let tm = TestTransactionManager::new(false, true);
    tm.settings_ref()
        .update(|f| f.synchronization = SynchronizationMode::OnActualTransaction);
    assert_eq!(
        tm.settings_ref().flags().synchronization,
        SynchronizationMode::OnActualTransaction
    );
}

// ------------------------------------------------------- TransactionTemplateConfigurationTests

fn template() -> TransactionTemplate {
    TransactionTemplate::new(Arc::new(TestTransactionManager::new(false, true)))
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_transaction_manager() {
    let tm: Arc<TestTransactionManager> = Arc::new(TestTransactionManager::new(false, true));
    let shared: ultrafast_tx::SharedTransactionManager = tm.clone();
    let t = TransactionTemplate::new(shared.clone());
    assert!(std::ptr::addr_eq(
        Arc::as_ptr(t.transaction_manager()),
        Arc::as_ptr(&shared)
    ));
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_propagation_behavior_name_to_unsupported_values()
 {
    let mut t = template();
    for v in ["", "   ", "bogus", "ISOLATION_SERIALIZABLE"] {
        assert!(
            t.definition.set_propagation_behavior_name(v).is_err(),
            "{v}"
        );
    }
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_propagation_behavior_name_to_all_supported_values()
 {
    let mut t = template();
    let mut unique = std::collections::HashSet::new();
    for p in Propagation::ALL {
        t.definition
            .set_propagation_behavior_name(p.constant_name())
            .unwrap();
        assert_eq!(t.definition.propagation.code(), p.code());
        unique.insert(t.definition.propagation.code());
    }
    assert_eq!(unique.len(), 7);
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_propagation_behavior() {
    let mut t = template();
    assert!(t.definition.set_propagation_behavior(999).is_err());
    // ISOLATION_SERIALIZABLE = 8 is not a propagation constant.
    assert!(t.definition.set_propagation_behavior(8).is_err());
    t.definition
        .set_propagation_behavior(Propagation::Mandatory.code())
        .unwrap();
    assert_eq!(t.definition.propagation, Propagation::Mandatory);
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_isolation_level_name_to_unsupported_values()
 {
    let mut t = template();
    for v in ["", "   ", "bogus", "PROPAGATION_MANDATORY"] {
        assert!(t.definition.set_isolation_level_name(v).is_err(), "{v}");
    }
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_isolation_level_name_to_all_supported_values()
 {
    let mut t = template();
    let mut unique = std::collections::HashSet::new();
    for i in Isolation::ALL {
        t.definition
            .set_isolation_level_name(i.constant_name())
            .unwrap();
        assert_eq!(t.definition.isolation.code(), i.code());
        unique.insert(t.definition.isolation.code());
    }
    assert_eq!(unique.len(), 5);
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__set_isolation_level() {
    let mut t = template();
    assert!(t.definition.set_isolation_level(999).is_err());
    t.definition
        .set_isolation_level(Isolation::RepeatableRead.code())
        .unwrap();
    assert_eq!(t.definition.isolation, Isolation::RepeatableRead);
}

#[test]
fn transaction_support_tests__transaction_template_configuration_tests__get_definition_description()
{
    let mut t = template();
    assert_eq!(
        t.definition.to_string(),
        "PROPAGATION_REQUIRED,ISOLATION_DEFAULT"
    );
    t.definition.propagation = Propagation::Mandatory;
    t.definition.isolation = Isolation::RepeatableRead;
    t.definition.read_only = true;
    t.definition.timeout = 42;
    assert_eq!(
        t.definition.to_string(),
        "PROPAGATION_MANDATORY,ISOLATION_REPEATABLE_READ,timeout_42,readOnly"
    );
}
