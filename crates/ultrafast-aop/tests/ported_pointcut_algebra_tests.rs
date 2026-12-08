#![allow(non_snake_case)]
//! Ports of Spring's pointcut-composition tests (spring-aop, `org.springframework.aop.support`):
//! `MethodMatchersTests`, `ClassFiltersTests`, `PointcutsTests`, `ComposablePointcutTests`,
//! `NameMatchMethodPointcutTests`, `RootClassFilterTests`, plus the remaining static-matching
//! case of `AspectJExpressionPointcutTests`.
//!
//! Spring composes `MethodMatcher`/`ClassFilter` objects; ultrafast composes [`Pointcut`]
//! expressions with `&&`, `||` and `!` (the `Pointcut::And`/`Or`/`Not` variants). Mapping:
//! `MethodMatcher.TRUE` = `execution(* *(..))`, `ClassFilter.TRUE` = `within(*..*)`,
//! `StartsWithMatcher("get")` = `execution(* get*(..))`, `Pointcuts.SETTERS` =
//! `execution(void set*(*))`, `Pointcuts.GETTERS` = `execution(* get*())`, a class filter on
//! one exact type = `this(Type)` / `within(pkg.Type)`. Java methods are described with
//! `MethodSignature`; the "target class" of a call is the signature's declaring type.

use ultrafast_aop::pointcut::glob;
use ultrafast_aop::{MethodSignature, Pointcut};

fn m(module: &str, ty: Option<&str>, name: &str, params: &[&str], ret: &str) -> MethodSignature {
    MethodSignature {
        module_path: module.split('.').map(str::to_string).collect(),
        declaring_type: ty.map(str::to_string),
        name: name.into(),
        param_types: params.iter().map(|s| s.to_string()).collect(),
        return_type: ret.into(),
        is_pub: true,
        annotations: vec![],
        type_annotations: vec![],
    }
}

fn pc(e: &str) -> Pointcut {
    Pointcut::parse(e).unwrap()
}

fn and(a: Pointcut, b: Pointcut) -> Pointcut {
    Pointcut::And(Box::new(a), Box::new(b))
}

fn or(a: Pointcut, b: Pointcut) -> Pointcut {
    Pointcut::Or(Box::new(a), Box::new(b))
}

fn not(a: Pointcut) -> Pointcut {
    Pointcut::Not(Box::new(a))
}

const BEANS: &str = "org.springframework.beans.testfixture.beans";
const SUPPORT: &str = "org.springframework.aop.support";

/// `MethodMatcher.TRUE`.
fn mm_true() -> Pointcut {
    pc("execution(* *(..))")
}

/// `ClassFilter.TRUE`.
fn cf_true() -> Pointcut {
    pc("within(*..*)")
}

/// `StartsWithMatcher(prefix)`.
fn starts_with(prefix: &str) -> Pointcut {
    pc(&format!("execution(* {prefix}*(..))"))
}

/// A method of `TestBean` invoked on an instance of `target` (TestBean or a subclass).
fn on(target: &str, name: &str, params: &[&str], ret: &str) -> MethodSignature {
    let module = if target == "TestBean" { BEANS } else { SUPPORT };
    m(module, Some(target), name, params, ret)
}

fn set_age(target: &str) -> MethodSignature {
    on(target, "setAge", &["int"], "()")
}
fn get_age(target: &str) -> MethodSignature {
    on(target, "getAge", &[], "int")
}
fn get_name(target: &str) -> MethodSignature {
    on(target, "getName", &[], "String")
}
fn absquatulate(target: &str) -> MethodSignature {
    on(target, "absquatulate", &[], "()")
}

fn exception_get_message() -> MethodSignature {
    m("java.lang", Some("Exception"), "getMessage", &[], "String")
}

fn class(path: &str) -> MethodSignature {
    let (pkg, ty) = path.rsplit_once('.').unwrap();
    m(pkg, Some(ty), "anyMethod", &[], "()")
}

// ------------------------------------------------------------------- MethodMatchersTests

#[test]
fn method_matchers_tests__default_matches_all() {
    let default_mm = mm_true();
    assert!(default_mm.matches(&exception_get_message()));
    assert!(default_mm.matches(&set_age("TestBean")));
}

#[test]
fn method_matchers_tests__single() {
    let mut default_mm = mm_true();
    assert!(default_mm.matches(&exception_get_message()));
    assert!(default_mm.matches(&set_age("TestBean")));
    default_mm = and(default_mm, starts_with("get"));
    assert!(default_mm.matches(&exception_get_message()));
    assert!(!default_mm.matches(&set_age("TestBean")));
}

#[test]
fn method_matchers_tests__static_method_matcher_union() {
    let union = or(starts_with("get"), starts_with("set"));
    assert!(union.matches(&set_age("TestBean")), "Matched setAge method");
    assert!(union.matches(&get_age("TestBean")), "Matched getAge method");
    let i_other_absquatulate = m(BEANS, Some("IOther"), "absquatulate", &[], "()");
    assert!(
        !union.matches(&i_other_absquatulate),
        "Didn't matched absquatulate method"
    );
}

#[test]
fn method_matchers_tests__union_equals() {
    let first = or(mm_true(), mm_true());
    let second = pc("execution(* *(..)) || execution(* *(..))");
    assert_eq!(first, second);
    assert_eq!(second, first);
}

#[test]
fn method_matchers_tests__negate_method_matcher() {
    let negate = not(starts_with("get"));
    assert!(negate.matches(&set_age("TestBean")));
}

#[test]
fn method_matchers_tests__negate_true_method_matcher() {
    let negate = not(mm_true());
    for ty in ["String", "Object", "Integer"] {
        assert!(!negate.matches(&m("java.lang", Some(ty), "testMethod", &[], "()")));
    }
}

#[test]
fn method_matchers_tests__negate_true_method_matcher_applied_twice() {
    let negate = not(not(mm_true()));
    assert_eq!(negate, pc("!!execution(* *(..))"));
    for ty in ["String", "Object", "Integer"] {
        assert!(negate.matches(&m("java.lang", Some(ty), "testMethod", &[], "()")));
    }
}

#[test]
fn method_matchers_tests__negate_is_not_equals_to_original_matcher() {
    let original = mm_true();
    let negate = not(original.clone());
    assert_ne!(original, negate);
}

#[test]
fn method_matchers_tests__negate_on_same_matcher_is_equals() {
    let original = mm_true();
    let first = not(original.clone());
    let second = not(original);
    assert_eq!(first, second);
}

// --------------------------------------------------------------------- ClassFiltersTests

#[test]
fn class_filters_tests__negate_class_filter() {
    // Spring mocks a filter that matches String.class; here the filter is `within(String)`.
    let filter = pc("within(java.lang.String)");
    assert!(filter.matches(&class("java.lang.String")));
    let negate = not(filter);
    assert!(!negate.matches(&class("java.lang.String")));
}

#[test]
fn class_filters_tests__negate_true_class_filter() {
    let negate = not(cf_true());
    for c in ["java.lang.String", "java.lang.Object", "java.lang.Integer"] {
        assert!(!negate.matches(&class(c)), "{c}");
    }
}

#[test]
fn class_filters_tests__negate_true_class_filter_applied_twice() {
    let negate = not(not(cf_true()));
    for c in ["java.lang.String", "java.lang.Object", "java.lang.Integer"] {
        assert!(negate.matches(&class(c)), "{c}");
    }
}

#[test]
fn class_filters_tests__negate_is_not_equals_to_original_filter() {
    let original = cf_true();
    let negate = not(original.clone());
    assert_ne!(original, negate);
}

#[test]
fn class_filters_tests__negate_on_same_filter_is_equals() {
    let original = cf_true();
    let first = not(original.clone());
    let second = not(original);
    assert_eq!(first, second);
}

// ------------------------------------------------------------------------ PointcutsTests

/// `allTestBeanMethodsPointcut`: class filter `type == TestBean`, every method.
fn all_test_bean_methods() -> Pointcut {
    pc("this(TestBean) && execution(* *(..))")
}
/// `Pointcuts.SETTERS`: `set*`, one parameter, `void`.
fn all_class_setters() -> Pointcut {
    pc("execution(void set*(*))")
}
/// `Pointcuts.GETTERS`: `get*`, no parameters.
fn all_class_getters() -> Pointcut {
    pc("execution(* get*())")
}
/// `RootClassFilter(MyTestBean)` + `set*` (MyTestBean has no subclass in these checks).
fn my_test_bean_setters() -> Pointcut {
    pc("this(MyTestBean) && execution(* set*(..))")
}
/// `NameMatchMethodPointcut().addMethodName("getAge")`.
fn all_class_get_age() -> Pointcut {
    pc("execution(* getAge(..))")
}
/// `NameMatchMethodPointcut().addMethodName("getName")`.
fn all_class_get_name() -> Pointcut {
    pc("execution(* getName(..))")
}

#[test]
fn pointcuts_tests__true_case() {
    let t = and(cf_true(), mm_true());
    assert!(t.matches(&set_age("TestBean")));
    assert!(t.matches(&get_age("TestBean")));
    assert!(t.matches(&absquatulate("TestBean")));
}

#[test]
fn pointcuts_tests__matches() {
    let setters = all_class_setters();
    assert!(setters.matches(&set_age("TestBean")));
    assert!(!setters.matches(&get_age("TestBean")));
    assert!(!setters.matches(&absquatulate("TestBean")));
    let getters = all_class_getters();
    assert!(!getters.matches(&set_age("TestBean")));
    assert!(getters.matches(&get_age("TestBean")));
    assert!(!getters.matches(&absquatulate("TestBean")));
}

#[test]
fn pointcuts_tests__union_of_setters_and_getters() {
    let union = or(all_class_getters(), all_class_setters());
    assert!(union.matches(&set_age("TestBean")));
    assert!(union.matches(&get_age("TestBean")));
    assert!(!union.matches(&absquatulate("TestBean")));
}

#[test]
fn pointcuts_tests__union_of_specific_getters() {
    let mut union = or(all_class_get_age(), all_class_get_name());
    assert!(!union.matches(&set_age("TestBean")));
    assert!(union.matches(&get_age("TestBean")));
    assert!(!all_class_get_age().matches(&get_name("TestBean")));
    assert!(union.matches(&get_name("TestBean")));
    assert!(!union.matches(&absquatulate("TestBean")));

    // Union with all setters
    union = or(union, all_class_setters());
    assert!(union.matches(&set_age("TestBean")));
    assert!(union.matches(&get_age("TestBean")));
    assert!(!all_class_get_age().matches(&get_name("TestBean")));
    assert!(union.matches(&get_name("TestBean")));
    assert!(!union.matches(&absquatulate("TestBean")));
    assert!(union.matches(&set_age("TestBean")));
}

#[test]
fn pointcuts_tests__union_of_all_setters_and_subclass_setters() {
    let my_setters = my_test_bean_setters();
    assert!(!my_setters.matches(&set_age("TestBean")));
    assert!(my_setters.matches(&set_age("MyTestBean")));
    assert!(!my_setters.matches(&get_age("TestBean")));

    let union = or(my_setters, all_class_getters());
    assert!(union.matches(&get_age("TestBean")));
    assert!(union.matches(&get_age("MyTestBean")));
    // Still doesn't match superclass setter
    assert!(union.matches(&set_age("MyTestBean")));
    assert!(!union.matches(&set_age("TestBean")));
}

#[test]
fn pointcuts_tests__simple_intersection() {
    let intersection = and(all_class_getters(), all_class_setters());
    assert!(!intersection.matches(&set_age("TestBean")));
    assert!(!intersection.matches(&get_age("TestBean")));
    assert!(!intersection.matches(&absquatulate("TestBean")));
    // and `allTestBeanMethodsPointcut` is the class-filter-only pointcut of this suite
    assert!(all_test_bean_methods().matches(&absquatulate("TestBean")));
    assert!(!all_test_bean_methods().matches(&absquatulate("MyTestBean")));
}

// ---------------------------------------------------------------- ComposablePointcutTests

/// `GETTER_METHOD_MATCHER`.
fn getter_mm() -> Pointcut {
    starts_with("get")
}
/// `GET_AGE_METHOD_MATCHER`.
fn get_age_mm() -> Pointcut {
    pc("execution(* getAge(..))")
}
/// `ABSQUATULATE_METHOD_MATCHER`.
fn absquatulate_mm() -> Pointcut {
    pc("execution(* absquatulate(..))")
}

#[test]
fn composable_pointcut_tests__match_all() {
    // `new ComposablePointcut()` = ClassFilter.TRUE && MethodMatcher.TRUE
    let pc = and(cf_true(), mm_true());
    assert!(cf_true().matches(&class("java.lang.Object")));
    let hash_code_on_exception = m("java.lang", Some("Exception"), "hashCode", &[], "int");
    assert!(pc.matches(&hash_code_on_exception));
}

#[test]
fn composable_pointcut_tests__union_method_matcher() {
    // Matches the getAge() method in any class
    let mut mm = get_age_mm();
    let composed = |mm: &Pointcut| and(cf_true(), mm.clone());
    assert!(!composed(&mm).matches(&absquatulate("TestBean")));
    assert!(composed(&mm).matches(&get_age("TestBean")));
    assert!(!composed(&mm).matches(&get_name("TestBean")));

    mm = or(mm, getter_mm());
    // Should now match all getter methods
    assert!(!composed(&mm).matches(&absquatulate("TestBean")));
    assert!(composed(&mm).matches(&get_age("TestBean")));
    assert!(composed(&mm).matches(&get_name("TestBean")));

    mm = or(mm, absquatulate_mm());
    // Should now match absquatulate() as well
    assert!(composed(&mm).matches(&absquatulate("TestBean")));
    assert!(composed(&mm).matches(&get_age("TestBean")));
    assert!(composed(&mm).matches(&get_name("TestBean")));
    // But it doesn't match everything
    assert!(!composed(&mm).matches(&set_age("TestBean")));
}

#[test]
fn composable_pointcut_tests__intersection_method_matcher() {
    let mut mm = mm_true();
    assert!(mm.matches(&absquatulate("TestBean")));
    assert!(mm.matches(&get_age("TestBean")));
    assert!(mm.matches(&get_name("TestBean")));

    mm = and(mm, getter_mm());
    assert!(!mm.matches(&absquatulate("TestBean")));
    assert!(mm.matches(&get_age("TestBean")));
    assert!(mm.matches(&get_name("TestBean")));

    mm = and(mm, get_age_mm());
    let pc = and(cf_true(), mm);
    assert!(!pc.matches(&absquatulate("TestBean")));
    assert!(pc.matches(&get_age("TestBean")));
    assert!(!pc.matches(&get_name("TestBean")));
}

// ----------------------------------------------------------- NameMatchMethodPointcutTests

#[test]
fn name_match_method_pointcut_tests__is_match() {
    assert!(glob("echo", "echo"));
    assert!(glob("ech*", "echo"));
    assert!(glob("setN*", "setName"));
    assert!(glob("set*", "setName"));
    assert!(!glob("set*", "getName"));
    assert!(!glob("set", "setName"));
    assert!(glob("*ing", "testing"));
}

// ------------------------------------------------------------------- RootClassFilterTests

#[test]
fn root_class_filter_tests__equals() {
    let filter1 = pc("within(java.lang.Exception)");
    let filter2 = pc("within(java.lang.Exception)");
    let filter3 = pc("within(org.springframework.beans.testfixture.beans.ITestBean)");
    assert_eq!(filter1, filter2);
    assert_ne!(filter1, filter3);
}

// ---------------------------------------------------------- AspectJExpressionPointcutTests

fn annotated_class(ty: &str, name: &str, params: &[&str]) -> MethodSignature {
    let mut s = m("test.annotation", Some(ty), name, params, "()");
    s.type_annotations = vec!["test::annotation::transaction::Tx".into()];
    s
}

#[test]
fn aspect_j_expression_pointcut_tests__match_annotation_on_class_with_exact_package_wildcard() {
    let p = pc("within(@(test.annotation.transaction.*) *)");
    assert!(!p.matches(&get_age("TestBean")));
    assert!(p.matches(&annotated_class("HasTransactionalAnnotation", "foo", &[])));
    assert!(p.matches(&annotated_class(
        "HasTransactionalAnnotation",
        "bar",
        &["String"]
    )));
    // BeanB is annotated with @Tx at class level ...
    assert!(p.matches(&annotated_class("BeanB", "setName", &["String"])));
    // ... BeanA only on its getAge() method.
    let mut bean_a = m("test", Some("BeanA"), "setName", &["String"], "()");
    assert!(!p.matches(&bean_a));
    bean_a.name = "getAge".into();
    bean_a.annotations = vec!["test::annotation::transaction::Tx".into()];
    assert!(!p.matches(&bean_a));
    // A sibling package is excluded by the exact-package wildcard.
    let mut other = m("test", Some("BeanC"), "foo", &[], "()");
    other.type_annotations = vec!["test::annotation::other::Tx".into()];
    assert!(!p.matches(&other));
}

// ------------------------------------------------------------------------ AopUtilsTests

/// `AopUtils.canApply(pc, Class)`: whether the pointcut matches any method of the class.
fn can_apply(pc: &Pointcut, methods: &[MethodSignature]) -> bool {
    methods.iter().any(|m| pc.matches(m))
}

fn object_methods() -> Vec<MethodSignature> {
    ["hashCode", "toString", "getClass", "notify"]
        .iter()
        .map(|n| m("java.lang", Some("Object"), n, &[], "()"))
        .collect()
}

#[test]
fn aop_utils_tests__pointcut_can_never_apply() {
    let no = not(mm_true());
    assert!(!can_apply(&no, &object_methods()));
}

#[test]
fn aop_utils_tests__pointcut_always_applies() {
    let always = and(cf_true(), mm_true());
    assert!(can_apply(&always, &object_methods()));
    let test_bean = vec![get_age("TestBean"), set_age("TestBean")];
    assert!(can_apply(&always, &test_bean));
}

#[test]
fn aop_utils_tests__pointcut_applies_to_one_method_on_object() {
    let pc = pc("execution(* hashCode(..))");
    assert!(can_apply(&pc, &object_methods()));
    assert_eq!(object_methods().iter().filter(|m| pc.matches(m)).count(), 1);
}
