//! Ported from `org.springframework.expression.spel.ArrayConstructorTests` and
//! `org.springframework.expression.spel.ast.InlineCollectionTests` (the constant-instance caching
//! tests are gaps; the two compiler tests are not-applicable).
#![allow(non_snake_case)]

mod common;

use common::{Bean, s, st, t, v};
use ultrafast_expression::{
    EvaluationContext, JavaType, SpelExpressionParser, SpelMessage, Value, ast::NodeKind,
};

const INTEGER: &str = "java.lang.Integer";
const STRING: &str = "java.lang.String";

// ---------------------------------------------------------------- ArrayConstructorTests

/// Spring's `ObjectUtils.nullSafeToString` for arrays.
fn null_safe_to_string(v: &Value) -> String {
    let Value::Array(a) = v else {
        panic!("not an array: {v:?}")
    };
    let items = a.items();
    if a.component().name() == "byte" {
        let hex: String = items
            .iter()
            .map(|b| format!("{:02x}", b.as_i64().unwrap() as u8))
            .collect();
        return format!("{{{hex}}}");
    }
    let parts: Vec<String> = items
        .iter()
        .map(|x| match x {
            Value::Char(c) => format!("'{c}'"),
            other => other.to_java_string(),
        })
        .collect();
    format!("{{{}}}", parts.join(", "))
}

fn evaluate_array_building_expression(e: &str, expected: &str) {
    let array = SpelExpressionParser::new()
        .parse_expression(e)
        .unwrap()
        .get_value()
        .unwrap_or_else(|x| panic!("{e}: {x}"));
    assert!(matches!(array, Value::Array(_)), "{e} is not an array");
    assert_eq!(null_safe_to_string(&array), expected, "{e}");
}

#[test]
fn array_constructor_tests__conversion() {
    let t = t();
    t.evaluate("new String[]{1,2,3}[0]", s("1"), STRING);
    t.evaluate("new int[]{'123'}[0]", v(123), INTEGER);
}

#[test]
fn array_constructor_tests__primitive_type_array_constructors() {
    for (e, x) in [
        ("new int[]{}", "{}"),
        ("new int[]{1,2,3,4}", "{1, 2, 3, 4}"),
        ("new boolean[]{true,false,true}", "{true, false, true}"),
        ("new char[]{'a','b','c'}", "{'a', 'b', 'c'}"),
        ("new long[]{1,2,3,4,5}", "{1, 2, 3, 4, 5}"),
        ("new short[]{2,3,4,5,6}", "{2, 3, 4, 5, 6}"),
        ("new double[]{1d,2d,3d,4d}", "{1.0, 2.0, 3.0, 4.0}"),
        ("new float[]{1f,2f,3f,4f}", "{1.0, 2.0, 3.0, 4.0}"),
        ("new byte[]{1,2,3,4}", "{01020304}"),
    ] {
        evaluate_array_building_expression(e, x);
    }
    t().evaluate("new int[]{}.length", s("0"), INTEGER);
}

#[test]
fn array_constructor_tests__primitive_type_array_constructors_elements() {
    let t = t();
    t.evaluate("new int[]{1,2,3,4}[0]", v(1), INTEGER);
    t.evaluate(
        "new boolean[]{true,false,true}[0]",
        v(true),
        "java.lang.Boolean",
    );
    t.evaluate(
        "new char[]{'a','b','c'}[0]",
        v(Value::Char('a')),
        "java.lang.Character",
    );
    t.evaluate("new long[]{1,2,3,4,5}[0]", v(1i64), "java.lang.Long");
    t.evaluate(
        "new short[]{2,3,4,5,6}[0]",
        v(Value::Short(2)),
        "java.lang.Short",
    );
    t.evaluate(
        "new double[]{1d,2d,3d,4d}[0]",
        v(1.0f64),
        "java.lang.Double",
    );
    t.evaluate("new float[]{1f,2f,3f,4f}[0]", v(1.0f32), "java.lang.Float");
    t.evaluate(
        "new byte[]{1,2,3,4}[0]",
        v(Value::Byte(1)),
        "java.lang.Byte",
    );
    t.evaluate(
        "new String(new char[]{'h','e','l','l','o'})",
        s("hello"),
        STRING,
    );
}

#[test]
fn array_constructor_tests__error_cases() {
    use SpelMessage as M;
    let t = t();
    for (e, m) in [
        ("new int[]", M::MISSING_ARRAY_DIMENSION),
        ("new String[]", M::MISSING_ARRAY_DIMENSION),
        ("new int[3][]", M::MISSING_ARRAY_DIMENSION),
        ("new int[][1]", M::MISSING_ARRAY_DIMENSION),
        (
            "new char[7]{'a','c','d','e'}",
            M::INITIALIZER_LENGTH_INCORRECT,
        ),
        (
            "new char[3]{'a','c','d','e'}",
            M::INITIALIZER_LENGTH_INCORRECT,
        ),
        (
            "new int[][]{{1,2},{3,4}}",
            M::MULTIDIM_ARRAY_INITIALIZER_NOT_SUPPORTED,
        ),
        ("new char[2]{'hello','world'}", M::TYPE_CONVERSION_ERROR),
        ("new Integer[3]{'3','ghi','5'}", M::TYPE_CONVERSION_ERROR),
        ("new String('a','c','d')", M::CONSTRUCTOR_INVOCATION_PROBLEM),
        (
            "new java.util.ArrayList(T(java.lang.Integer).MAX_VALUE)",
            M::CONSTRUCTOR_INVOCATION_PROBLEM,
        ),
    ] {
        t.evaluate_and_check_error(e, m, None, &[]);
    }
    let threshold = 256 * 1024;
    for e in [
        "new int[T(java.lang.Integer).MAX_VALUE]",
        "new int[1024 * 1024][1024 * 1024]",
    ] {
        t.evaluate_and_check_error(
            e,
            M::MAX_ARRAY_ELEMENTS_THRESHOLD_EXCEEDED,
            Some(0),
            &[threshold.into()],
        );
    }
}

#[test]
fn array_constructor_tests__type_array_constructors() {
    let t = t();
    t.evaluate("new String[]{'a','b','c','d'}[1]", s("b"), STRING);
    t.evaluate_and_check_error(
        "new String[]{'a','b','c','d'}.size()",
        SpelMessage::METHOD_NOT_FOUND,
        Some(30),
        &[st("size()"), st("java.lang.String[]")],
    );
    t.evaluate("new String[]{'a','b','c','d'}.length", v(4), INTEGER);
}

#[test]
fn array_constructor_tests__basic_array() {
    t().evaluate(
        "new String[3]",
        s("java.lang.String[3]{null,null,null}"),
        "java.lang.String[]",
    );
}

#[test]
fn array_constructor_tests__multi_dimensional_arrays() {
    let t = t();
    t.evaluate(
        "new String[2][2]",
        s("[Ljava.lang.String;[2]{[2]{null,null},[2]{null,null}}"),
        "java.lang.String[][]",
    );
    t.evaluate(
        "new String[3][2][1]",
        s(
            "[[Ljava.lang.String;[3]{[2]{[1]{null},[1]{null}},[2]{[1]{null},[1]{null}},[2]{[1]{null},[1]{null}}}",
        ),
        "java.lang.String[][][]",
    );
}

#[test]
fn array_constructor_tests__no_array_construction() {
    let ctx = EvaluationContext::simple_read_write();
    let err = SpelExpressionParser::new()
        .parse_expression("new int[2]")
        .unwrap()
        .get_value_in(&ctx)
        .expect_err("no array construction");
    assert!(err.is_evaluation_exception(), "{err}");
}

// ---------------------------------------------------------------- InlineCollectionTests

fn parse(e: &str) -> ultrafast_expression::SpelExpression {
    SpelExpressionParser::new().parse_raw(e).unwrap()
}

fn ints(xs: &[i32]) -> Vec<Value> {
    xs.iter().map(|i| Value::Int(*i)).collect()
}

fn list_items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items(),
        other => panic!("not a list: {other:?}"),
    }
}

fn map_entries(v: &Value) -> Vec<(Value, Value)> {
    match v {
        Value::Map(m) => m.entries(),
        other => panic!("not a map: {other:?}"),
    }
}

fn assert_inline_list(e: &str, constant: bool) -> ultrafast_expression::SpelExpression {
    let expr = parse(e);
    assert!(
        matches!(expr.ast().kind, NodeKind::InlineList { .. }),
        "{e}"
    );
    assert_eq!(expr.ast().is_constant(), constant, "isConstant {e}");
    expr
}

fn assert_inline_map(e: &str, constant: bool) -> ultrafast_expression::SpelExpression {
    let expr = parse(e);
    assert!(matches!(expr.ast().kind, NodeKind::InlineMap { .. }), "{e}");
    assert_eq!(expr.ast().is_constant(), constant, "isConstant {e}");
    expr
}

fn number_holder() -> Value {
    Bean::new("org.springframework.expression.spel.ast.InlineCollectionTests$NumberHolder")
        .field("num", 99)
        .writable("num", Some(JavaType::primitive("int")))
        .into_value()
}

#[test]
fn inline_collection_tests__inline_list_tests__dynamic_list_is_not_cached() {
    let e = assert_inline_list("{1, (5 - 3), 3, 4}", false);
    assert_eq!(list_items(&e.get_value().unwrap()), ints(&[1, 2, 3, 4]));
}

#[test]
fn inline_collection_tests__inline_list_tests__list_with_variable_is_not_cached() {
    let ctx = EvaluationContext::standard();
    let e = assert_inline_list("{1, -#num, 3, 4}", false);
    ctx.set_variable("num", 2);
    assert_eq!(
        list_items(&e.get_value_in(&ctx).unwrap()),
        ints(&[1, -2, 3, 4])
    );
}

#[test]
fn inline_collection_tests__inline_list_tests__list_with_property_access_is_not_cached() {
    let ctx = EvaluationContext::with_root(number_holder());
    let e = assert_inline_list("{1, -num, 3, 4}", false);
    assert_eq!(
        list_items(&e.get_value_in(&ctx).unwrap()),
        ints(&[1, -99, 3, 4])
    );
    parse("num = 2").get_value_in(&ctx).unwrap();
    assert_eq!(
        list_items(&e.get_value_in(&ctx).unwrap()),
        ints(&[1, -2, 3, 4])
    );
}

fn pairs<T: Into<Value> + Copy>(xs: &[(T, T)]) -> Vec<(Value, Value)> {
    xs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
}

#[test]
fn inline_collection_tests__inline_map_tests__dynamic_map_is_not_cached() {
    let e = assert_inline_map("{-1 : 2, (-2 - 1) : -4}", false);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(-1, 2), (-3, -4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_variable_is_not_cached() {
    let ctx = EvaluationContext::standard();
    let e = assert_inline_map("{-1 : 2, -3 : -#num}", false);
    ctx.set_variable("num", 4);
    assert_eq!(
        map_entries(&e.get_value_in(&ctx).unwrap()),
        pairs(&[(-1, 2), (-3, -4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_property_access_is_not_cached() {
    let ctx = EvaluationContext::with_root(number_holder());
    let e = assert_inline_map("{-1 : 2, -3 : -num}", false);
    assert_eq!(
        map_entries(&e.get_value_in(&ctx).unwrap()),
        pairs(&[(-1, 2), (-3, -99)])
    );
    parse("num = 4").get_value_in(&ctx).unwrap();
    assert_eq!(
        map_entries(&e.get_value_in(&ctx).unwrap()),
        pairs(&[(-1, 2), (-3, -4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_keys_is_cached() {
    let e = assert_inline_map("{-1 : 2, -3 : 4}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(-1, 2), (-3, 4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_values_is_cached() {
    let e = assert_inline_map("{1 : -2, 3 : -4}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(1, -2), (3, -4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_long_values_is_cached() {
    let e = assert_inline_map("{1L : -2L, 3L : -4L}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(1i64, -2i64), (3, -4)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_float_values_is_cached() {
    let e = assert_inline_map("{-1.0f : -2.0f, -3.0f : -4.0f}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(-1.0f32, -2.0f32), (-3.0, -4.0)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_real_values_is_cached() {
    let e = assert_inline_map("{-1.0 : -2.0, -3.0 : -4.0}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(-1.0f64, -2.0f64), (-3.0, -4.0)])
    );
}

#[test]
fn inline_collection_tests__inline_map_tests__map_with_negative_keys_and_negative_values_is_cached()
{
    let e = assert_inline_map("{-1 : -2, -3 : -4}", true);
    assert_eq!(
        map_entries(&e.get_value().unwrap()),
        pairs(&[(-1, -2), (-3, -4)])
    );
}
