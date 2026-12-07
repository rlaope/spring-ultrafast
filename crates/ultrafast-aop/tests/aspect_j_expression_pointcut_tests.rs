#![allow(non_snake_case)]
//! Ports of Spring's `AspectJExpressionPointcutTests` and `TypePatternClassFilterTests`
//! (spring-aop). Java classes and methods are described with `MethodSignature` (what the
//! weaver extracts from Rust items at compile time); Java packages become module paths.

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

const BEANS: &str = "org.springframework.beans.testfixture.beans";

fn get_age() -> MethodSignature {
    m(BEANS, Some("TestBean"), "getAge", &[], "int")
}
fn set_age() -> MethodSignature {
    m(BEANS, Some("TestBean"), "setAge", &["int"], "void")
}
fn set_some_number(arg: &str) -> MethodSignature {
    m(BEANS, Some("TestBean"), "setSomeNumber", &[arg], "()")
}
fn absquatulate() -> MethodSignature {
    m(
        "org.springframework.aop.aspectj",
        Some("OtherIOther"),
        "absquatulate",
        &[],
        "()",
    )
}
fn deep_bean() -> MethodSignature {
    m(
        &format!("{BEANS}.subpkg"),
        Some("DeepBean"),
        "aMethod",
        &["String"],
        "()",
    )
}

fn pc(e: &str) -> Pointcut {
    Pointcut::parse(e).unwrap()
}

// ------------------------------------------------------------ AspectJExpressionPointcutTests

#[test]
fn aspect_j_expression_pointcut_tests__match_explicit() {
    let p = pc("execution(int org.springframework.beans.testfixture.beans.TestBean.getAge())");
    assert!(
        p.matches(&get_age()),
        "Expression should match getAge() method"
    );
    assert!(
        !p.matches(&set_age()),
        "Expression should not match setAge() method"
    );
}

#[test]
fn aspect_j_expression_pointcut_tests__match_with_type_pattern() {
    let p = pc("execution(* *..TestBean.*Age(..))");
    assert!(p.matches(&get_age()));
    assert!(
        p.matches(&set_age()),
        "Expression should match setAge(int) method"
    );
}

#[test]
fn aspect_j_expression_pointcut_tests__this_case() {
    let test_bean = pc("this(org.springframework.beans.testfixture.beans.TestBean)");
    let i_other = pc("this(org.springframework.aop.aspectj.OtherIOther)");
    assert!(test_bean.matches(&get_age()));
    assert!(i_other.matches(&absquatulate()));
    assert!(!test_bean.matches(&absquatulate()));
}

#[test]
fn aspect_j_expression_pointcut_tests__target() {
    let test_bean = pc("target(org.springframework.beans.testfixture.beans.TestBean)");
    assert!(test_bean.matches(&get_age()));
    assert!(!test_bean.matches(&absquatulate()));
}

fn within_package(match_subpackages: bool) {
    let expr = if match_subpackages {
        "within(org.springframework.beans.testfixture.beans..*)"
    } else {
        "within(org.springframework.beans.testfixture.beans.*)"
    };
    let p = pc(expr);
    assert!(p.matches(&get_age()));
    assert_eq!(p.matches(&deep_bean()), match_subpackages);
    assert!(!p.matches(&m("java.lang", Some("String"), "length", &[], "int")));
    assert!(!p.matches(&absquatulate()));
}

#[test]
fn aspect_j_expression_pointcut_tests__within_root_package() {
    within_package(false);
}

#[test]
fn aspect_j_expression_pointcut_tests__within_root_and_subpackages() {
    within_package(true);
}

#[test]
fn aspect_j_expression_pointcut_tests__match_with_args() {
    // args() is checked against declared parameter types at compile time.
    let p = pc(
        "execution(void org.springframework.beans.testfixture.beans.TestBean.setSomeNumber(*)) && args(f64)",
    );
    assert!(
        p.matches(&set_some_number("f64")),
        "Should match with setSomeNumber with Double input"
    );
    assert!(
        !p.matches(&set_some_number("i32")),
        "Should not match setSomeNumber with Integer input"
    );
    assert!(!p.matches(&get_age()), "Should not match getAge");
}

#[test]
fn aspect_j_expression_pointcut_tests__invalid_expression() {
    let e = Pointcut::parse(
        "execution(void org.springframework.beans.testfixture.beans.TestBean.setSomeNumber(Number) && args(Double)",
    );
    assert!(e.is_err());
}

#[test]
fn aspect_j_expression_pointcut_tests__with_unsupported_pointcut_primitive() {
    let e =
        Pointcut::parse("call(int org.springframework.beans.testfixture.beans.TestBean.getAge())")
            .unwrap_err();
    assert!(
        e.to_string()
            .contains("Unsupported pointcut primitive 'call'"),
        "{e}"
    );
}

#[test]
fn aspect_j_expression_pointcut_tests__and_substitution() {
    let p = pc("execution(* *(..)) and args(String)");
    assert_eq!(p.to_string(), "execution(* *(..)) && args(String)");
}

#[test]
fn aspect_j_expression_pointcut_tests__multiple_and_substitutions() {
    let p = pc("execution(* *(..)) and args(String) and this(Object)");
    assert_eq!(
        p.to_string(),
        "execution(* *(..)) && args(String) && this(Object)"
    );
}

#[test]
fn aspect_j_expression_pointcut_tests__match_generic_argument() {
    let p = pc("execution(* set*(Vec<org.springframework.beans.testfixture.beans.TestBean>))");
    let has = |name: &str, arg: &str| m(BEANS, Some("HasGeneric"), name, &[arg], "()");
    assert!(p.matches(&has("setFriends", "Vec<TestBean>")));
    assert!(p.matches(&has("setEnemies", "Vec<crate::beans::TestBean>")));
    assert!(!p.matches(&has("setPartners", "Vec<i64>")));
    assert!(!p.matches(&has("setPhoneNumbers", "Vec<String>")));
    assert!(!p.matches(&get_age()));
}

#[test]
fn aspect_j_expression_pointcut_tests__match_varargs() {
    let p = pc("execution(int *.*(String, Object...))");
    let query = m(
        "my.jdbc",
        Some("MyTemplate"),
        "queryForInt",
        &["String", "&[Object]"],
        "int",
    );
    assert!(p.matches(&query));
    assert!(!p.matches(&get_age()));
    assert!(!p.matches(&m(
        BEANS,
        Some("HasGeneric"),
        "setFriends",
        &["Vec<TestBean>"],
        "()"
    )));
}

fn tx_annotated(name: &str) -> MethodSignature {
    let mut s = m(
        "test.annotation",
        Some("HasTransactionalAnnotation"),
        name,
        &[],
        "()",
    );
    s.type_annotations = vec!["test::annotation::transaction::Tx".into()];
    s
}

#[test]
fn aspect_j_expression_pointcut_tests__match_annotation_on_class_with_at_within() {
    let p = pc("@within(test.annotation.transaction.Tx)");
    assert!(!p.matches(&get_age()));
    assert!(p.matches(&tx_annotated("foo")));
    assert!(p.matches(&tx_annotated("bar")));
}

#[test]
fn aspect_j_expression_pointcut_tests__match_annotation_on_class_without_binding() {
    let p = pc("within(@test.annotation.transaction.Tx *)");
    assert!(!p.matches(&get_age()));
    assert!(p.matches(&tx_annotated("foo")));
}

#[test]
fn aspect_j_expression_pointcut_tests__match_annotation_on_class_with_subpackage_wildcard() {
    let p = pc("within(@(test.annotation..*) *)");
    assert!(!p.matches(&get_age()));
    assert!(p.matches(&tx_annotated("foo")));
}

#[test]
fn aspect_j_expression_pointcut_tests__annotation_on_method_with_f_q_n() {
    let p = pc("@annotation(test.annotation.transaction.Tx)");
    assert!(!p.matches(&get_age()));
    assert!(
        !p.matches(&tx_annotated("foo")),
        "class-level annotation is not a method annotation"
    );
    let mut bean_a = m("test", Some("BeanA"), "getAge", &[], "int");
    bean_a.annotations = vec!["test::annotation::transaction::Tx".into()];
    assert!(p.matches(&bean_a));
    bean_a.annotations = vec!["transactional".into()];
    assert!(!p.matches(&bean_a));
}

// --------------------------------------------------------------- TypePatternClassFilterTests

fn class(path: &str) -> MethodSignature {
    let (pkg, ty) = path.rsplit_once('.').unwrap();
    m(pkg, Some(ty), "anyMethod", &[], "()")
}

#[test]
fn type_pattern_class_filter_tests__invalid_pattern() {
    assert!(Pointcut::parse("within(-").is_err());
}

#[test]
fn type_pattern_class_filter_tests__valid_pattern_matching() {
    let p = pc("within(org.springframework.beans.testfixture.beans.*)");
    assert!(
        p.matches(&class(&format!("{BEANS}.TestBean"))),
        "Must match: in package"
    );
    assert!(
        p.matches(&class(&format!("{BEANS}.ITestBean"))),
        "Must match: in package"
    );
    assert!(
        p.matches(&class(&format!("{BEANS}.IOther"))),
        "Must match: in package"
    );
    assert!(
        !p.matches(&class(&format!("{BEANS}.subpkg.DeepBean"))),
        "Must be excluded: in wrong package"
    );
    assert!(!p.matches(&class("org.springframework.beans.factory.BeanFactory")));
    assert!(!p.matches(&class(
        "org.springframework.beans.factory.support.DefaultListableBeanFactory"
    )));
}

#[test]
fn type_pattern_class_filter_tests__and_or_not_replacement() {
    let p = pc("within(java.lang.Object) or within(java.lang.String)");
    assert!(!p.matches(&class("java.lang.Number")), "matches Number");
    assert!(p.matches(&class("java.lang.Object")), "matches Object");
    assert!(p.matches(&class("java.lang.String")), "matches String");
    let p = pc("within(java.lang.*) and not within(java.lang.Float)");
    assert!(!p.matches(&class("java.lang.Float")), "matches Float");
    assert!(p.matches(&class("java.lang.Double")), "matches Double");
}

#[test]
fn type_pattern_class_filter_tests__equals() {
    let f1 = pc("within(org.springframework.beans.testfixture.beans.*)");
    let f2 = pc("within(org.springframework.beans.testfixture.beans.*)");
    let f3 = pc("within(org.springframework.tests.*)");
    assert_eq!(f1, f2);
    assert_ne!(f1, f3);
}

#[test]
fn type_pattern_class_filter_tests__to_string_output() {
    let f1 = pc("within(org.springframework.beans.testfixture.beans.*)");
    assert_eq!(
        f1.to_string(),
        "within(org.springframework.beans.testfixture.beans.*)"
    );
    assert_eq!(
        f1.to_string(),
        pc("within(org.springframework.beans.testfixture.beans.*)").to_string()
    );
}

// --------------------------------------------------------------------- Rust path syntax

#[test]
fn rust_paths_and_crate_prefix() {
    let s = m(
        "shop.service",
        Some("OrderService"),
        "place",
        &["u64"],
        "Result<(), Error>",
    );
    assert!(pc("execution(* crate::service::OrderService::place(..))").matches(&s));
    assert!(pc("execution(* service::*Service::*(u64))").matches(&s));
    assert!(pc("execution(Result<(), Error> *(..))").matches(&s));
    assert!(!pc("execution(* *(String))").matches(&s));
    assert!(pc("within(shop..*)").matches(&s));
}
