//! Ported from `org.springframework.expression.spel.OptionalNullSafetyTests$LegacyOptionalTests`.
//!
//! `java.util.Optional` is modelled as a fixture object exposing `present`, `empty` and
//! `orElse(..)`. The `NullSafeTests` / `ElvisTests` (SpEL unwrapping `Optional` for `?.` and
//! `?:`) are listed in `docs/compat/gaps-spring-expression.md`.
#![allow(non_snake_case)]

mod common;

use common::Bean;
use ultrafast_expression::{
    EvaluationContext, ExpressionException, SpelExpressionParser, SpelMessage, Value,
    convert::types,
};

const JEDI: &str = "org.springframework.expression.spel.OptionalNullSafetyTests$Jedi";

fn jedi(name: &str) -> Value {
    Bean::new(JEDI)
        .field("name", name)
        .methods(|b, m, args| match (m, args) {
            ("salutation", [s]) => Some(Ok(Value::from(format!(
                "{} {}",
                s.to_java_string(),
                b.get("name").to_java_string()
            )))),
            _ => None,
        })
        .into_value()
}

/// `java.util.Optional` with its JavaBean-style accessors and `orElse`.
fn optional(value: Option<Value>) -> Value {
    let present = value.is_some();
    let inner = value.unwrap_or_default();
    Bean::new("java.util.Optional")
        .field("present", present)
        .field("empty", !present)
        .methods(move |_, m, args| match (m, args) {
            ("orElse", [other]) => Some(Ok(if present {
                inner.clone()
            } else {
                other.clone()
            })),
            _ => None,
        })
        .into_value()
}

/// Spring's `OptionalNullSafetyTests$Service`.
fn service() -> Value {
    Bean::new("org.springframework.expression.spel.OptionalNullSafetyTests$Service")
        .methods(|_, m, args| match (m, args) {
            ("findJediByName", [n]) => Some(Ok(match n.as_str() {
                None => Value::Null,
                Some("") => optional(None),
                Some(name) => optional(Some(jedi(name))),
            })),
            ("findFruitsByColor", [c]) => Some(Ok(match c.as_str() {
                None => Value::Null,
                Some("") => optional(None),
                Some(_) => optional(Some(Value::list(
                    ["banana", "lemon", "mango", "pineapple"]
                        .into_iter()
                        .map(Value::from)
                        .collect(),
                ))),
            })),
            _ => None,
        })
        .into_value()
}

fn context() -> EvaluationContext {
    let ctx = EvaluationContext::standard();
    ctx.set_variable("service", service());
    ctx
}

fn try_value(e: &str) -> Result<Value, ExpressionException> {
    let ctx = context();
    SpelExpressionParser::new()
        .parse_expression(e)
        .and_then(|x| x.get_value_in(&ctx))
}

fn value(e: &str) -> Value {
    try_value(e).unwrap_or_else(|x| panic!("{e}: {x}"))
}

fn boolean(e: &str) -> Value {
    let ctx = context();
    let expr = SpelExpressionParser::new().parse_expression(e).unwrap();
    let first = expr.get_value_as(&ctx, &types::boolean()).unwrap();
    // Invoke multiple times to ensure there are no caching issues.
    assert_eq!(expr.get_value_as(&ctx, &types::boolean()).unwrap(), first);
    first
}

fn assert_jedi(v: &Value, name: &str) {
    match v {
        Value::Object(o) => {
            assert_eq!(o.type_name(), JEDI);
            assert_eq!(o.read_property("name"), Some(Value::from(name)));
        }
        other => panic!("expected Jedi({name}), got {other:?}"),
    }
}

fn assert_property_not_readable(e: &str) {
    let err = try_value(e).expect_err(e);
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE)
    );
    assert!(
        err.to_string().contains(
            "Property or field 'name' cannot be found on object of type 'java.util.Optional'"
        ),
        "{err}"
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_property_on_null_optional() {
    let err = try_value("#service.findJediByName(null).empty").expect_err("null.empty");
    assert!(err.is_evaluation_exception());
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE_ON_NULL)
    );
    assert!(
        err.to_string()
            .contains("Property or field 'empty' cannot be found on null"),
        "{err}"
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_property_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findJediByName(null)?.empty").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__invoke_method_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findJediByName(null)?.salutation('Master')").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_index_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findFruitsByColor(null)?.[1]").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__projection_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findFruitsByColor(null)?.![#this.length]").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__select_all_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findFruitsByColor(null)?.?[#this.length > 5]").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__select_first_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findFruitsByColor(null)?.^[#this.length > 5]").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__select_last_on_null_optional_via_null_safe_operator()
 {
    assert!(value("#service.findFruitsByColor(null)?.$[#this.length > 5]").is_null());
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__elvis_operator_on_null_optional() {
    assert_eq!(
        value("#service.findJediByName(null) ?: 'unknown'"),
        Value::from("unknown")
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_nonexistent_property_on_empty_optional()
 {
    assert_property_not_readable("#service.findJediByName('').name");
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_nonexistent_property_on_non_empty_optional()
 {
    assert_property_not_readable("#service.findJediByName('Yoda').name");
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_optional_property_on_empty_optional() {
    assert_eq!(
        boolean("#service.findJediByName('').present"),
        Value::Bool(false)
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_optional_property_on_empty_optional_via_null_safe_operator()
 {
    assert_eq!(
        boolean("#service.findJediByName('')?.present"),
        Value::Bool(false)
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_optional_property_on_non_empty_optional()
 {
    assert_eq!(
        boolean("#service.findJediByName('Yoda').present"),
        Value::Bool(true)
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__access_optional_property_on_non_empty_optional_via_null_safe_operator()
 {
    assert_eq!(
        boolean("#service.findJediByName('Yoda')?.present"),
        Value::Bool(true)
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__invoke_optional_method_on_empty_optional() {
    assert_eq!(
        value("#service.findJediByName('').orElse('Luke')"),
        Value::from("Luke")
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__invoke_optional_method_on_empty_optional_via_null_safe_operator()
 {
    for _ in 0..2 {
        assert_eq!(
            value("#service.findJediByName('')?.orElse('Luke')"),
            Value::from("Luke")
        );
    }
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__invoke_optional_method_on_non_empty_optional()
{
    assert_jedi(
        &value("#service.findJediByName('Yoda').orElse('Luke')"),
        "Yoda",
    );
}

#[test]
fn optional_null_safety_tests__legacy_optional_tests__invoke_optional_method_on_non_empty_optional_via_null_safe_operator()
 {
    for _ in 0..2 {
        assert_jedi(
            &value("#service.findJediByName('Yoda')?.orElse('Luke')"),
            "Yoda",
        );
    }
}
