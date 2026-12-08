//! Ported from `org.springframework.expression.spel.MapAccessTests`.
#![allow(non_snake_case)]

mod common;

use std::sync::Arc;

use common::{Bean, Exp, s, t};
use ultrafast_expression::{
    EvaluationContext, MapAccessor, PropertyAccessor, SpelExpressionParser, SpelMessage,
    SpelResult, Value, convert::types,
};

const STRING: &str = "java.lang.String";

#[test]
fn map_access_tests__direct_map_access() {
    t().evaluate("testMap.get('monday')", s("montag"), STRING);
}

#[test]
fn map_access_tests__map_access_through_indexer() {
    t().evaluate("testMap['monday']", s("montag"), STRING);
}

#[test]
fn map_access_tests__map_access_through_indexer_for_nonexistent_key() {
    t().evaluate("testMap['bogus']", Exp::Null, STRING);
}

#[test]
fn map_access_tests__variable_map_access() {
    let ctx = common::test_context();
    ctx.set_variable("day", "saturday");
    let v = SpelExpressionParser::new()
        .parse_expression("testMap[#day]")
        .unwrap()
        .get_value_as(&ctx, &types::string())
        .unwrap();
    assert_eq!(v, Value::from("samstag"));
}

#[test]
fn map_access_tests__map_access_on_root() {
    let map = Value::map(vec![(Value::from("key"), Value::from("value"))]);
    let v = SpelExpressionParser::new()
        .parse_expression("#root['key']")
        .unwrap()
        .get_value_with_root(map)
        .unwrap();
    assert_eq!(v, Value::from("value"));
}

/// Spring's `MapAccessTests$TestBean(properties, nestedBean)` record.
fn test_bean(properties: Value, nested: Value) -> Value {
    Bean::new("org.springframework.expression.spel.MapAccessTests$TestBean")
        .field("properties", properties)
        .field("nestedBean", nested)
        .into_value()
}

#[test]
fn map_access_tests__map_access_on_property() {
    let properties = Value::map(vec![(Value::from("key"), Value::from("value"))]);
    let bean = test_bean(Value::Null, test_bean(properties, Value::Null));
    let v = SpelExpressionParser::new()
        .parse_expression("nestedBean.properties['key']")
        .unwrap()
        .get_value_with_root(bean)
        .unwrap();
    assert_eq!(v, Value::from("value"));
}

#[test]
fn map_access_tests__map_accessor() {
    let ctx = common::test_context();
    ctx.add_property_accessor(Arc::new(MapAccessor));
    let p = SpelExpressionParser::new();
    let v = p
        .parse_expression("testMap.monday")
        .unwrap()
        .get_value_as(&ctx, &types::string())
        .unwrap();
    assert_eq!(v, Value::from("montag"));
    let err = p
        .parse_expression("testMap.bogus")
        .unwrap()
        .get_value_as(&ctx, &types::string())
        .expect_err("testMap.bogus");
    assert!(err.is_evaluation_exception(), "{err}");
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE)
    );
}

/// Spring's `MapAccessTests$NullAwareMapAccessor`: reads any map, `null` for missing keys.
struct NullAwareMapAccessor;

impl PropertyAccessor for NullAwareMapAccessor {
    fn can_read(&self, _: &EvaluationContext, target: &Value, _: &str) -> bool {
        matches!(target, Value::Map(_))
    }
    fn read(&self, _: &EvaluationContext, target: &Value, name: &str) -> SpelResult<Value> {
        match target {
            Value::Map(m) => Ok(m.get(&Value::from(name)).unwrap_or_default()),
            _ => Ok(Value::Null),
        }
    }
}

#[test]
fn map_access_tests__null_aware_map_accessor() {
    let ctx = common::test_context();
    ctx.add_property_accessor(Arc::new(NullAwareMapAccessor));
    let p = SpelExpressionParser::new();
    let get = |e: &str| {
        p.parse_expression(e)
            .unwrap()
            .get_value_as(&ctx, &types::string())
            .unwrap_or_else(|x| panic!("{e}: {x}"))
    };
    assert_eq!(get("testMap.monday"), Value::from("montag"));
    assert!(get("testMap.bogus").is_null());
}
