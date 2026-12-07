//! Ported from `org.springframework.expression.spel.TemplateExpressionParsingTests` and
//! `org.springframework.expression.spel.LiteralExpressionTests`.
#![allow(non_snake_case)]

mod common;

use common::{Bean, test_context};
use ultrafast_expression::{
    EvaluationContext, Expression, LiteralExpression, ParserContext, SpelExpressionParser, Value,
    convert::types,
};

fn dollar() -> ParserContext {
    ParserContext::template("${", "}")
}

fn parse(e: &str) -> Expression {
    SpelExpressionParser::new()
        .parse_template(e, &dollar())
        .unwrap()
}

fn parse_err(e: &str) -> String {
    let err = SpelExpressionParser::new()
        .parse_template(e, &dollar())
        .unwrap_err();
    assert!(err.is_parse_exception(), "{e}: {err}");
    err.simple_message().to_string()
}

fn string_in_test_context(e: &Expression) -> String {
    e.get_value_as(&test_context(), &types::string())
        .unwrap()
        .to_java_string()
}

#[test]
fn template_expression_parsing_tests__null_template_expression_is_rejected() {
    // Rust strings cannot be null; the closest equivalent is a blank raw expression, which
    // the non-template path rejects with Spring's message for blank input.
    let err = SpelExpressionParser::new()
        .parse_expression("")
        .unwrap_err();
    assert_eq!(
        err.simple_message(),
        "'expressionString' must not be null or blank"
    );
}

#[test]
fn template_expression_parsing_tests__parsing_simple_template_expression01() {
    assert_eq!(
        parse("hello ${'world'}")
            .get_value()
            .unwrap()
            .to_java_string(),
        "hello world"
    );
}

#[test]
fn template_expression_parsing_tests__parsing_simple_template_expression02() {
    assert_eq!(
        parse("hello ${'to'} you")
            .get_value()
            .unwrap()
            .to_java_string(),
        "hello to you"
    );
}

#[test]
fn template_expression_parsing_tests__parsing_simple_template_expression03() {
    let e = parse("The quick ${'brown'} fox jumped over the ${'lazy'} dog");
    assert_eq!(
        e.get_value().unwrap().to_java_string(),
        "The quick brown fox jumped over the lazy dog"
    );
}

#[test]
fn template_expression_parsing_tests__parsing_simple_template_expression04() {
    assert_eq!(
        parse("${'hello'} world")
            .get_value()
            .unwrap()
            .to_java_string(),
        "hello world"
    );
    assert_eq!(parse("").get_value().unwrap().to_java_string(), "");
    assert_eq!(parse("abc").get_value().unwrap().to_java_string(), "abc");
    assert_eq!(
        parse("abc")
            .get_value_with_root(Value::Null)
            .unwrap()
            .to_java_string(),
        "abc"
    );
}

#[test]
fn template_expression_parsing_tests__composite_string_expression() {
    let ex = parse("hello ${'world'}");
    assert!(matches!(ex, Expression::Composite(_)));
    let hw = Value::from("hello world");
    let rooty = || {
        Bean::new("org.springframework.expression.spel.TemplateExpressionParsingTests$Rooty")
            .into_value()
    };
    assert_eq!(ex.get_value().unwrap(), hw);
    assert_eq!(ex.get_value_with_root(rooty()).unwrap(), hw);
    let ctx = EvaluationContext::standard();
    assert_eq!(ex.get_value_in(&ctx).unwrap(), hw);
    assert_eq!(ex.get_value_as(&ctx, &types::string()).unwrap(), hw);
    assert_eq!(ex.get_value_in_with_root(&ctx, rooty()).unwrap(), hw);
    assert_eq!(ex.expression_string(), "hello ${'world'}");
    assert!(!ex.is_writable(&ctx).unwrap());
    assert!(
        !ex.is_writable(&EvaluationContext::with_root(rooty()))
            .unwrap()
    );
    assert_eq!(ex.get_value_type(&ctx).unwrap(), Some(types::string()));
    assert!(
        ex.set_value(&ctx, Value::Null)
            .unwrap_err()
            .is_evaluation_exception()
    );
    assert!(
        ex.set_value(&EvaluationContext::with_root(rooty()), Value::Null)
            .unwrap_err()
            .is_evaluation_exception()
    );
}

#[test]
fn template_expression_parsing_tests__nested_expressions() {
    let ex = parse("hello ${listOfNumbersUpToTen.$[#this<5]} world");
    assert_eq!(string_in_test_context(&ex), "hello 4 world");

    let ex =
        parse("hello ${listOfNumbersUpToTen.$[#root.listOfNumbersUpToTen.$[#this%2==1]==3]} world");
    let Expression::Composite(cse) = &ex else {
        panic!("expected a composite expression");
    };
    assert_eq!(cse.expressions().len(), 3);
    assert_eq!(
        cse.expressions()[1].expression_string(),
        "listOfNumbersUpToTen.$[#root.listOfNumbersUpToTen.$[#this%2==1]==3]"
    );
    assert_eq!(string_in_test_context(&ex), "hello  world");

    let ex =
        parse("hello ${listOfNumbersUpToTen.$[#this<5]} ${listOfNumbersUpToTen.$[#this>5]} world");
    assert_eq!(string_in_test_context(&ex), "hello 4 10 world");

    assert_eq!(
        parse_err(
            "hello ${listOfNumbersUpToTen.$[#this<5]} ${listOfNumbersUpToTen.$[#this>5] world"
        ),
        "No ending suffix '}' for expression starting at character 41: ${listOfNumbersUpToTen.$[#this>5] world"
    );
    assert_eq!(
        parse_err(
            "hello ${listOfNumbersUpToTen.$[#root.listOfNumbersUpToTen.$[#this%2==1==3]} world"
        ),
        "Found closing '}' at position 74 but most recent opening is '[' at position 30"
    );
}

#[test]
fn template_expression_parsing_tests__clashing_with_suffixes() {
    assert_eq!(
        string_in_test_context(&parse("hello ${3+4} world")),
        "hello 7 world"
    );
    assert_eq!(
        string_in_test_context(&parse("hello ${3+4} wo${'${'}rld")),
        "hello 7 wo${rld"
    );
    assert_eq!(
        string_in_test_context(&parse("hello ${3+4} wo}rld")),
        "hello 7 wo}rld"
    );
}

#[test]
fn template_expression_parsing_tests__parsing_normal_expression_through_template_parser() {
    let e = SpelExpressionParser::new()
        .parse_expression("1+2+3")
        .unwrap();
    assert_eq!(e.get_value().unwrap(), Value::Int(6));
}

#[test]
fn template_expression_parsing_tests__error_cases() {
    let err = SpelExpressionParser::new()
        .parse_template("hello ${'world'", &dollar())
        .unwrap_err();
    assert_eq!(
        err.simple_message(),
        "No ending suffix '}' for expression starting at character 6: ${'world'"
    );
    assert_eq!(err.expression_string(), Some("hello ${'world'"));
    assert_eq!(
        parse_err("hello ${'wibble'${'world'}"),
        "No ending suffix '}' for expression starting at character 6: ${'wibble'${'world'}"
    );
    assert_eq!(
        parse_err("hello ${} world"),
        "No expression defined within delimiter '${}' at character 6"
    );
}

#[test]
fn template_expression_parsing_tests__template_parser_context() {
    let tpc = ParserContext::template("abc", "def");
    assert_eq!(tpc.expression_prefix(), "abc");
    assert_eq!(tpc.expression_suffix(), "def");
    assert!(tpc.is_template());
    let tpc = ParserContext::template_expression();
    assert_eq!(tpc.expression_prefix(), "#{");
    assert_eq!(tpc.expression_suffix(), "}");
    assert!(tpc.is_template());
}

// ------------------------------------------------------------------ LiteralExpressionTests

#[test]
fn literal_expression_tests__get_value() {
    let lit = Expression::Literal(LiteralExpression::new("somevalue"));
    let ctx = EvaluationContext::standard();
    let sv = Value::from("somevalue");
    assert_eq!(lit.get_value().unwrap(), sv);
    assert_eq!(lit.get_value_as(&ctx, &types::string()).unwrap(), sv);
    assert_eq!(lit.get_value_in(&ctx).unwrap(), sv);
    assert_eq!(lit.get_value_with_root(Value::Null).unwrap(), sv);
    assert_eq!(lit.get_value_in_with_root(&ctx, Value::Null).unwrap(), sv);
    assert_eq!(lit.expression_string(), "somevalue");
    assert!(!lit.is_writable(&ctx).unwrap());
}

#[test]
fn literal_expression_tests__set_value() {
    let lit = Expression::Literal(LiteralExpression::new("somevalue"));
    let ctx = EvaluationContext::standard();
    for err in [
        lit.set_value(&ctx, "flibble").unwrap_err(),
        lit.set_value(&EvaluationContext::with_root(Value::Null), "flibble")
            .unwrap_err(),
    ] {
        assert!(err.is_evaluation_exception());
        assert_eq!(err.expression_string(), Some("somevalue"));
    }
}

#[test]
fn literal_expression_tests__get_value_type() {
    let lit = Expression::Literal(LiteralExpression::new("somevalue"));
    let ctx = EvaluationContext::standard();
    assert_eq!(lit.get_value_type(&ctx).unwrap(), Some(types::string()));
    assert_eq!(
        lit.get_value_type(&EvaluationContext::with_root(Value::Null))
            .unwrap(),
        Some(types::string())
    );
}
