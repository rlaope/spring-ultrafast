//! ultrafast-only tests (no direct Spring counterpart): the `@beanName` adapter over
//! `ultrafast_context::ApplicationContext`, JSON roots, and parse-time constant folding.

use std::sync::Arc;

use ultrafast_context::ApplicationContext;
use ultrafast_expression::{
    BeanFactoryResolver, EvaluationContext, SpelExpressionParser, SpelMessage, Value,
};

struct Greeter {
    greeting: String,
}

fn eval(
    ctx: &EvaluationContext,
    e: &str,
) -> Result<Value, ultrafast_expression::ExpressionException> {
    SpelExpressionParser::new()
        .parse_expression(e)
        .unwrap()
        .get_value_in(ctx)
}

#[test]
fn bean_reference_resolves_through_application_context() {
    let app = ApplicationContext::builder()
        .register_singleton(
            "greeter",
            Arc::new(Greeter {
                greeting: "hello".into(),
            }),
        )
        .refresh()
        .unwrap();
    let ctx = EvaluationContext::standard();
    BeanFactoryResolver::new(app)
        .expose::<Greeter, _>(|g| Value::from(g.greeting.clone()))
        .install(&ctx);
    assert_eq!(
        eval(&ctx, "@greeter + ' world'").unwrap(),
        Value::from("hello world")
    );
    let err = eval(&ctx, "@missing").unwrap_err();
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::EXCEPTION_DURING_BEAN_RESOLUTION)
    );
}

#[test]
fn bean_reference_without_resolver_fails() {
    let err = eval(&EvaluationContext::standard(), "@foo").unwrap_err();
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::NO_BEAN_RESOLVER_REGISTERED)
    );
}

#[test]
fn json_root_object_supports_property_and_index_access() {
    let json: serde_json::Value =
        serde_json::from_str(r#"{"name":"Tesla","inventions":["coil","motor"],"age":86}"#).unwrap();
    let ctx = EvaluationContext::with_root(Value::from(json));
    assert_eq!(eval(&ctx, "['name']").unwrap(), Value::from("Tesla"));
    assert_eq!(
        eval(&ctx, "['inventions'][1]").unwrap(),
        Value::from("motor")
    );
    assert_eq!(eval(&ctx, "['age'] > 80").unwrap(), Value::Bool(true));
}

#[test]
fn literal_only_expressions_are_constant_folded() {
    let p = SpelExpressionParser::new();
    for e in [
        "1 + 2 * 3",
        "'a' + 'b'",
        "true and !false",
        "3 > 2 ? 'yes' : 'no'",
    ] {
        assert!(p.parse_raw(e).unwrap().is_constant_folded(), "{e}");
    }
    for e in ["#x + 1", "name", "T(Math).abs(-1)", "{1,2}", "1 / 0"] {
        assert!(!p.parse_raw(e).unwrap().is_constant_folded(), "{e}");
    }
    assert_eq!(
        p.parse_raw("1 + 2 * 3").unwrap().get_value().unwrap(),
        Value::Int(7)
    );
    // Folding failures are deferred to evaluation time (Java's ArithmeticException).
    let err = p.parse_raw("1 / 0").unwrap().get_value().unwrap_err();
    assert_eq!(err.kind(), &ultrafast_expression::ExceptionKind::Arithmetic);
}

#[test]
fn deeply_nested_input_is_rejected_without_stack_overflow() {
    let e = "(".repeat(100_000) + "1" + &")".repeat(100_000);
    let p = SpelExpressionParser::with_config(
        ultrafast_expression::ParserConfiguration::with_defaults()
            .maximum_expression_length(1_000_000),
    );
    let err = p.parse_raw(&e).unwrap_err();
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::MAX_NESTING_DEPTH_EXCEEDED)
    );
}
