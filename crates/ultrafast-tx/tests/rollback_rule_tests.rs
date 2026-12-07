#![allow(non_snake_case)]
//! Ports of Spring's `RollbackRuleAttributeTests`, `RuleBasedTransactionAttributeTests` and
//! `TransactionAttributeEditorTests` (spring-tx, `org.springframework.transaction.interceptor`).
//!
//! Java exception classes are modelled with `ExceptionClass` (name + superclass chain), the
//! same information `RollbackRuleAttribute#getDepth` walks in Java.

use ultrafast_tx::{
    ExceptionClass, Isolation, Propagation, RollbackRule, TIMEOUT_DEFAULT, Thrown,
    TransactionAttribute, TransactionDefinition,
};

fn throwable() -> ExceptionClass {
    ExceptionClass::throwable()
}
fn exception() -> ExceptionClass {
    ExceptionClass::exception()
}
fn runtime() -> ExceptionClass {
    ExceptionClass::runtime_exception()
}
fn io_exception() -> ExceptionClass {
    exception().subclass("java.io.IOException")
}
fn remote_exception() -> ExceptionClass {
    io_exception().subclass("java.rmi.RemoteException")
}
/// Exception -> RuntimeException -> NestedRuntimeException -> MyRuntimeException
fn my_runtime() -> ExceptionClass {
    runtime()
        .subclass("org.springframework.core.NestedRuntimeException")
        .subclass("org.springframework.transaction.interceptor.MyRuntimeException")
}
fn fatal_bean_exception() -> ExceptionClass {
    runtime()
        .subclass("org.springframework.core.NestedRuntimeException")
        .subclass("org.springframework.beans.BeansException")
        .subclass("org.springframework.beans.FatalBeanException")
}
const RRAT: &str = "org.springframework.transaction.interceptor.RollbackRuleAttributeTests";
fn enclosing() -> ExceptionClass {
    runtime().subclass(format!("{RRAT}$EnclosingException"))
}
fn nested_in_enclosing() -> ExceptionClass {
    runtime().subclass(format!("{RRAT}$EnclosingException$NestedException"))
}
fn my_exception() -> ExceptionClass {
    runtime().subclass(format!("{RRAT}$MyException"))
}
fn my_exception2() -> ExceptionClass {
    runtime().subclass(format!("{RRAT}$MyException2"))
}

fn depth(rule: &RollbackRule, c: &ExceptionClass) -> i32 {
    rule.depth(&Thrown::of_class(c))
}

fn rollback_on(rta: &TransactionAttribute, c: &ExceptionClass) -> bool {
    rta.rollback_on(&Thrown::of_class(c))
}

// ------------------------------------------------------------- RollbackRuleAttributeTests

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__constructor_preconditions() {
    assert!(RollbackRule::pattern("").is_err());
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__not_found() {
    let rr = RollbackRule::pattern("java.io.IOException").unwrap();
    assert_eq!(depth(&rr, &my_runtime()), -1);
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__found_immediately_when_direct_match() {
    let rr = RollbackRule::pattern("java.lang.Exception").unwrap();
    assert_eq!(depth(&rr, &exception()), 0);
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__found_immediately_when_exception_thrown_is_nested_type_of_registered_exception()
 {
    let rr = RollbackRule::pattern(enclosing().name.to_string()).unwrap();
    assert_eq!(depth(&rr, &nested_in_enclosing()), 0);
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__found_immediately_when_name_of_exception_thrown_starts_with_name_of_registered_exception()
 {
    let rr = RollbackRule::pattern(my_exception().name.to_string()).unwrap();
    assert_eq!(depth(&rr, &my_exception2()), 0);
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__found_in_superclass_hierarchy() {
    let rr = RollbackRule::pattern("java.lang.Exception").unwrap();
    assert_eq!(depth(&rr, &my_runtime()), 3);
}

#[test]
fn rollback_rule_attribute_tests__exception_pattern_tests__always_found_for_throwable() {
    let rr = RollbackRule::pattern("java.lang.Throwable").unwrap();
    assert!(depth(&rr, &my_runtime()) > 0);
    assert!(depth(&rr, &io_exception()) > 0);
    assert!(depth(&rr, &fatal_bean_exception()) > 0);
    assert!(depth(&rr, &runtime()) > 0);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__constructor_preconditions() {
    // Spring rejects Object.class (not a Throwable).
    assert!(RollbackRule::class(ExceptionClass::new("java.lang.Object", None)).is_err());
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__not_found() {
    let rr = RollbackRule::class(io_exception()).unwrap();
    assert_eq!(depth(&rr, &my_runtime()), -1);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__not_found_when_name_of_exception_thrown_starts_with_name_of_registered_exception()
 {
    let rr = RollbackRule::class(my_exception()).unwrap();
    assert_eq!(depth(&rr, &my_exception2()), -1);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__not_found_when_exception_thrown_is_nested_type_of_registered_exception()
 {
    let rr = RollbackRule::class(enclosing()).unwrap();
    assert_eq!(depth(&rr, &nested_in_enclosing()), -1);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__found_immediately_when_direct_match() {
    let rr = RollbackRule::class(exception()).unwrap();
    assert_eq!(depth(&rr, &exception()), 0);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__found_in_superclass_hierarchy() {
    let rr = RollbackRule::class(exception()).unwrap();
    assert_eq!(depth(&rr, &my_runtime()), 3);
}

#[test]
fn rollback_rule_attribute_tests__exception_type_tests__always_found_for_throwable() {
    let rr = RollbackRule::class(throwable()).unwrap();
    assert!(depth(&rr, &my_runtime()) > 0);
    assert!(depth(&rr, &io_exception()) > 0);
    assert!(depth(&rr, &fatal_bean_exception()) > 0);
    assert!(depth(&rr, &runtime()) > 0);
}

// ------------------------------------------------------ RuleBasedTransactionAttributeTests

fn rta(rules: Vec<RollbackRule>) -> TransactionAttribute {
    TransactionAttribute::with_rules(TransactionDefinition::new(Propagation::Required), rules)
}

#[test]
fn rule_based_transaction_attribute_tests__default_rule() {
    let rta = TransactionAttribute::new();
    assert!(rollback_on(&rta, &runtime()));
    assert!(rollback_on(&rta, &my_runtime()));
    assert!(!rollback_on(&rta, &exception()));
    assert!(!rollback_on(&rta, &io_exception()));
}

#[test]
fn rule_based_transaction_attribute_tests__rule_for_rollback_on_checked() {
    let rta = rta(vec![RollbackRule::pattern("java.io.IOException").unwrap()]);
    assert!(rollback_on(&rta, &runtime()));
    assert!(rollback_on(&rta, &my_runtime()));
    assert!(!rollback_on(&rta, &exception()));
    assert!(rollback_on(&rta, &io_exception()));
}

#[test]
fn rule_based_transaction_attribute_tests__rule_for_commit_on_unchecked() {
    let rta = rta(vec![
        RollbackRule::no_rollback_pattern(my_runtime().name.to_string()).unwrap(),
        RollbackRule::pattern("java.io.IOException").unwrap(),
    ]);
    assert!(rollback_on(&rta, &runtime()));
    assert!(!rollback_on(&rta, &my_runtime()));
    assert!(!rollback_on(&rta, &exception()));
    assert!(rollback_on(&rta, &io_exception()));
}

fn selective(rta: &TransactionAttribute) {
    assert!(rollback_on(rta, &runtime()));
    assert!(!rollback_on(rta, &exception()));
    assert!(rollback_on(rta, &remote_exception()));
}

#[test]
fn rule_based_transaction_attribute_tests__rule_for_selective_rollback_on_checked_with_string() {
    selective(&rta(vec![
        RollbackRule::pattern("java.rmi.RemoteException").unwrap(),
    ]));
}

#[test]
fn rule_based_transaction_attribute_tests__rule_for_selective_rollback_on_checked_with_class() {
    selective(&rta(vec![RollbackRule::class(remote_exception()).unwrap()]));
}

#[test]
fn rule_based_transaction_attribute_tests__rule_for_commit_on_subclass_of_checked() {
    let rta = rta(vec![
        RollbackRule::pattern("java.lang.Exception").unwrap(),
        RollbackRule::no_rollback_pattern("IOException").unwrap(),
    ]);
    assert!(rollback_on(&rta, &runtime()));
    assert!(rollback_on(&rta, &exception()));
    assert!(!rollback_on(&rta, &io_exception()));
}

#[test]
fn rule_based_transaction_attribute_tests__rollback_never() {
    let rta = rta(vec![
        RollbackRule::no_rollback_pattern("Throwable").unwrap(),
    ]);
    for c in [
        throwable(),
        runtime(),
        my_runtime(),
        exception(),
        io_exception(),
    ] {
        assert!(!rollback_on(&rta, &c), "{}", c.name);
    }
}

#[test]
fn rule_based_transaction_attribute_tests__to_string_matches_editor() {
    let rta = rta(vec![
        RollbackRule::no_rollback_pattern("Throwable").unwrap(),
    ]);
    let parsed = TransactionAttribute::parse(&rta.to_string())
        .unwrap()
        .unwrap();
    for c in [
        throwable(),
        runtime(),
        my_runtime(),
        exception(),
        io_exception(),
    ] {
        assert!(!rollback_on(&parsed, &c), "{}", c.name);
    }
}

#[test]
fn rule_based_transaction_attribute_tests__conflicting_rules_to_determine_exact_contract() {
    let business = exception().subclass("MyBusinessException");
    let warning = business.subclass("MyBusinessWarningException");
    let rta = rta(vec![
        RollbackRule::no_rollback_class(warning.clone()).unwrap(),
        RollbackRule::class(business.clone()).unwrap(),
    ]);
    assert!(rollback_on(&rta, &business));
    assert!(!rollback_on(&rta, &warning));
}

// --------------------------------------------------------- TransactionAttributeEditorTests

#[test]
fn transaction_attribute_editor_tests__empty_string() {
    assert!(TransactionAttribute::parse("").unwrap().is_none());
}

#[test]
fn transaction_attribute_editor_tests__valid_propagation_code_only() {
    let ta = TransactionAttribute::parse("PROPAGATION_REQUIRED")
        .unwrap()
        .unwrap();
    assert_eq!(ta.definition.propagation, Propagation::Required);
    assert_eq!(ta.definition.isolation, Isolation::Default);
    assert!(!ta.definition.read_only);
}

#[test]
fn transaction_attribute_editor_tests__invalid_propagation_code_only() {
    assert!(TransactionAttribute::parse("XXPROPAGATION_REQUIRED").is_err());
}

#[test]
fn transaction_attribute_editor_tests__valid_propagation_code_and_isolation_code() {
    let ta = TransactionAttribute::parse("PROPAGATION_REQUIRED, ISOLATION_READ_UNCOMMITTED")
        .unwrap()
        .unwrap();
    assert_eq!(ta.definition.propagation, Propagation::Required);
    assert_eq!(ta.definition.isolation, Isolation::ReadUncommitted);
}

#[test]
fn transaction_attribute_editor_tests__valid_propagation_and_isolation_codes_and_invalid_rollback_rule()
 {
    assert!(
        TransactionAttribute::parse("PROPAGATION_REQUIRED,ISOLATION_READ_UNCOMMITTED,XXX").is_err()
    );
}

#[test]
fn transaction_attribute_editor_tests__valid_propagation_code_and_isolation_code_and_rollback_rules1()
 {
    let ta = TransactionAttribute::parse(
        "PROPAGATION_MANDATORY,ISOLATION_REPEATABLE_READ,timeout_10,-IOException,+MyRuntimeException",
    )
    .unwrap()
    .unwrap();
    assert_eq!(ta.definition.propagation, Propagation::Mandatory);
    assert_eq!(ta.definition.isolation, Isolation::RepeatableRead);
    assert_eq!(ta.definition.timeout, 10);
    assert!(!ta.definition.read_only);
    assert!(rollback_on(&ta, &runtime()));
    assert!(!rollback_on(&ta, &exception()));
    assert!(rollback_on(&ta, &io_exception()));
    assert!(!rollback_on(&ta, &my_runtime()));
}

#[test]
fn transaction_attribute_editor_tests__valid_propagation_code_and_isolation_code_and_rollback_rules2()
 {
    let ta = TransactionAttribute::parse(
        "+IOException,readOnly,ISOLATION_READ_COMMITTED,-MyRuntimeException,PROPAGATION_SUPPORTS",
    )
    .unwrap()
    .unwrap();
    assert_eq!(ta.definition.propagation, Propagation::Supports);
    assert_eq!(ta.definition.isolation, Isolation::ReadCommitted);
    assert_eq!(ta.definition.timeout, TIMEOUT_DEFAULT);
    assert!(ta.definition.read_only);
    assert!(rollback_on(&ta, &runtime()));
    assert!(!rollback_on(&ta, &exception()));
    assert!(!rollback_on(&ta, &io_exception()));
    assert!(rollback_on(&ta, &my_runtime()));
}

#[test]
fn transaction_attribute_editor_tests__default_transaction_attribute_to_string() {
    let mut source = TransactionAttribute::new();
    source.definition.propagation = Propagation::Supports;
    source.definition.isolation = Isolation::RepeatableRead;
    source.definition.timeout = 10;
    source.definition.read_only = true;
    let ta = TransactionAttribute::parse(&source.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(source, ta);
    assert_eq!(ta.definition.propagation, Propagation::Supports);
    assert_eq!(ta.definition.isolation, Isolation::RepeatableRead);
    assert_eq!(ta.definition.timeout, 10);
    assert!(ta.definition.read_only);
    assert!(rollback_on(&ta, &runtime()));
    assert!(!rollback_on(&ta, &exception()));
    source.definition.timeout = 9;
    assert_ne!(source, ta);
    source.definition.timeout = 10;
    assert_eq!(source, ta);
}

#[test]
fn transaction_attribute_editor_tests__rule_based_transaction_attribute_to_string() {
    let mut source = TransactionAttribute::new();
    source.definition.propagation = Propagation::Supports;
    source.definition.isolation = Isolation::RepeatableRead;
    source.definition.timeout = 10;
    source.definition.read_only = true;
    source
        .rollback_rules
        .push(RollbackRule::pattern("IllegalArgumentException").unwrap());
    source
        .rollback_rules
        .push(RollbackRule::no_rollback_pattern("IllegalStateException").unwrap());
    let ta = TransactionAttribute::parse(&source.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(source, ta);
    assert_eq!(ta.definition.timeout, 10);
    assert!(ta.definition.read_only);
    let iae = runtime().subclass("java.lang.IllegalArgumentException");
    let ise = runtime().subclass("java.lang.IllegalStateException");
    assert!(rollback_on(&ta, &iae));
    assert!(!rollback_on(&ta, &ise));
    source.rollback_rules.clear();
    assert_ne!(source, ta);
    source
        .rollback_rules
        .push(RollbackRule::pattern("IllegalArgumentException").unwrap());
    source
        .rollback_rules
        .push(RollbackRule::no_rollback_pattern("IllegalStateException").unwrap());
    assert_eq!(source, ta);
}

// ------------------------------------------------------------ Rust error types as rules
// (ultrafast-specific; not Spring tests, so not in the ledger)

#[derive(Debug)]
struct NotFound;
#[derive(Debug)]
struct Conflict(NotFound);

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not found")
    }
}
impl std::error::Error for NotFound {}
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("conflict")
    }
}
impl std::error::Error for Conflict {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[test]
fn rust_error_type_rule_matches_type_and_source_chain() {
    let rr = RollbackRule::of::<NotFound>();
    assert_eq!(rr.depth(&Thrown::of_error(&NotFound)), 0);
    assert_eq!(rr.depth(&Thrown::of_error(&Conflict(NotFound))), 1);
    let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(NotFound);
    assert_eq!(rr.depth(&Thrown::of_dyn(&*boxed)), 0);
    assert_eq!(
        RollbackRule::of::<Conflict>().depth(&Thrown::of_error(&NotFound)),
        -1
    );
}

#[test]
fn rust_errors_roll_back_by_default_and_no_rollback_rules_win() {
    let ta = TransactionAttribute::new();
    assert!(ta.rollback_on(&Thrown::of_error(&NotFound)));
    let ta = rta(vec![RollbackRule::no_rollback_of::<NotFound>()]);
    assert!(!ta.rollback_on(&Thrown::of_error(&NotFound)));
    // A closer rule wins: Conflict (depth 0) rolls back although its source NotFound commits.
    let ta = rta(vec![
        RollbackRule::no_rollback_of::<NotFound>(),
        RollbackRule::of::<Conflict>(),
    ]);
    assert!(ta.rollback_on(&Thrown::of_error(&Conflict(NotFound))));
}
