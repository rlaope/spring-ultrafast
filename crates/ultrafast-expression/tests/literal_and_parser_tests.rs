//! Ported from `LiteralTests`, `BooleanExpressionTests`, `ParserErrorMessagesTests` and
//! `standard.SpelParserTests` (package `org.springframework.expression.spel`).
#![allow(non_snake_case, clippy::approx_constant)]

mod common;

use std::sync::Arc;

use common::{i, s, st, t, v};
use ultrafast_expression::{
    EvaluationContext, ExceptionKind, ExpressionException, JavaType, SpelExpressionParser,
    SpelMessage, Token, TokenKind, TypeConverter, Value, ast::NodeKind, convert::types,
};

const BOOLEAN: &str = "java.lang.Boolean";
const STRING: &str = "java.lang.String";
const INTEGER: &str = "java.lang.Integer";
const LONG: &str = "java.lang.Long";
const FLOAT: &str = "java.lang.Float";
const DOUBLE: &str = "java.lang.Double";

// ------------------------------------------------------------------ LiteralTests

#[test]
fn literal_tests__booleans() {
    let t = t();
    t.evaluate("false", v(false), BOOLEAN);
    t.evaluate("true", v(true), BOOLEAN);
}

#[test]
fn literal_tests__strings() {
    let t = t();
    t.evaluate("'hello'", s("hello"), STRING);
    t.evaluate("'joe bloggs'", s("joe bloggs"), STRING);
    t.evaluate("'Hello World'", s("Hello World"), STRING);
}

#[test]
fn literal_tests__strings_containing_quotes() {
    let t = t();
    t.evaluate("'Tony''s Pizza'", s("Tony's Pizza"), STRING);
    t.evaluate("'Tony\\r''s Pizza'", s("Tony\\r's Pizza"), STRING);
    t.evaluate("\"Hello World\"", s("Hello World"), STRING);
    t.evaluate("\"Hello ' World\"", s("Hello ' World"), STRING);
}

#[test]
fn literal_tests__integers() {
    let t = t();
    t.evaluate("1", v(1), INTEGER);
    t.evaluate("1415", v(1415), INTEGER);
}

#[test]
fn literal_tests__longs() {
    let t = t();
    t.evaluate("1L", v(1i64), LONG);
    t.evaluate("1415L", v(1415i64), LONG);
}

#[test]
fn literal_tests__signed_integers() {
    let t = t();
    t.evaluate("-1", v(-1), INTEGER);
    t.evaluate("-0xa", v(-10), INTEGER);
}

#[test]
fn literal_tests__signed_longs() {
    let t = t();
    t.evaluate("-1L", v(-1i64), LONG);
    t.evaluate("-0x20l", v(-32i64), LONG);
}

#[test]
fn literal_tests__hex_integers() {
    let t = t();
    t.evaluate("0x7FFFF", v(524287), INTEGER);
    t.evaluate("0X7FFFF", v(524287), INTEGER);
}

#[test]
fn literal_tests__hex_longs() {
    let t = t();
    t.evaluate("0X7FFFFl", v(524287i64), LONG);
    t.evaluate("0x7FFFFL", v(524287i64), LONG);
    t.evaluate("0xCAFEBABEL", v(3405691582i64), LONG);
}

#[test]
fn literal_tests__hex_long_and_int_interactions() {
    let t = t();
    t.evaluate("0x20 * 2L", v(64i64), LONG);
    t.evaluate_as("0x20 * 2L", Value::Int(64), types::integer());
    t.evaluate_as_and_check_error(
        "0x1220 * 0xffffffffL",
        types::integer(),
        SpelMessage::TYPE_CONVERSION_ERROR,
        Some(0),
        &[],
    );
}

#[test]
fn literal_tests__floats() {
    let t = t();
    t.evaluate("1.25f", v(1.25f32), FLOAT);
    t.evaluate("2.5f", v(2.5f32), FLOAT);
    t.evaluate("-3.5f", v(-3.5f32), FLOAT);
    t.evaluate("1.25F", v(1.25f32), FLOAT);
    t.evaluate("2.5F", v(2.5f32), FLOAT);
    t.evaluate("-3.5F", v(-3.5f32), FLOAT);
}

#[test]
fn literal_tests__doubles() {
    let t = t();
    for (e, x) in [
        ("1.25", 1.25),
        ("2.99", 2.99),
        ("-3.141", -3.141),
        ("1.25d", 1.25),
        ("2.99d", 2.99),
        ("-3.141d", -3.141),
        ("1.25D", 1.25),
        ("2.99D", 2.99),
        ("-3.141D", -3.141),
    ] {
        t.evaluate(e, v(x), DOUBLE);
    }
}

#[test]
fn literal_tests__doubles_using_exponents() {
    let t = t();
    t.evaluate("6.0221415E+23", s("6.0221415E23"), DOUBLE);
    t.evaluate("6.0221415e+23", s("6.0221415E23"), DOUBLE);
    t.evaluate("6.0221415E+23d", s("6.0221415E23"), DOUBLE);
    t.evaluate("6.0221415e+23D", s("6.0221415E23"), DOUBLE);
    t.evaluate("6E2f", v(600f32), FLOAT);
}

#[test]
fn literal_tests__doubles_using_exponents_with_invalid_input() {
    let t = t();
    t.parse_and_check_error("6.1e23e22", SpelMessage::MORE_INPUT, Some(6), &[st("e22")]);
    t.parse_and_check_error(
        "6.1f23e22",
        SpelMessage::MORE_INPUT,
        Some(4),
        &[st("23e22")],
    );
}

#[test]
fn literal_tests__null_literal() {
    t().evaluate("null", common::Exp::Null, "");
}

#[test]
fn literal_tests__conversions() {
    let t = t();
    t.evaluate("37.byteValue", v(37i8), "java.lang.Byte");
    t.evaluate_as("37", Value::Byte(37), types::byte());
}

#[test]
fn literal_tests__not_writable() {
    let t = t();
    for e in ["37", "37L", "true"] {
        let expr = t.parser.parse_raw(e).unwrap();
        assert!(!expr.is_writable(&t.context).unwrap());
    }
}

// ------------------------------------------------------------------ BooleanExpressionTests

#[test]
fn boolean_expression_tests__boolean_true() {
    t().evaluate("true", v(true), BOOLEAN);
}

#[test]
fn boolean_expression_tests__boolean_false() {
    t().evaluate("false", v(false), BOOLEAN);
}

#[test]
fn boolean_expression_tests__or() {
    let t = t();
    t.evaluate("false or false", v(false), BOOLEAN);
    t.evaluate("false or true", v(true), BOOLEAN);
    t.evaluate("true or false", v(true), BOOLEAN);
    t.evaluate("true or true", v(true), BOOLEAN);
}

#[test]
fn boolean_expression_tests__and() {
    let t = t();
    t.evaluate("false and false", v(false), BOOLEAN);
    t.evaluate("false and true", v(false), BOOLEAN);
    t.evaluate("true and false", v(false), BOOLEAN);
    t.evaluate("true and true", v(true), BOOLEAN);
}

#[test]
fn boolean_expression_tests__not() {
    let t = t();
    t.evaluate("!false", v(true), BOOLEAN);
    t.evaluate("!true", v(false), BOOLEAN);
    t.evaluate("not false", v(true), BOOLEAN);
    t.evaluate("NoT true", v(false), BOOLEAN);
}

#[test]
fn boolean_expression_tests__combinations01() {
    let t = t();
    t.evaluate("false and false or true", v(true), BOOLEAN);
    t.evaluate("true and false or true", v(true), BOOLEAN);
    t.evaluate("true and false or false", v(false), BOOLEAN);
}

#[test]
fn boolean_expression_tests__writability() {
    let t = t();
    t.evaluate_w("true and true", v(true), BOOLEAN, false);
    t.evaluate_w("true or true", v(true), BOOLEAN, false);
    t.evaluate_w("!false", v(true), BOOLEAN, false);
}

#[test]
fn boolean_expression_tests__boolean_errors01() {
    let t = t();
    let e = SpelMessage::TYPE_CONVERSION_ERROR;
    t.evaluate_and_check_error("1.0 or false", e, Some(0), &[]);
    t.evaluate_and_check_error("false or 39.4", e, Some(9), &[]);
    t.evaluate_and_check_error("true and 'hello'", e, Some(9), &[]);
    t.evaluate_and_check_error(" 'hello' and 'goodbye'", e, Some(1), &[]);
    t.evaluate_and_check_error("!35.2", e, Some(1), &[]);
    t.evaluate_and_check_error("! 'foob'", e, Some(2), &[]);
}

/// Spring's `GenericConversionService` subclass that turns `null` into `false` for `Boolean`.
struct NullToFalse;

impl TypeConverter for NullToFalse {
    fn convert_value(
        &self,
        value: &Value,
        target: &JavaType,
    ) -> Result<Value, ExpressionException> {
        if value.is_null() && target.boxed().name() == BOOLEAN {
            return Ok(Value::Bool(false));
        }
        ultrafast_expression::convert::convert(value, target)
    }
}

#[test]
fn boolean_expression_tests__convert_and_handle_null() {
    let t = t();
    let e = SpelMessage::TYPE_CONVERSION_ERROR;
    let ins = [st("null"), st("boolean")];
    t.evaluate_and_check_error("null or true", e, Some(0), &ins);
    t.evaluate_and_check_error("null and true", e, Some(0), &ins);
    t.evaluate_and_check_error("!null", e, Some(1), &ins);
    t.evaluate_and_check_error("null ? 'foo' : 'bar'", e, Some(0), &ins);
    t.context.set_type_converter(Arc::new(NullToFalse));
    t.evaluate_w("null or true", v(true), BOOLEAN, false);
    t.evaluate_w("null and true", v(false), BOOLEAN, false);
    t.evaluate_w("!null", v(true), BOOLEAN, false);
    t.evaluate_w("null ? 'foo' : 'bar'", s("bar"), STRING, false);
}

// ------------------------------------------------------------------ ParserErrorMessagesTests

#[test]
fn parser_error_messages_tests__broken_expression01() {
    let t = t();
    t.parse_and_check_error("0xCAFEBABE", SpelMessage::NOT_AN_INTEGER, None, &[]);
    t.evaluate("0xCAFEBABEL", v(0xCAFEBABEi64), LONG);
    t.parse_and_check_error("0xCAFEBABECAFEBABEL", SpelMessage::NOT_A_LONG, None, &[]);
}

#[test]
fn parser_error_messages_tests__broken_expression02() {
    t().parse_and_check_error("0xB0BG", SpelMessage::MORE_INPUT, Some(5), &[st("G")]);
}

#[test]
fn parser_error_messages_tests__broken_expression04() {
    t().parse_and_check_error("true or ", SpelMessage::RIGHT_OPERAND_PROBLEM, Some(5), &[]);
}

#[test]
fn parser_error_messages_tests__broken_expression05() {
    t().parse_and_check_error("1 + ", SpelMessage::RIGHT_OPERAND_PROBLEM, Some(2), &[]);
}

#[test]
fn parser_error_messages_tests__broken_expression07() {
    t().parse_and_check_error(
        "null instanceof T('a')",
        SpelMessage::NOT_EXPECTED_TOKEN,
        Some(18),
        &[st("qualified ID"), st("literal_string")],
    );
}

// ------------------------------------------------------------------ SpelParserTests

fn parser() -> SpelExpressionParser {
    SpelExpressionParser::new()
}

fn assert_blank_rejected(r: Result<impl std::fmt::Debug, ExpressionException>) {
    let e = r.expect_err("blank must be rejected");
    assert_eq!(e.kind(), &ExceptionKind::IllegalArgument);
    assert_eq!(
        e.simple_message(),
        "'expressionString' must not be null or blank"
    );
}

#[test]
fn spel_parser_tests__empty_expression_is_rejected() {
    assert_blank_rejected(parser().parse_expression(""));
    assert_blank_rejected(parser().parse_raw(""));
}

#[test]
fn spel_parser_tests__blank_expression_is_rejected() {
    assert_blank_rejected(parser().parse_expression("     "));
    assert_blank_rejected(parser().parse_expression("\t\n"));
    assert_blank_rejected(parser().parse_raw("     "));
    assert_blank_rejected(parser().parse_raw("\t\n"));
}

#[test]
fn spel_parser_tests__the_most_basic() {
    let e = parser().parse_raw("2").unwrap();
    assert_eq!(e.get_value().unwrap(), Value::Int(2));
    assert_eq!(
        e.get_value_type(&EvaluationContext::standard()).unwrap(),
        Some(types::integer())
    );
    assert!(matches!(e.ast().kind, NodeKind::IntLiteral(2)));
}

#[test]
fn spel_parser_tests__value_type() {
    let ctx = EvaluationContext::standard();
    assert_eq!(
        parser()
            .parse_raw("2")
            .unwrap()
            .get_value_type(&ctx)
            .unwrap(),
        Some(types::integer())
    );
    assert_eq!(
        parser()
            .parse_raw("12")
            .unwrap()
            .get_value_type(&ctx)
            .unwrap(),
        Some(types::integer())
    );
    assert_eq!(
        parser()
            .parse_raw("null")
            .unwrap()
            .get_value_type(&ctx)
            .unwrap(),
        None
    );
    let o = parser()
        .parse_raw("null")
        .unwrap()
        .get_value_as(&ctx, &types::integer())
        .unwrap();
    assert!(o.is_null());
}

#[test]
fn spel_parser_tests__whitespace() {
    for e in ["2      +    3", "2 + 3", "2\n+\t3", "2\r\n+\t3"] {
        assert_eq!(
            parser().parse_raw(e).unwrap().get_value().unwrap(),
            Value::Int(5)
        );
    }
}

fn val(e: &str) -> Value {
    parser().parse_raw(e).unwrap().get_value().unwrap()
}

#[test]
fn spel_parser_tests__arithmetic_plus1() {
    assert_eq!(val("2+2"), Value::Int(4));
}

#[test]
fn spel_parser_tests__arithmetic_plus2() {
    assert_eq!(val("37+41"), Value::Int(78));
}

#[test]
fn spel_parser_tests__arithmetic_multiply1() {
    assert_eq!(val("2*3"), Value::Int(6));
}

#[test]
fn spel_parser_tests__arithmetic_precedence1() {
    assert_eq!(val("2*3+5"), Value::Int(11));
}

fn assert_parse_exception(expr: &str, msg: SpelMessage, pos: i32) {
    let e = parser().parse_raw(expr).expect_err(expr);
    assert_eq!(e.message_code(), Some(msg), "{expr}: {e}");
    assert!(e.is_parse_exception());
    assert_eq!(e.position(), pos, "{expr}: {e}");
    if let Some(es) = e.expression_string() {
        assert!(e.to_detailed_string().contains(es));
    }
}

#[test]
fn spel_parser_tests__parse_exceptions() {
    assert_parse_exception("new String", SpelMessage::MISSING_CONSTRUCTOR_ARGS, 10);
    assert_parse_exception("new String(3,", SpelMessage::RUN_OUT_OF_ARGUMENTS, 10);
    assert_parse_exception("new String(3", SpelMessage::RUN_OUT_OF_ARGUMENTS, 10);
    assert_parse_exception("new String(", SpelMessage::RUN_OUT_OF_ARGUMENTS, 10);
    assert_parse_exception(
        "\"abc",
        SpelMessage::NON_TERMINATING_DOUBLE_QUOTED_STRING,
        0,
    );
    assert_parse_exception(
        "abc\"",
        SpelMessage::NON_TERMINATING_DOUBLE_QUOTED_STRING,
        3,
    );
    assert_parse_exception("'abc", SpelMessage::NON_TERMINATING_QUOTED_STRING, 0);
    assert_parse_exception("abc'", SpelMessage::NON_TERMINATING_QUOTED_STRING, 3);
    assert_parse_exception("(", SpelMessage::OOD, 0);
    assert_parse_exception(")", SpelMessage::OOD, 0);
    assert_parse_exception("+", SpelMessage::OOD, 0);
    assert_parse_exception("1+", SpelMessage::RIGHT_OPERAND_PROBLEM, 1);
}

#[test]
fn spel_parser_tests__arithmetic_precedence2() {
    assert_eq!(val("2+3*5"), Value::Int(17));
}

#[test]
fn spel_parser_tests__arithmetic_precedence3() {
    assert_eq!(val("3+10/2"), Value::Int(8));
}

#[test]
fn spel_parser_tests__arithmetic_precedence4() {
    assert_eq!(val("10/2+3"), Value::Int(8));
}

#[test]
fn spel_parser_tests__arithmetic_precedence5() {
    assert_eq!(val("(4+10)/2"), Value::Int(7));
}

#[test]
fn spel_parser_tests__arithmetic_precedence6() {
    assert_eq!(val("(3+2)*2"), Value::Int(10));
}

fn bool_of(e: &str) -> bool {
    match parser()
        .parse_raw(e)
        .unwrap()
        .get_value_as(&EvaluationContext::standard(), &types::boolean())
        .unwrap()
    {
        Value::Bool(b) => b,
        other => panic!("{e}: {other:?}"),
    }
}

#[test]
fn spel_parser_tests__boolean_operators() {
    assert!(bool_of("true"));
    assert!(!bool_of("false"));
    assert!(!bool_of("false and false"));
    assert!(bool_of("true and (true or false)"));
    assert!(bool_of("true and true or false"));
    assert!(!bool_of("!true"));
    assert!(!bool_of("!(false or true)"));
}

#[test]
fn spel_parser_tests__boolean_operators_symbolic_spr9614() {
    assert!(bool_of("true"));
    assert!(!bool_of("false"));
    assert!(!bool_of("false && false"));
    assert!(bool_of("true && (true || false)"));
    assert!(bool_of("true && true || false"));
    assert!(!bool_of("!true"));
    assert!(!bool_of("!(false || true)"));
}

#[test]
fn spel_parser_tests__string_literals() {
    assert_eq!(val("'howdy'"), Value::from("howdy"));
    assert_eq!(val("'hello '' world'"), Value::from("hello ' world"));
}

#[test]
fn spel_parser_tests__string_literals2() {
    assert_eq!(val("'howdy'.substring(0,2)"), Value::from("ho"));
}

#[test]
fn spel_parser_tests__string_literals_double_quotes_spr9620() {
    assert_eq!(
        val("\"double quote: \"\".\""),
        Value::from("double quote: \".")
    );
    assert_eq!(val("\"hello \"\" world\""), Value::from("hello \" world"));
}

#[test]
fn spel_parser_tests__string_literals_double_quotes_spr9620_2() {
    let e = parser()
        .parse_raw("\"double quote: \\\"\\\".\"")
        .expect_err("escape");
    assert_eq!(e.position(), 17);
    assert_eq!(e.message_code(), Some(SpelMessage::UNEXPECTED_ESCAPE_CHAR));
}

#[test]
fn spel_parser_tests__positional_information() {
    let e = parser().parse_raw("true and true or false").unwrap();
    let or = e.ast();
    assert_eq!(or.operator_name(), Some("or"));
    let and = or.left_operand();
    assert_eq!(and.operator_name(), Some("and"));
    let right_or = or.right_operand();
    assert_eq!(
        (right_or.start_position(), right_or.end_position()),
        (17, 22)
    );
    assert_eq!(
        (
            and.left_operand().start_position(),
            and.left_operand().end_position()
        ),
        (0, 4)
    );
    assert_eq!(
        (
            and.right_operand().start_position(),
            and.right_operand().end_position()
        ),
        (9, 13)
    );
    assert_eq!((and.start_position(), and.end_position()), (5, 8));
    assert_eq!((or.start_position(), or.end_position()), (14, 16));
}

#[test]
fn spel_parser_tests__token_kind() {
    let tk = TokenKind::NOT;
    assert!(!tk.has_payload());
    assert_eq!(tk.to_string(), "NOT(!)");
    let tk = TokenKind::MINUS;
    assert!(!tk.has_payload());
    assert_eq!(tk.to_string(), "MINUS(-)");
    let tk = TokenKind::LITERAL_STRING;
    assert_eq!(tk.to_string(), "LITERAL_STRING");
    assert!(tk.has_payload());
}

#[test]
fn spel_parser_tests__token() {
    let token = Token::new(TokenKind::NOT, 0, 3);
    assert_eq!(token.kind, TokenKind::NOT);
    assert_eq!((token.start_pos, token.end_pos), (0, 3));
    assert_eq!(token.to_string(), "[NOT(!)](0,3)");
    let token = Token::with_data(TokenKind::LITERAL_STRING, "abc", 0, 3);
    assert_eq!(token.kind, TokenKind::LITERAL_STRING);
    assert_eq!((token.start_pos, token.end_pos), (0, 3));
    assert_eq!(token.to_string(), "[LITERAL_STRING:abc](0,3)");
}

#[test]
fn spel_parser_tests__exceptions() {
    let e = ExpressionException::new("test");
    assert_eq!(e.simple_message(), "test");
    assert_eq!(e.to_detailed_string(), "test");
    let e = ExpressionException::with_expression("wibble", "test");
    assert_eq!(e.simple_message(), "test");
    assert_eq!(e.to_detailed_string(), "Expression [wibble]: test");
    let e = ExpressionException::with_position("wibble", 3, "test");
    assert_eq!(e.simple_message(), "test");
    assert_eq!(e.to_detailed_string(), "Expression [wibble] @3: test");
    assert_eq!(e.to_string(), "Expression [wibble] @3: test");
}

#[test]
fn spel_parser_tests__parse_methods_on_numbers() {
    assert_eq!(val("3.14.toString()"), Value::from("3.14"));
    assert_eq!(val("3.toString()"), Value::from("3"));
}

#[test]
fn spel_parser_tests__numerics() {
    let check = |e: &str, x: Value| {
        let got = val(e);
        assert_eq!(got.class_name(), x.class_name(), "{e}");
        assert_eq!(got, x, "{e}");
    };
    check("2", Value::Int(2));
    check("22", Value::Int(22));
    check("+22", Value::Int(22));
    check("-22", Value::Int(-22));
    check("2L", Value::Long(2));
    check("22l", Value::Long(22));
    check("0x1", Value::Int(1));
    check("0x1L", Value::Long(1));
    check("0xa", Value::Int(10));
    check("0xAL", Value::Long(10));
    let err = |e: &str, m: SpelMessage| {
        let x = parser().parse_raw(e).expect_err(e);
        assert!(x.is_parse_exception());
        assert_eq!(x.message_code(), Some(m), "{e}");
    };
    err("0x", SpelMessage::NOT_AN_INTEGER);
    err("0xL", SpelMessage::NOT_A_LONG);
    err(".324", SpelMessage::UNEXPECTED_DATA_AFTER_DOT);
    err("3.4L", SpelMessage::REAL_CANNOT_BE_LONG);
    check("3.5f", Value::Float(3.5));
    check("1.2e3", Value::Double(1.2e3));
    check("1.2e+3", Value::Double(1.2e3));
    check("1.2e-3", Value::Double(1.2e-3));
    check("1e+3", Value::Double(1e3));
}

#[allow(dead_code)]
fn _unused() {
    let _ = i(0);
}
