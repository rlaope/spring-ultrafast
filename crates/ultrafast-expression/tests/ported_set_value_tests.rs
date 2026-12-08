//! Ported from `org.springframework.expression.spel.SetValueTests` (against the
//! `TestScenarioCreator` Tesla context in `tests/common`). Generic element-type conversion and
//! the array bounds-vs-conversion order are gaps.
#![allow(non_snake_case)]

mod common;

use common::{T, i, place_of_birth, st, t};
use ultrafast_expression::{JavaType, SpelMessage, Value};

fn set_value_and_expect_error(
    t: &T,
    expr: &str,
    value: Value,
    msg: SpelMessage,
    pos: Option<i32>,
    inserts: &[ultrafast_expression::Insert],
) {
    let e = t.parser.parse_expression(expr).unwrap();
    let err = e.set_value(&t.context, value).expect_err(expr);
    assert!(err.is_evaluation_exception(), "{expr}: {err}");
    assert_eq!(err.message_code(), Some(msg), "{expr}: {err}");
    if let Some(p) = pos {
        assert_eq!(err.position(), p, "position {expr}");
    }
    if !inserts.is_empty() {
        assert_eq!(err.inserts(), inserts, "inserts {expr}");
    }
}

/// Spring: `setValue(expression, value)` — writable, then reads back the same value.
fn set_value(t: &T, expr: &str, value: Value) {
    let e = t.parser.parse_expression(expr).unwrap();
    assert!(
        e.is_writable(&t.context).unwrap(),
        "{expr} should be writable"
    );
    e.set_value(&t.context, value.clone())
        .unwrap_or_else(|x| panic!("{expr}: {x}"));
    let ty = value.java_class().unwrap();
    let got = e
        .get_value_as(&t.context, &ty)
        .unwrap_or_else(|x| panic!("{expr}: {x}"));
    assert_eq!(got, value, "{expr}");
}

/// Spring: `setValue(expression, value, expectedValue)` — conversion during the write.
fn set_value_conv(t: &T, expr: &str, value: Value, expected: Value) {
    let e = t.parser.parse_expression(expr).unwrap();
    assert!(
        e.is_writable(&t.context).unwrap(),
        "{expr} should be writable"
    );
    e.set_value(&t.context, value)
        .unwrap_or_else(|x| panic!("{expr}: {x}"));
    assert_eq!(e.get_value_in(&t.context).unwrap(), expected, "{expr}");
}

const PRIMITIVE_SLOTS: [&str; 8] = [
    "arrayContainer.booleans[1]",
    "arrayContainer.chars[1]",
    "arrayContainer.shorts[1]",
    "arrayContainer.bytes[1]",
    "arrayContainer.ints[1]",
    "arrayContainer.longs[1]",
    "arrayContainer.floats[1]",
    "arrayContainer.doubles[1]",
];

/// `(slot, primitive, element value)` for the `setArrayElementToPrimitiveFromSingleElement*`
/// tests.
fn single_element_cases() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (PRIMITIVE_SLOTS[0], "boolean", Value::Bool(false)),
        (PRIMITIVE_SLOTS[1], "char", Value::Char('a')),
        (PRIMITIVE_SLOTS[2], "short", Value::Short(3)),
        (PRIMITIVE_SLOTS[3], "byte", Value::Byte(3)),
        (PRIMITIVE_SLOTS[4], "int", Value::Int(42)),
        (PRIMITIVE_SLOTS[5], "long", Value::Long(42)),
        (PRIMITIVE_SLOTS[6], "float", Value::Float(42.0)),
        (PRIMITIVE_SLOTS[7], "double", Value::Double(42.0)),
    ]
}

#[test]
fn set_value_tests__assignment_operator() {
    let t = t();
    let e = t.parser.parse_expression("publicName='Andy'").unwrap();
    assert!(!e.is_writable(&t.context).unwrap());
    assert_eq!(e.get_value_in(&t.context).unwrap(), Value::from("Andy"));
}

#[test]
fn set_value_tests__set_value_fails_when_left_operand_is_not_assignable() {
    set_value_and_expect_error(
        &t(),
        "3=4",
        Value::from("enigma"),
        SpelMessage::SETVALUE_NOT_SUPPORTED,
        Some(1),
        &[st("org.springframework.expression.spel.ast.Assign")],
    );
}

#[test]
fn set_value_tests__set_value_fails_when_left_operand_cannot_be_indexed() {
    set_value_and_expect_error(
        &t(),
        "'hello'[3]",
        Value::Char('p'),
        SpelMessage::INDEXING_NOT_SUPPORTED_FOR_TYPE,
        Some(7),
        &[st("java.lang.String")],
    );
}

#[test]
fn set_value_tests__set_list_element_fails_when_index_is_out_of_bounds() {
    set_value_and_expect_error(
        &t(),
        "placesLivedList[23]",
        Value::from("Wien"),
        SpelMessage::COLLECTION_INDEX_OUT_OF_BOUNDS,
        Some(15),
        &[i(1), i(23)],
    );
}

#[test]
fn set_value_tests__set_property() {
    set_value(&t(), "wonNobelPrize", Value::Bool(true));
}

#[test]
fn set_value_tests__set_property_with_type_conversion() {
    set_value_conv(&t(), "publicBoolean", Value::from("yes"), Value::Bool(true));
}

#[test]
fn set_value_tests__set_property_with_type_conversion_via_setter_method() {
    set_value_conv(&t(), "SomeProperty", Value::from("true"), Value::Bool(true));
}

#[test]
fn set_value_tests__set_nested_property() {
    set_value(&t(), "placeOfBirth.city", Value::from("Wien"));
}

#[test]
fn set_value_tests__set_array_element() {
    set_value(&t(), "inventions[0]", Value::from("Just the telephone"));
}

#[test]
fn set_value_tests__set_nested_property_in_array_element() {
    set_value(&t(), "placesLived[0].city", Value::from("Wien"));
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_wrapper() {
    let t = t();
    for (e, v) in [
        (PRIMITIVE_SLOTS[0], Value::Bool(false)),
        (PRIMITIVE_SLOTS[1], Value::Char('\u{3}')),
        (PRIMITIVE_SLOTS[2], Value::Short(3)),
        (PRIMITIVE_SLOTS[3], Value::Byte(3)),
        (PRIMITIVE_SLOTS[4], Value::Int(3)),
        (PRIMITIVE_SLOTS[5], Value::Long(3)),
        (PRIMITIVE_SLOTS[6], Value::Float(3.0)),
        (PRIMITIVE_SLOTS[7], Value::Double(3.4)),
    ] {
        set_value(&t, e, v);
    }
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_single_element_primitive_array() {
    let t = t();
    for (e, p, v) in single_element_cases() {
        let arr = Value::array(JavaType::primitive(p), vec![v.clone()]);
        set_value_conv(&t, e, arr, v);
    }
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_single_element_wrapper_array() {
    let t = t();
    for (e, p, v) in single_element_cases() {
        let arr = Value::array(JavaType::primitive(p).boxed(), vec![v.clone()]);
        set_value_conv(&t, e, arr, v);
    }
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_single_element_wrapper_list() {
    let t = t();
    for (e, _, v) in single_element_cases() {
        set_value_conv(&t, e, Value::list(vec![v.clone()]), v);
    }
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_string_fails_with_type_conversion_error() {
    let t = t();
    for e in PRIMITIVE_SLOTS {
        set_value_and_expect_error(
            &t,
            e,
            Value::from("enigma"),
            SpelMessage::TYPE_CONVERSION_ERROR,
            None,
            &[],
        );
    }
}

#[test]
fn set_value_tests__set_array_element_to_primitive_from_empty_collection_fails_with_type_conversion_error()
 {
    let t = t();
    for e in PRIMITIVE_SLOTS {
        set_value_and_expect_error(
            &t,
            e,
            Value::list(vec![]),
            SpelMessage::TYPE_CONVERSION_ERROR,
            None,
            &[],
        );
    }
}

#[test]
fn set_value_tests__set_list_element() {
    let t = t();
    let e = t.parser.parse_expression("placesLivedList[0]").unwrap();
    assert!(e.is_writable(&t.context).unwrap());
    let wien = place_of_birth("Wien");
    e.set_value(&t.context, wien.clone()).unwrap();
    let got = e.get_value_in(&t.context).unwrap();
    match (&got, &wien) {
        (Value::Object(a), Value::Object(b)) => assert!(
            std::sync::Arc::ptr_eq(a, b),
            "placesLivedList[0] should be the PlaceOfBirth that was set"
        ),
        _ => panic!("expected a PlaceOfBirth, got {got:?}"),
    }
}

#[test]
fn set_value_tests__set_nested_property_in_list_element() {
    set_value(&t(), "placesLivedList[0].city", Value::from("Wien"));
}

#[test]
fn set_value_tests__set_map_element() {
    set_value(&t(), "testMap['montag']", Value::from("lundi"));
}

#[test]
fn set_value_tests__is_writable_for_invalid_expressions() {
    let t = t();
    let w = |e: &str| {
        t.parser
            .parse_expression(e)
            .unwrap()
            .is_writable(&t.context)
    };
    assert!(
        !w("arrayContainer.wibble").unwrap(),
        "should not be writable"
    );
    let err = w("arrayContainer.wibble.foo").expect_err("wibble.foo");
    assert!(err.is_evaluation_exception(), "{err}");
    assert!(w("#madeup1").unwrap(), "should be writable");
    assert!(!w("#madeup2.bar").unwrap(), "should not be writable");
    let err = w("arrayContainer.wibble[99]").expect_err("wibble[99]");
    assert!(err.is_evaluation_exception(), "{err}");
    let err = w("arrayContainer.ints['abc']").expect_err("ints['abc']");
    assert!(err.is_evaluation_exception(), "{err}");
}
