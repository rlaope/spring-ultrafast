//! Ported from `org.springframework.expression.spel.SelectionAndProjectionTests`.
#![allow(non_snake_case)]

mod common;

use std::any::Any;
use std::sync::Arc;

use common::{Bean, Exp, assert_max_operations, s, t};
use ultrafast_expression::{
    EvaluationContext, JavaType, ListKind, Map, MapKind, SpelExpressionParser, SpelMessage,
    SpelObject, Value, convert::types,
};

const OUTER: &str = "org.springframework.expression.spel.SelectionAndProjectionTests";

fn raw(e: &str) -> ultrafast_expression::SpelExpression {
    SpelExpressionParser::new().parse_raw(e).unwrap()
}

fn ints(r: std::ops::Range<i32>) -> Vec<Value> {
    r.map(Value::Int).collect()
}

fn list_test_bean() -> Value {
    Bean::new(&format!("{OUTER}$ListTestBean"))
        .field("integers", Value::list(ints(0..10)))
        .into_value()
}

fn set_test_bean() -> Value {
    let set = ultrafast_expression::List::new(ListKind::LinkedHashSet, ints(0..10));
    Bean::new(&format!("{OUTER}$SetTestBean"))
        .field("integers", Value::List(set))
        .into_value()
}

fn array_test_bean() -> Value {
    Bean::new(&format!("{OUTER}$ArrayTestBean"))
        .field(
            "ints",
            Value::array(JavaType::primitive("int"), ints(0..10)),
        )
        .field("integers", Value::array(types::integer(), ints(0..10)))
        .into_value()
}

fn map_test_bean() -> Value {
    let colors = [
        ("red", "rot"),
        ("brown", "braun"),
        ("blue", "blau"),
        ("yellow", "gelb"),
        ("beige", "beige"),
    ];
    let map = Map::new(
        MapKind::TreeMap,
        colors
            .iter()
            .map(|(k, v)| (Value::from(*k), Value::from(*v)))
            .collect(),
    );
    Bean::new(&format!("{OUTER}$MapTestBean"))
        .field("colors", Value::Map(map))
        .into_value()
}

/// Spring's `Counter implements Iterable<Integer>` (not a `Collection`).
struct Counter(i32);

impl SpelObject for Counter {
    fn type_name(&self) -> &str {
        "org.springframework.expression.spel.SelectionAndProjectionTests$Counter"
    }
    fn iterate(&self) -> Option<Vec<Value>> {
        Some((1..=self.0).map(Value::Int).collect())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn counter(n: i32) -> Value {
    Value::Object(Arc::new(Counter(n)))
}

fn integer_test_bean(n: Value) -> Value {
    let wrapper = Bean::new(&format!("{OUTER}$NumberWrapper"))
        .field("value", n)
        .into_value();
    Bean::new(&format!("{OUTER}$IntegerTestBean"))
        .field("wrapper", wrapper)
        .into_value()
}

fn ten_numbers() -> Value {
    Value::list((1..=10).map(Value::Int).collect())
}

fn ten_numbers_array() -> Value {
    Value::array(types::integer(), (1..=10).map(Value::Int).collect())
}

fn ten_numbers_map() -> Value {
    Value::Map(Map::new(
        MapKind::LinkedHashMap,
        (1..=10).map(|n| (Value::Int(n), Value::Int(n))).collect(),
    ))
}

fn as_int(ctx: &EvaluationContext, e: &str) -> Value {
    raw(e)
        .get_value_as(ctx, &types::integer())
        .unwrap_or_else(|err| panic!("{e}: {err}"))
}

fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items(),
        Value::Array(a) => a.items(),
        other => panic!("not a collection: {other:?}"),
    }
}

fn map_keys(v: &Value) -> Vec<String> {
    let Value::Map(m) = v else {
        panic!("not a map: {v:?}")
    };
    m.entries()
        .iter()
        .map(|(k, _)| k.to_java_string())
        .collect()
}

// ------------------------------------------------------------------ SelectionTests

#[test]
fn selection_and_projection_tests__selection_tests__selection_on_unsupported_type() {
    let t = t();
    t.evaluate_and_check_error(
        "'abc'.?[#this < 5]",
        SpelMessage::INVALID_TYPE_FOR_SELECTION,
        None,
        &[],
    );
    t.evaluate_and_check_error(
        "null.?[#this < 5]",
        SpelMessage::INVALID_TYPE_FOR_SELECTION,
        None,
        &[],
    );
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_non_boolean_selection_criteria()
{
    let t = t();
    let m = SpelMessage::RESULT_OF_SELECTION_CRITERIA_IS_NOT_BOOLEAN;
    t.evaluate_and_check_error("mapOfNumbersUpToTen.?['hello']", m, None, &[]);
    t.evaluate_and_check_error("mapOfNumbersUpToTen.keySet().?['hello']", m, None, &[]);
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_safe_navigation() {
    let t = t();
    t.evaluate("null?.?[true]", Exp::Null, "");
    t.evaluate("{1,2,3}?.?[true]", s("[1, 2, 3]"), "java.util.ArrayList");
    t.evaluate(
        "{1,2,3,4,5,6}?.?[#this between {2, 4}]",
        s("[2, 3, 4]"),
        "java.util.ArrayList",
    );
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_a_s_t() {
    for e in ["'abc'.^[true]", "'abc'.?[true]", "'abc'.$[true]"] {
        let expr = SpelExpressionParser::new().parse_expression(e).unwrap();
        assert_eq!(expr.as_spel().unwrap().to_string_ast(), e);
    }
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_list() {
    let ctx = EvaluationContext::with_root(list_test_bean());
    let v = raw("integers.?[#this < 5]")
        .get_value_as(&ctx, &types::list())
        .unwrap();
    assert_eq!(items(&v), ints(0..5));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_list() {
    let ctx = EvaluationContext::with_root(list_test_bean());
    assert_eq!(as_int(&ctx, "integers.^[#this < 5]"), Value::Int(0));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_list() {
    let ctx = EvaluationContext::with_root(list_test_bean());
    assert_eq!(as_int(&ctx, "integers.$[#this < 5]"), Value::Int(4));
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_set_and_regex() {
    let t = t();
    t.evaluate(
        "testMap.keySet().?[#this matches '.*o.*']",
        s("[monday]"),
        "java.util.ArrayList",
    );
    t.evaluate(
        "testMap.keySet().?[#this matches '.*r.*'].contains('saturday')",
        s("true"),
        "java.lang.Boolean",
    );
    t.evaluate(
        "testMap.keySet().?[#this matches '.*r.*'].size()",
        s("3"),
        "java.lang.Integer",
    );
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_set() {
    let ctx = EvaluationContext::with_root(set_test_bean());
    let v = raw("integers.?[#this < 5]")
        .get_value_as(&ctx, &types::list())
        .unwrap();
    assert_eq!(items(&v), ints(0..5));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_set() {
    let ctx = EvaluationContext::with_root(set_test_bean());
    assert_eq!(as_int(&ctx, "integers.^[#this < 5]"), Value::Int(0));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_set() {
    let ctx = EvaluationContext::with_root(set_test_bean());
    assert_eq!(as_int(&ctx, "integers.$[#this < 5]"), Value::Int(4));
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_iterable() {
    for e in ["#root.?[#this <= 3]", "?[#this <= 3]"] {
        let ctx = EvaluationContext::with_root(counter(5));
        let v = raw(e).get_value_as(&ctx, &types::list()).unwrap();
        assert_eq!(items(&v), ints(1..4), "{e}");
    }
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_iterable() {
    for e in ["#root.^[#this <= 3]", "^[#this <= 3]"] {
        let ctx = EvaluationContext::with_root(counter(5));
        assert_eq!(as_int(&ctx, e), Value::Int(1), "{e}");
    }
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_iterable() {
    for e in ["#root.$[#this <= 3]", "$[#this <= 3]"] {
        let ctx = EvaluationContext::with_root(counter(5));
        assert_eq!(as_int(&ctx, e), Value::Int(3), "{e}");
    }
}

#[test]
fn selection_and_projection_tests__selection_tests__index_into_iterable_selection() {
    let ctx = EvaluationContext::standard();
    ctx.set_variable("counter", counter(5));
    let p = SpelExpressionParser::new();
    let int = |e: &str| {
        p.parse_expression(e)
            .unwrap()
            .get_value_as(&ctx, &types::integer())
            .unwrap()
    };
    assert_eq!(int("#counter.^[true]"), Value::Int(1));
    assert_eq!(int("#counter.$[true]"), Value::Int(5));
    assert_eq!(int("#counter.?[true][1]"), Value::Int(2));
    assert_eq!(int("#counter.?[true][2]"), Value::Int(3));
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    let v = raw("integers.?[#this < 5]").get_value_in(&ctx).unwrap();
    assert_eq!(v.class_name(), "java.lang.Integer[]");
    assert_eq!(items(&v), ints(0..5));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    assert_eq!(as_int(&ctx, "integers.^[#this < 5]"), Value::Int(0));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    assert_eq!(as_int(&ctx, "integers.$[#this < 5]"), Value::Int(4));
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_primitive_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    let v = raw("ints.?[#this < 5]").get_value_in(&ctx).unwrap();
    assert_eq!(v.class_name(), "java.lang.Integer[]");
    assert_eq!(items(&v), ints(0..5));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_primitive_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    assert_eq!(as_int(&ctx, "ints.^[#this < 5]"), Value::Int(0));
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_primitive_array() {
    let ctx = EvaluationContext::with_root(array_test_bean());
    assert_eq!(as_int(&ctx, "ints.$[#this < 5]"), Value::Int(4));
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_with_map() {
    let ctx = EvaluationContext::with_root(map_test_bean());
    let p = SpelExpressionParser::new();
    let v = p
        .parse_expression("colors.?[key.startsWith('b')]")
        .unwrap()
        .get_value_in(&ctx)
        .unwrap();
    assert_eq!(map_keys(&v), ["beige", "blue", "brown"]);
    let v = p
        .parse_expression("colors.?[key.startsWith('X')]")
        .unwrap()
        .get_value_in(&ctx)
        .unwrap();
    assert!(map_keys(&v).is_empty());
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_item_in_map() {
    let ctx = EvaluationContext::with_root(map_test_bean());
    let v = raw("colors.^[key.startsWith('b')]")
        .get_value_in(&ctx)
        .unwrap();
    assert_eq!(map_keys(&v), ["beige"]);
}

#[test]
fn selection_and_projection_tests__selection_tests__select_last_item_in_map() {
    let ctx = EvaluationContext::with_root(map_test_bean());
    let v = raw("colors.$[key.startsWith('b')]")
        .get_value_in(&ctx)
        .unwrap();
    assert_eq!(map_keys(&v), ["brown"]);
}

#[test]
fn selection_and_projection_tests__selection_tests__selection_tracks_each_element() {
    for e in [
        "#root.?[false]",
        "#root.?[true]",
        "#root.^[false]",
        "#root.$[false]",
        "#root.$[true]",
    ] {
        assert_max_operations(e, ten_numbers(), 11);
        assert_max_operations(e, ten_numbers_array(), 11);
        assert_max_operations(e, ten_numbers_map(), 11);
    }
}

#[test]
fn selection_and_projection_tests__selection_tests__select_first_tracks_elements_until_first_match()
{
    assert_max_operations("#root.^[true]", ten_numbers(), 2);
    assert_max_operations("#root.^[true]", ten_numbers_map(), 2);
}

// ------------------------------------------------------------------ ProjectionTests

#[test]
fn selection_and_projection_tests__projection_tests__projection_on_unsupported_type() {
    let t = t();
    t.evaluate_and_check_error(
        "'abc'.![true]",
        SpelMessage::PROJECTION_NOT_SUPPORTED_ON_TYPE,
        None,
        &[],
    );
    t.evaluate_and_check_error(
        "null.![true]",
        SpelMessage::PROJECTION_NOT_SUPPORTED_ON_TYPE,
        None,
        &[],
    );
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_safe_navigation() {
    let t = t();
    t.evaluate("null?.![#this]", Exp::Null, "");
    t.evaluate(
        "{1,2,3}?.![#this % 2]",
        s("[1, 0, 1]"),
        "java.util.ArrayList",
    );
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_list() {
    let ctx = EvaluationContext::standard();
    ctx.set_variable(
        "testList",
        Value::list((5..8).map(|n| integer_test_bean(Value::Int(n))).collect()),
    );
    let v = raw("#testList.![wrapper.value]")
        .get_value_as(&ctx, &types::list())
        .unwrap();
    assert_eq!(items(&v), ints(5..8));
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_map() {
    t().evaluate(
        "mapOfNumbersUpToTen.![key > 5 ? value : null]",
        s("[null, null, null, null, null, six, seven, eight, nine, ten]"),
        "java.util.ArrayList",
    );
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_set() {
    let ctx = EvaluationContext::standard();
    let set = (5..8).map(|n| integer_test_bean(Value::Int(n))).collect();
    ctx.set_variable(
        "testSet",
        Value::List(ultrafast_expression::List::new(
            ListKind::LinkedHashSet,
            set,
        )),
    );
    let v = raw("#testSet.![wrapper.value]")
        .get_value_as(&ctx, &types::list())
        .unwrap();
    assert_eq!(items(&v), ints(5..8));
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_iterable() {
    for e in ["#root.![#this * 2]", "![#this * 2]"] {
        let ctx = EvaluationContext::with_root(counter(5));
        let v = raw(e).get_value_as(&ctx, &types::list()).unwrap();
        assert_eq!(items(&v), [2, 4, 6, 8, 10].map(Value::Int), "{e}");
    }
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_with_array() {
    let ctx = EvaluationContext::standard();
    let beans = vec![
        integer_test_bean(Value::Int(5)),
        integer_test_bean(Value::Float(5.9)),
        integer_test_bean(Value::Int(7)),
    ];
    ctx.set_variable(
        "testArray",
        Value::array(JavaType::class(&format!("{OUTER}$IntegerTestBean")), beans),
    );
    let v = raw("#testArray.![wrapper.value]")
        .get_value_in(&ctx)
        .unwrap();
    assert_eq!(v.class_name(), "java.lang.Number[]");
    assert_eq!(items(&v), [Value::Int(5), Value::Float(5.9), Value::Int(7)]);
}

#[test]
fn selection_and_projection_tests__projection_tests__projection_tracks_each_element() {
    assert_max_operations("#root.![#this]", ten_numbers(), 11);
    assert_max_operations("#root.![#this]", ten_numbers_array(), 11);
    assert_max_operations("#root.![#this]", ten_numbers_map(), 11);
}
