//! Ported from `org.springframework.expression.spel.MethodInvocationTests` and
//! `org.springframework.expression.spel.PropertyAccessTests`. Tests needing a pluggable
//! `MethodResolver`/`MethodFilter`, typed root objects, `java.time`, Java exception
//! wrapping or `Optional` are listed in `docs/compat/gaps-spring-expression.md`.
#![allow(non_snake_case)]

mod common;

use std::sync::{Arc, Mutex};

use common::{Bean, INVENTOR, s, t, v};
use ultrafast_expression::{
    EvaluationContext, ExpressionException, PropertyAccessor, SpelExpressionParser, SpelMessage,
    SpelResult, Value, convert::types,
};

const STRING: &str = "java.lang.String";
const INTEGER: &str = "java.lang.Integer";
const BOOLEAN: &str = "java.lang.Boolean";

fn parser() -> SpelExpressionParser {
    SpelExpressionParser::new()
}

fn eval(ctx: &EvaluationContext, e: &str) -> SpelResult<Value> {
    parser()
        .parse_expression(e)
        .and_then(|x| x.get_value_in(ctx))
}

fn eval_on(ctx: &EvaluationContext, root: &Value, e: &str) -> SpelResult<Value> {
    parser()
        .parse_expression(e)
        .and_then(|x| x.get_value_in_with_root(ctx, root.clone()))
}

fn code_of(r: SpelResult<Value>, e: &str) -> Option<SpelMessage> {
    let err = r.expect_err(e);
    assert!(err.is_evaluation_exception(), "{e}: {err}");
    err.message_code()
}

// ---------------------------------------------------------------- MethodInvocationTests

#[test]
fn method_invocation_tests__string_class() {
    let t = t();
    t.evaluate(
        "new java.lang.String('hello').charAt(2)",
        v(Value::Char('l')),
        "java.lang.Character",
    );
    t.evaluate(
        "new java.lang.String('hello').charAt(2).equals('l'.charAt(0))",
        v(true),
        BOOLEAN,
    );
    t.evaluate("'HELLO'.toLowerCase()", s("hello"), STRING);
    t.evaluate("'   abcba '.trim()", s("abcba"), STRING);
}

#[test]
fn method_invocation_tests__non_existent_methods() {
    t().evaluate_and_check_error("name.madeup()", SpelMessage::METHOD_NOT_FOUND, Some(5), &[]);
}

#[test]
fn method_invocation_tests__widening() {
    let t = t();
    t.evaluate("new Double(3.0d).compareTo(8)", v(-1), INTEGER);
    t.evaluate("new Double(3.0d).compareTo(3)", v(0), INTEGER);
    t.evaluate("new Double(3.0d).compareTo(2)", v(1), INTEGER);
}

#[test]
fn method_invocation_tests__argument_conversion() {
    let t = t();
    t.evaluate(
        "new String('hello 2.0 to you').startsWith(7.0d)",
        v(false),
        BOOLEAN,
    );
    t.evaluate(
        "new String('7.0 foobar').startsWith(7.0d)",
        v(true),
        BOOLEAN,
    );
}

#[test]
fn method_invocation_tests__invocation_on_null_context_object() {
    t().evaluate_and_check_error(
        "null.toString()",
        SpelMessage::METHOD_CALL_ON_NULL_OBJECT_NOT_ALLOWED,
        None,
        &[],
    );
}

#[test]
fn method_invocation_tests__method_of_java_lang_class() {
    let ctx = EvaluationContext::with_root(Value::Type(types::string()));
    assert_eq!(eval(&ctx, "getName()").unwrap(), Value::from(STRING));
}

#[test]
fn method_invocation_tests__method_of_java_lang_object() {
    let ctx = EvaluationContext::with_root(42);
    assert_eq!(eval(&ctx, "toString()").unwrap(), Value::from("42"));
}

#[test]
fn method_invocation_tests__method_of_java_lang_object_declared_in_non_public_type() {
    let list = Value::List(ultrafast_expression::List::new(
        ultrafast_expression::ListKind::Unmodifiable,
        vec![Value::from("foo"), Value::from("bar")],
    ));
    let ctx = EvaluationContext::with_root(list.clone());
    assert_eq!(
        eval(&ctx, "toString()").unwrap(),
        Value::from(list.to_java_string())
    );
    assert_eq!(list.to_java_string(), "[foo, bar]");
}

// ---------------------------------------------------------------- PropertyAccessTests

#[test]
fn property_access_tests__simple_access01() {
    t().evaluate("name", s("Nikola Tesla"), STRING);
}

#[test]
fn property_access_tests__simple_access02() {
    t().evaluate("placeOfBirth.city", s("Smiljan"), STRING);
}

#[test]
fn property_access_tests__simple_access03() {
    t().evaluate("stringArrayOfThreeItems.length", s("3"), INTEGER);
}

#[test]
fn property_access_tests__non_existent_properties_and_methods() {
    let t = t();
    t.evaluate_and_check_error(
        "madeup",
        SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE,
        Some(0),
        &[],
    );
    t.evaluate_and_check_error(
        "name.foobar",
        SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE,
        Some(5),
        &[],
    );
}

#[test]
fn property_access_tests__accessing_on_null_object() {
    let e = parser().parse_expression("madeup").unwrap();
    let ctx = EvaluationContext::with_root(Value::Null);
    let err = e.get_value_in(&ctx).expect_err("null.madeup");
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE_ON_NULL)
    );
    assert!(!e.is_writable(&ctx).unwrap());
    let err = e.set_value(&ctx, "abc").expect_err("set null.madeup");
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_WRITABLE_ON_NULL)
    );
}

/// Spring's `PropertyAccessTests$StringyPropertyAccessor` (`flibbles` on Strings, int only).
struct StringyPropertyAccessor {
    flibbles: Mutex<i32>,
}

impl PropertyAccessor for StringyPropertyAccessor {
    fn can_read(&self, _: &EvaluationContext, target: &Value, name: &str) -> bool {
        matches!(target, Value::Str(_)) && name == "flibbles"
    }
    fn read(&self, _: &EvaluationContext, _: &Value, _: &str) -> SpelResult<Value> {
        Ok(Value::Int(*self.flibbles.lock().unwrap()))
    }
    fn can_write(&self, _: &EvaluationContext, target: &Value, name: &str) -> bool {
        matches!(target, Value::Str(_)) && name == "flibbles"
    }
    fn write(&self, _: &EvaluationContext, _: &Value, _: &str, v: Value) -> SpelResult<()> {
        match v {
            Value::Int(i) => {
                *self.flibbles.lock().unwrap() = i;
                Ok(())
            }
            other => Err(ExpressionException::new(format!(
                "Cannot set flibbles to an object of type '{}'",
                other.class_name()
            ))),
        }
    }
}

#[test]
fn property_access_tests__adding_specific_property_accessor() {
    let ctx = EvaluationContext::standard();
    ctx.add_property_accessor(Arc::new(StringyPropertyAccessor {
        flibbles: Mutex::new(7),
    }));
    let p = parser();
    let e = p.parse_raw("new String('hello').flibbles").unwrap();
    assert_eq!(
        e.get_value_as(&ctx, &types::integer()).unwrap(),
        Value::Int(7)
    );
    e.set_value(&ctx, 99).unwrap();
    assert_eq!(
        e.get_value_as(&ctx, &types::integer()).unwrap(),
        Value::Int(99)
    );
    assert!(e.set_value(&ctx, "not allowed").is_err());
}

/// Spring's `PropertyAccessTests$ConfigurablePropertyAccessor` (a fixed name → value map).
struct ConfigurablePropertyAccessor(&'static str, &'static str);

impl PropertyAccessor for ConfigurablePropertyAccessor {
    fn can_read(&self, _: &EvaluationContext, _: &Value, name: &str) -> bool {
        name == self.0
    }
    fn read(&self, _: &EvaluationContext, _: &Value, _: &str) -> SpelResult<Value> {
        Ok(Value::from(self.1))
    }
}

#[test]
fn property_access_tests__should_always_use_property_accessor_from_evaluation_context() {
    let e = parser().parse_expression("name").unwrap();
    let ctx = EvaluationContext::standard();
    ctx.add_property_accessor(Arc::new(ConfigurablePropertyAccessor("name", "Ollie")));
    assert_eq!(e.get_value_in(&ctx).unwrap(), Value::from("Ollie"));
    let ctx = EvaluationContext::standard();
    ctx.add_property_accessor(Arc::new(ConfigurablePropertyAccessor("name", "Jens")));
    assert_eq!(e.get_value_in(&ctx).unwrap(), Value::from("Jens"));
}

#[test]
fn property_access_tests__accessing_property_of_java_lang_class() {
    let ctx = EvaluationContext::with_root(Value::Type(types::string()));
    assert_eq!(eval(&ctx, "name").unwrap(), Value::from(STRING));
}

#[test]
fn property_access_tests__standard_get_class_access() {
    assert_eq!(
        parser()
            .parse_expression("'a'.class.name")
            .unwrap()
            .get_value()
            .unwrap(),
        Value::from(STRING)
    );
}

/// `testresources.Person` (`name` read/write).
fn person(name: &str) -> Value {
    Bean::new("org.springframework.expression.spel.testresources.Person")
        .field("name", name)
        .writable("name", Some(types::string()))
        .into_value()
}

fn set_name(p: &Value, name: &str) {
    match p {
        Value::Object(o) => o.write_property("name", Value::from(name)).unwrap(),
        _ => unreachable!(),
    }
}

fn name_of(p: &Value) -> Value {
    match p {
        Value::Object(o) => o.read_property("name").unwrap(),
        _ => unreachable!(),
    }
}

#[test]
fn property_access_tests__property_read_only() {
    let ctx = EvaluationContext::simple_read_only();
    let target = person("p1");
    assert_eq!(eval_on(&ctx, &target, "name").unwrap(), Value::from("p1"));
    set_name(&target, "p2");
    assert_eq!(eval_on(&ctx, &target, "name").unwrap(), Value::from("p2"));
    assert_eq!(
        code_of(eval_on(&ctx, &target, "nonexistent"), "nonexistent"),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE)
    );
    assert_eq!(
        code_of(eval_on(&ctx, &target, "invalid"), "invalid"),
        Some(SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE)
    );
    assert_eq!(
        code_of(eval_on(&ctx, &target, "name='p3'"), "name='p3'"),
        Some(SpelMessage::NOT_ASSIGNABLE)
    );
    assert_eq!(
        code_of(eval_on(&ctx, &target, "['name']='p4'"), "['name']='p4'"),
        Some(SpelMessage::NOT_ASSIGNABLE)
    );
}

#[test]
fn property_access_tests__property_read_only_with_record_style() {
    let ctx = EvaluationContext::simple_read_only();
    let record = |n: &str| {
        Bean::new("org.springframework.expression.spel.testresources.RecordPerson")
            .field("name", n)
            .into_value()
    };
    let (t1, t2) = (record("p1"), record("p2"));
    assert_eq!(eval_on(&ctx, &t1, "name").unwrap(), Value::from("p1"));
    assert_eq!(eval_on(&ctx, &t2, "name").unwrap(), Value::from("p2"));
    assert_eq!(
        code_of(eval_on(&ctx, &t2, "name='p3'"), "name='p3'"),
        Some(SpelMessage::NOT_ASSIGNABLE)
    );
}

#[test]
fn property_access_tests__property_read_write() {
    let ctx = EvaluationContext::simple_read_write();
    let target = person("p1");
    assert_eq!(eval_on(&ctx, &target, "name").unwrap(), Value::from("p1"));
    set_name(&target, "p2");
    assert_eq!(eval_on(&ctx, &target, "name").unwrap(), Value::from("p2"));
    eval_on(&ctx, &target, "name='p3'").unwrap();
    assert_eq!(name_of(&target), Value::from("p3"));
    ctx.set_root_object(target.clone());
    parser()
        .parse_expression("name")
        .unwrap()
        .set_value(&ctx, "p4")
        .unwrap();
    assert_eq!(name_of(&target), Value::from("p4"));
    assert_eq!(eval_on(&ctx, &target, "name").unwrap(), Value::from("p4"));
}

#[test]
fn property_access_tests__property_read_write_with_root_object() {
    let root = person("p1");
    let ctx = EvaluationContext::simple_read_write();
    ctx.set_root_object(root.clone());
    match (ctx.root_object(), &root) {
        (Value::Object(a), Value::Object(b)) => assert!(Arc::ptr_eq(&a, b)),
        _ => panic!("root object"),
    }
    assert_eq!(eval(&ctx, "name").unwrap(), Value::from("p1"));
    set_name(&root, "p2");
    assert_eq!(eval(&ctx, "name").unwrap(), Value::from("p2"));
    eval_on(&ctx, &root, "name='p3'").unwrap();
    assert_eq!(name_of(&root), Value::from("p3"));
    assert_eq!(eval(&ctx, "name").unwrap(), Value::from("p3"));
    parser()
        .parse_expression("name")
        .unwrap()
        .set_value(&ctx, "p4")
        .unwrap();
    assert_eq!(name_of(&root), Value::from("p4"));
    assert_eq!(eval(&ctx, "name").unwrap(), Value::from("p4"));
}

#[test]
fn property_access_tests__property_access_without_method_resolver() {
    let ctx = EvaluationContext::simple_read_only().without_method_invocation();
    let target = person("p1");
    assert!(code_of(eval_on(&ctx, &target, "name.substring(1)"), "substring").is_some());
}

#[test]
fn property_access_tests__property_access_with_instance_method_resolver() {
    let ctx = EvaluationContext::simple_read_only();
    let target = person("p1");
    assert_eq!(
        eval_on(&ctx, &target, "name.substring(1)").unwrap(),
        Value::from("1")
    );
}

#[test]
fn property_access_tests__property_access_with_array_index_out_of_bounds() {
    let ctx = EvaluationContext::simple_read_only();
    let inventor = Bean::new(INVENTOR)
        .field(
            "stringArrayOfThreeItems",
            Value::array(types::string(), vec!["1".into(), "2".into(), "3".into()]),
        )
        .into_value();
    assert_eq!(
        code_of(
            eval_on(&ctx, &inventor, "stringArrayOfThreeItems[3]"),
            "[3]"
        ),
        Some(SpelMessage::ARRAY_INDEX_OUT_OF_BOUNDS)
    );
}

#[test]
fn method_invocation_tests__simple_access() {
    // Inventor#getPlaceOfBirth() / PlaceOfBirth#getCity() as explicit getters.
    let pob = Bean::new(common::PLACE_OF_BIRTH)
        .field("city", "Smiljan")
        .methods(|b, m, a| match (m, a) {
            ("getCity", []) => Some(Ok(b.get("city"))),
            _ => None,
        })
        .into_value();
    let root = Bean::new(INVENTOR)
        .field("placeOfBirth", pob)
        .methods(|b, m, a| match (m, a) {
            ("getPlaceOfBirth", []) => Some(Ok(b.get("placeOfBirth"))),
            _ => None,
        })
        .into_value();
    let ctx = EvaluationContext::with_root(root);
    let r = eval(&ctx, "getPlaceOfBirth().getCity()").unwrap();
    assert_eq!(r, Value::from("Smiljan"));
    assert_eq!(r.class_name(), STRING);
}
