//! Ported from `org.springframework.expression.spel.EvaluationTests` (all `@Nested` classes).
//!
//! Tests whose behaviour ultrafast lacks (auto-grow, `MethodFilter`, `SpringProperties`,
//! `java.util.Date`, prefix `++` on `short`, literal `++` message code) are listed in
//! `docs/compat/gaps-spring-expression.md` instead.
#![allow(non_snake_case)]

mod common;

use std::cmp::Ordering;

use common::{
    Bean, Exp, INVENTOR, PLACE_OF_BIRTH, T, assert_max_operations, place_of_birth, s, st, t, v,
};
use ultrafast_expression::{
    EvaluationContext, ExpressionException, Insert, JavaType, ParserConfiguration,
    SpelExpressionParser, SpelMessage, TypeEntry, Value,
    convert::{compare_values, types},
};

const BOOLEAN: &str = "java.lang.Boolean";
const INTEGER: &str = "java.lang.Integer";
const STRING: &str = "java.lang.String";
const CLASS: &str = "java.lang.Class";

/// `AbstractExpressionTests` context plus the fixture types the Java tests reach by reflection.
fn et() -> T {
    let t = t();
    t.context.register_type(
        TypeEntry::new(JavaType::class(PLACE_OF_BIRTH)).constructor(|args| match args {
            [c] => Some(Ok(place_of_birth(&c.to_java_string()))),
            _ => None,
        }),
    );
    t.context.register_type(
        TypeEntry::new(JavaType::class(INVENTOR)).constructor(|args| match args {
            [] => Some(Ok(Bean::new(INVENTOR)
                .field("inventions", Value::Null)
                .into_value())),
            _ => None,
        }),
    );
    t
}

fn err_of(r: Result<Value, ExpressionException>, expr: &str) -> ExpressionException {
    r.expect_err(expr)
}

fn code(e: &ExpressionException) -> Option<SpelMessage> {
    e.message_code()
}

fn eval_as(parser: &SpelExpressionParser, ctx: &EvaluationContext, e: &str, ty: JavaType) -> Value {
    parser
        .parse_expression(e)
        .unwrap_or_else(|x| panic!("parse {e}: {x}"))
        .get_value_as(ctx, &ty)
        .unwrap_or_else(|x| panic!("eval {e}: {x}"))
}

fn try_eval(
    parser: &SpelExpressionParser,
    ctx: &EvaluationContext,
    e: &str,
) -> Result<Value, ExpressionException> {
    parser.parse_expression(e).and_then(|x| x.get_value_in(ctx))
}

// ---------------------------------------------------------------- MiscellaneousTests

#[test]
fn evaluation_tests__miscellaneous_tests__expression_length() {
    let t = et();
    let expression = format!("'X' + '{}'", " ".repeat(9_992));
    assert_eq!(expression.len(), 10_000);
    let result = eval_as(&t.parser, &t.context, &expression, types::string());
    let result = result.as_str().unwrap().to_string();
    assert_eq!(result.len(), 9_993);
    assert_eq!(result.trim(), "X");

    let expression = format!("'X' + '{}'", " ".repeat(9_993));
    assert_eq!(expression.len(), 10_001);
    t.evaluate_as_and_check_error(
        &expression,
        types::string(),
        SpelMessage::MAX_EXPRESSION_LENGTH_EXCEEDED,
        None,
        &[],
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__max_expression_length_is_configurable() {
    let max = 20_000;
    let expression = format!("'{}'", "Y".repeat(19_998));
    assert_eq!(expression.len(), max);
    let parser = SpelExpressionParser::with_config(
        ParserConfiguration::with_defaults().maximum_expression_length(max),
    );
    let result = parser
        .parse_expression(&expression)
        .unwrap()
        .get_value()
        .unwrap();
    assert_eq!(result.as_str().unwrap().len(), 19_998);

    let expression = format!("'{}'", "Y".repeat(25_000));
    assert_eq!(expression.len(), 25_002);
    let err = err_of(
        try_eval(&parser, &EvaluationContext::standard(), &expression),
        "too long",
    );
    assert_eq!(
        code(&err),
        Some(SpelMessage::MAX_EXPRESSION_LENGTH_EXCEEDED)
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__max_operations_is_configurable_via_spel_parser_configuration()
 {
    let expression = "('foo' + 'bar').length >= 6 && {1, 1 + 1, 3}.contains(3)";
    let parser = SpelExpressionParser::new();
    assert_eq!(
        parser
            .parse_expression(expression)
            .unwrap()
            .get_value()
            .unwrap(),
        Value::Bool(true)
    );

    let parser = SpelExpressionParser::with_config(
        ParserConfiguration::with_defaults()
            .maximum_expression_length(100)
            .maximum_operations(10),
    );
    let err = parser
        .parse_expression(expression)
        .unwrap()
        .get_value()
        .expect_err("max operations");
    assert!(err.is_evaluation_exception());
    assert_eq!(code(&err), Some(SpelMessage::MAX_OPERATIONS_EXCEEDED));
    assert_eq!(err.inserts(), &[Insert::from(10)]);
}

#[test]
fn evaluation_tests__miscellaneous_tests__elvis_operator() {
    let t = et();
    t.evaluate("'Andy' ?: 'Dave'", s("Andy"), STRING);
    t.evaluate("null ?: 'Dave'", s("Dave"), STRING);
    t.evaluate("3 ?: 1", v(3), INTEGER);
    t.evaluate("(2 * 3) ?: 1 * 10", v(6), INTEGER);
    t.evaluate("null ?: 2 * 10", v(20), INTEGER);
    t.evaluate("(null ?: 1) * 10", v(10), INTEGER);
    t.evaluate("3 ?: #var = 5", v(3), INTEGER);
    t.evaluate("null ?: #var = 5", v(5), INTEGER);
}

#[test]
fn evaluation_tests__miscellaneous_tests__safe_navigation() {
    et().evaluate("null?.null?.null", Exp::Null, "");
}

#[test]
fn evaluation_tests__miscellaneous_tests__mixing_operators() {
    et().evaluate("true and 5>3", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__miscellaneous_tests__assignment_to_variable_with_standard_evaluation_context()
{
    et().evaluate("#var1 = 'value1'", s("value1"), STRING);
}

#[test]
fn evaluation_tests__miscellaneous_tests__assignment_to_variable_with_simple_evaluation_context() {
    let parser = SpelExpressionParser::new();
    for (expression, var) in [
        ("#var1 = 'value1'", "#var1"),
        ("true ? #myVar = 4 : 0", "#myVar"),
    ] {
        let ctx = EvaluationContext::simple_read_write();
        let err = err_of(try_eval(&parser, &ctx, expression), expression);
        assert!(err.is_evaluation_exception(), "{expression}: {err}");
        assert_eq!(
            code(&err),
            Some(SpelMessage::VARIABLE_ASSIGNMENT_NOT_SUPPORTED)
        );
        assert_eq!(err.inserts(), &[st(var)], "{expression}");
    }
}

#[test]
fn evaluation_tests__miscellaneous_tests__operator_variants() {
    let parser = SpelExpressionParser::new();
    let e = parser.parse_expression("#a < #b").unwrap();
    let ctx = EvaluationContext::standard();
    let check = |a: Value, b: Value, expected: bool| {
        ctx.set_variable("a", a.clone());
        ctx.set_variable("b", b.clone());
        assert_eq!(
            e.get_value_as(&ctx, &types::boolean()).unwrap(),
            Value::Bool(expected),
            "{a:?} < {b:?}"
        );
    };
    check(Value::Short(3), Value::Short(6), true);
    check(Value::Short(3), Value::Byte(6), true);
    check(Value::Byte(9), Value::Byte(6), false);
    check(Value::Long(10), Value::Short(30), true);
    check(Value::Byte(3), Value::Short(30), true);
    check(Value::Byte(3), Value::Long(30), true);
    check(Value::Byte(3), Value::Float(30.0), true);
    check(Value::big_integer(10), Value::big_integer(20), true);
}

#[test]
fn evaluation_tests__miscellaneous_tests__indexer03() {
    et().evaluate("'christian'[8]", s("n"), STRING);
}

#[test]
fn evaluation_tests__miscellaneous_tests__indexer_error() {
    et().evaluate_and_check_error(
        "new org.springframework.expression.spel.testresources.Inventor().inventions[1]",
        SpelMessage::CANNOT_INDEX_INTO_NULL_VALUE,
        None,
        &[],
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__string_type() {
    // Root object with JavaBean getters (Inventor#getPlaceOfBirth, PlaceOfBirth#getCity).
    let pob = Bean::new(PLACE_OF_BIRTH)
        .field("city", "Smiljan")
        .methods(|b, name, args| match (name, args) {
            ("getCity", []) => Some(Ok(b.get("city"))),
            _ => None,
        })
        .into_value();
    let root = Bean::new(INVENTOR)
        .field("placeOfBirth", pob)
        .methods(|b, name, args| match (name, args) {
            ("getPlaceOfBirth", []) => Some(Ok(b.get("placeOfBirth"))),
            _ => None,
        })
        .into_value();
    let t = T {
        parser: SpelExpressionParser::new(),
        context: EvaluationContext::with_root(root),
    };
    t.evaluate_as(
        "getPlaceOfBirth().getCity()",
        Value::from("Smiljan"),
        types::string(),
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__numbers() {
    let t = et();
    t.evaluate_as("3*4+5", Value::Int(17), types::integer());
    t.evaluate_as("3*4+5", Value::Long(17), types::long());
    t.evaluate_as("65", Value::Char('A'), types::character());
    t.evaluate_as("3*4+5", Value::Short(17), types::short());
    t.evaluate_as("3*4+5", Value::from("17"), types::string());
}

#[test]
fn evaluation_tests__miscellaneous_tests__advanced_numerics() {
    let parser = SpelExpressionParser::new();
    let ctx = EvaluationContext::standard();
    assert_eq!(
        eval_as(&parser, &ctx, "2.0 * 3e0 * 4", types::integer()),
        Value::Int(24)
    );
    let one = eval_as(&parser, &ctx, "8.0 / 5e0 % 2", types::double());
    assert_eq!(one.as_f64().unwrap() as f32, 1.6f32);
    assert_eq!(
        eval_as(&parser, &ctx, "8.0 / 5e0 % 2", types::integer()),
        Value::Int(1)
    );
    assert_eq!(
        eval_as(&parser, &ctx, "-2 ^ 4", types::integer()),
        Value::Int(16)
    );
    assert_eq!(
        eval_as(&parser, &ctx, "1+2-3*8^2/2/2", types::integer()),
        Value::Int(-45)
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__resolving_list() {
    let t = et();
    assert!(
        t.parser
            .parse_expression("T(List)!=null")
            .unwrap()
            .get_value_as(&t.context, &types::boolean())
            .is_err()
    );
    t.context.with_types(|r| r.register_import("java.util"));
    assert_eq!(
        eval_as(&t.parser, &t.context, "T(List)!=null", types::boolean()),
        Value::Bool(true)
    );
}

#[test]
fn evaluation_tests__miscellaneous_tests__resolving_string() {
    let v = SpelExpressionParser::new()
        .parse_expression("T(String)")
        .unwrap()
        .get_value_as(&EvaluationContext::standard(), &types::class())
        .unwrap();
    match v {
        Value::Type(ty) => assert_eq!(ty.name(), STRING),
        other => panic!("expected a Class, got {other:?}"),
    }
}

#[test]
fn evaluation_tests__miscellaneous_tests__case_insensitive_null_literals() {
    let parser = SpelExpressionParser::new();
    for e in ["null", "NULL", "NuLl"] {
        assert!(
            parser
                .parse_expression(e)
                .unwrap()
                .get_value()
                .unwrap()
                .is_null(),
            "{e}"
        );
    }
}

// ---------------------------------------------------------------- StringLiterals

#[test]
fn evaluation_tests__string_literals__inside_single_quotes() {
    let t = et();
    t.evaluate("'hello'", s("hello"), STRING);
    t.evaluate("'hello world'", s("hello world"), STRING);
}

#[test]
fn evaluation_tests__string_literals__inside_double_quotes() {
    let t = et();
    t.evaluate("\"hello\"", s("hello"), STRING);
    t.evaluate("\"hello world\"", s("hello world"), STRING);
}

#[test]
fn evaluation_tests__string_literals__single_quotes_inside_single_quotes() {
    let t = et();
    t.evaluate("'Tony''s Pizza'", s("Tony's Pizza"), STRING);
    t.evaluate(
        "'big ''''pizza'''' parlor'",
        s("big ''pizza'' parlor"),
        STRING,
    );
}

#[test]
fn evaluation_tests__string_literals__double_quotes_inside_double_quotes() {
    let t = et();
    t.evaluate(
        "\"big \"\"pizza\"\" parlor\"",
        s("big \"pizza\" parlor"),
        STRING,
    );
    t.evaluate(
        "\"big \"\"\"\"pizza\"\"\"\" parlor\"",
        s("big \"\"pizza\"\" parlor"),
        STRING,
    );
}

#[test]
fn evaluation_tests__string_literals__single_quotes_inside_double_quotes() {
    let t = et();
    t.evaluate("\"Tony's Pizza\"", s("Tony's Pizza"), STRING);
    t.evaluate(
        "\"big ''pizza'' parlor\"",
        s("big ''pizza'' parlor"),
        STRING,
    );
}

#[test]
fn evaluation_tests__string_literals__double_quotes_inside_single_quotes() {
    let t = et();
    t.evaluate("'big \"pizza\" parlor'", s("big \"pizza\" parlor"), STRING);
    t.evaluate(
        "'two double \"\" quotes'",
        s("two double \"\" quotes"),
        STRING,
    );
}

#[test]
fn evaluation_tests__string_literals__in_compound_expressions() {
    let t = et();
    t.evaluate("'123''4' == '123''4'", v(true), BOOLEAN);
    t.evaluate("\"123\"\"4\" == \"123\"\"4\"", v(true), BOOLEAN);
}

// ---------------------------------------------------------------- RelationalOperatorTests

#[test]
fn evaluation_tests__relational_operator_tests__rel_operator_gt() {
    et().evaluate("3 > 6", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operator_lt() {
    et().evaluate("3 < 6", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operator_le() {
    et().evaluate("3 <= 6", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operator_ge01() {
    et().evaluate("3 >= 6", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operator_ge02() {
    et().evaluate("3 >= 3", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operators_instanceof01() {
    et().evaluate("'xyz' instanceof T(int)", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operators_instanceof04() {
    et().evaluate("null instanceof T(String)", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operators_instanceof05() {
    et().evaluate("null instanceof T(Integer)", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__rel_operators_instanceof06() {
    et().evaluate_and_check_error(
        "'A' instanceof null",
        SpelMessage::INSTANCEOF_OPERATOR_NEEDS_CLASS_OPERAND,
        Some(15),
        &[st("null")],
    );
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_true() {
    et().evaluate("'5.00' matches '^-?\\d+(\\.\\d{2})?$'", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_false() {
    et().evaluate(
        "'5.0067' matches '^-?\\d+(\\.\\d{2})?$'",
        s("false"),
        BOOLEAN,
    );
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_with_input_conversion() {
    et().evaluate("27 matches '^.*2.*$'", v(true), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_with_null_input() {
    et().evaluate_and_check_error(
        "null matches '^.*$'",
        SpelMessage::INVALID_FIRST_OPERAND_FOR_MATCHES_OPERATOR,
        Some(0),
        &[Insert::Null],
    );
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_with_null_pattern() {
    et().evaluate_and_check_error(
        "'abc' matches null",
        SpelMessage::INVALID_SECOND_OPERAND_FOR_MATCHES_OPERATOR,
        Some(14),
        &[Insert::Null],
    );
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_with_pattern_access_threshold() {
    let pattern = "^(?=[a-z0-9-]{1,47})([a-z0-9]+[-]{0,1}){1,47}[a-z0-9]{1}$";
    let expression = format!(
        "'abcde-fghijklmn-o42pasdfasdfasdf.qrstuvwxyz10x.xx.yyy.zasdfasfd' matches '{pattern}'"
    );
    et().evaluate_and_check_error(&expression, SpelMessage::FLAWED_PATTERN, Some(74), &[]);
}

#[test]
fn evaluation_tests__relational_operator_tests__matches_with_pattern_length_threshold() {
    let t = et();
    let mut pattern = format!("^({}|X)", "12345".repeat(199));
    assert_eq!(pattern.len(), 1000);
    let e = format!("'X' matches '{pattern}'");
    assert_eq!(
        eval_as(&t.parser, &t.context, &e, types::boolean()),
        Value::Bool(true)
    );

    pattern.push('?');
    assert_eq!(pattern.len(), 1001);
    t.evaluate_as_and_check_error(
        &format!("'X' matches '{pattern}'"),
        types::boolean(),
        SpelMessage::MAX_REGEX_LENGTH_EXCEEDED,
        Some(12),
        &[],
    );
}

#[test]
fn evaluation_tests__relational_operator_tests__between_operator() {
    let t = et();
    t.evaluate("1 between listOneFive", s("true"), BOOLEAN);
    t.evaluate("1 between {1, 5}", s("true"), BOOLEAN);
}

#[test]
fn evaluation_tests__relational_operator_tests__between_operator_errors() {
    let t = et();
    for e in ["1 between T(String)", "1 between listOfNumbersUpToTen"] {
        t.evaluate_and_check_error(
            e,
            SpelMessage::BETWEEN_RIGHT_OPERAND_MUST_BE_TWO_ELEMENT_LIST,
            Some(10),
            &[],
        );
    }
}

#[test]
fn evaluation_tests__relational_operator_tests__between_operator_tracks_each_comparison() {
    for (value, ops) in [(0, 4), (5, 5), (11, 5)] {
        assert_max_operations("#root between {1, 10}", Value::Int(value), ops);
    }
}

// ---------------------------------------------------------------- PropertyAccessTests

#[test]
fn evaluation_tests__property_access_tests__property_field() {
    let t = et();
    t.evaluate_w("name", s("Nikola Tesla"), STRING, true);
    t.evaluate_and_check_error(
        "madeup",
        SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE,
        Some(0),
        &[st("madeup"), st(INVENTOR)],
    );
}

#[test]
fn evaluation_tests__property_access_tests__property_field_spr7100() {
    let t = et();
    t.evaluate("_name", s("Nikola Tesla"), STRING);
    t.evaluate("_name_", s("Nikola Tesla"), STRING);
}

#[test]
fn evaluation_tests__property_access_tests__rogue_trailing_dot_causes_npe_spr6866() {
    let err = SpelExpressionParser::new()
        .parse_expression("placeOfBirth.foo.")
        .expect_err("trailing dot");
    assert!(err.is_parse_exception());
    assert_eq!(code(&err), Some(SpelMessage::OOD));
    assert_eq!(err.position(), 16);
}

#[test]
fn evaluation_tests__property_access_tests__nested_properties_tests__properties_nested01() {
    et().evaluate_w("placeOfBirth.city", s("Smiljan"), STRING, true);
}

#[test]
fn evaluation_tests__property_access_tests__nested_properties_tests__properties_nested02() {
    et().evaluate("placeOfBirth.doubleIt(12)", s("24"), INTEGER);
}

#[test]
fn evaluation_tests__property_access_tests__nested_properties_tests__properties_nested03() {
    let Err(err) = SpelExpressionParser::new().parse_raw("placeOfBirth.23") else {
        panic!("placeOfBirth.23 must not parse");
    };
    assert!(err.is_parse_exception());
    assert_eq!(code(&err), Some(SpelMessage::UNEXPECTED_DATA_AFTER_DOT));
    assert_eq!(err.inserts()[0], st("23"));
}

// ---------------------------------------------------------------- MethodAndConstructorTests

#[test]
fn evaluation_tests__method_and_constructor_tests__methods01() {
    et().evaluate("echo(12)", s("12"), STRING);
}

#[test]
fn evaluation_tests__method_and_constructor_tests__methods02() {
    et().evaluate("echo(name)", s("Nikola Tesla"), STRING);
}

#[test]
fn evaluation_tests__method_and_constructor_tests__constructor_invocation01() {
    et().evaluate("new String('hello')", s("hello"), STRING);
}

#[test]
fn evaluation_tests__method_and_constructor_tests__constructor_invocation05() {
    et().evaluate("new java.lang.String('foobar')", s("foobar"), STRING);
}

#[test]
fn evaluation_tests__method_and_constructor_tests__constructor_invocation06() {
    let e = SpelExpressionParser::new()
        .parse_raw("new String('wibble')")
        .unwrap();
    assert_eq!(e.get_value().unwrap(), Value::from("wibble"));
    assert_eq!(e.get_value().unwrap(), Value::from("wibble"));
    assert!(!e.is_writable(&EvaluationContext::standard()).unwrap());
    assert_eq!(e.to_string_ast(), "new String('wibble')");
}

// ---------------------------------------------------------------- UnaryOperatorTests

#[test]
fn evaluation_tests__unary_operator_tests__unary_minus() {
    et().evaluate("-5", s("-5"), INTEGER);
}

#[test]
fn evaluation_tests__unary_operator_tests__unary_plus() {
    et().evaluate("+5", s("5"), INTEGER);
}

#[test]
fn evaluation_tests__unary_operator_tests__unary_not01() {
    et().evaluate("!true", s("false"), BOOLEAN);
}

#[test]
fn evaluation_tests__unary_operator_tests__unary_not02() {
    et().evaluate("!false", s("true"), BOOLEAN);
}

fn expect_evaluation_exception(e: &str) {
    let err = SpelExpressionParser::new()
        .parse_expression(e)
        .unwrap()
        .get_value()
        .expect_err(e);
    assert!(err.is_evaluation_exception(), "{e}: {err}");
}

#[test]
fn evaluation_tests__unary_operator_tests__unary_not_with_null_value() {
    expect_evaluation_exception("!null");
}

// ---------------------------------------------------------------- BinaryOperatorTests

#[test]
fn evaluation_tests__binary_operator_tests__and_with_null_value_on_left() {
    expect_evaluation_exception("null and true");
}

#[test]
fn evaluation_tests__binary_operator_tests__and_with_null_value_on_right() {
    expect_evaluation_exception("true and null");
}

#[test]
fn evaluation_tests__binary_operator_tests__or_with_null_value_on_left() {
    expect_evaluation_exception("null or false");
}

#[test]
fn evaluation_tests__binary_operator_tests__or_with_null_value_on_right() {
    expect_evaluation_exception("false or null");
}

// ---------------------------------------------------------------- PowerOperatorTests

const TEST_MAX_RESULT_BITS: u64 = 16;

fn limited_parser() -> SpelExpressionParser {
    SpelExpressionParser::with_config(
        ParserConfiguration::with_defaults()
            .maximum_expression_length(10)
            .maximum_operations(10)
            .maximum_big_power_bits(TEST_MAX_RESULT_BITS),
    )
}

fn power_ctx(name: &str, value: Value) -> EvaluationContext {
    let ctx = EvaluationContext::simple_read_only();
    ctx.set_variable(name, value);
    ctx
}

fn assert_compares_equal(actual: &Value, expected: &str) {
    assert_eq!(
        compare_values(actual, &Value::big_decimal(expected)).unwrap(),
        Ordering::Equal,
        "{actual:?} vs {expected}"
    );
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_decimal() {
    let ctx = power_ctx("bd", Value::big_decimal("2.0"));
    let r = eval_as(
        &SpelExpressionParser::new(),
        &ctx,
        "#bd ^ 4",
        types::big_decimal(),
    );
    assert_compares_equal(&r, "16");
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_decimal_under_result_limit() {
    let ctx = power_ctx("bd", Value::big_decimal("2.0"));
    let r = eval_as(&limited_parser(), &ctx, "#bd ^ 3", types::big_decimal());
    assert_compares_equal(&r, "8");
}

fn check_power_limit(var: &str, value: Value, expr: &str, ty: JavaType, base_bits: i64, exp: i64) {
    let ctx = power_ctx(var, value);
    let err = limited_parser()
        .parse_expression(expr)
        .and_then(|e| e.get_value_as(&ctx, &ty))
        .expect_err(expr);
    assert!(err.is_evaluation_exception(), "{err}");
    assert_eq!(code(&err), Some(SpelMessage::MAX_BIG_POWER_RESULT_EXCEEDED));
    assert_eq!(err.position(), 4);
    assert_eq!(
        err.inserts(),
        &[
            Insert::Int(base_bits),
            Insert::Int(exp),
            Insert::Int(TEST_MAX_RESULT_BITS as i64)
        ]
    );
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_decimal_exceeding_result_limit()
{
    check_power_limit(
        "bd",
        Value::big_decimal("2.0"),
        "#bd ^ 4",
        types::big_decimal(),
        5,
        4,
    );
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_integer() {
    let ctx = power_ctx("bi", Value::big_integer(2));
    let r = eval_as(
        &SpelExpressionParser::new(),
        &ctx,
        "#bi ^ 4",
        types::big_integer(),
    );
    assert_eq!(r, Value::big_integer(16));
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_integer_under_result_limit() {
    let ctx = power_ctx("bi", Value::big_integer(2));
    let r = eval_as(&limited_parser(), &ctx, "#bi ^ 8", types::big_integer());
    assert_eq!(r, Value::big_integer(256));
}

#[test]
fn evaluation_tests__power_operator_tests__power_operator_with_big_integer_exceeding_result_limit()
{
    check_power_limit(
        "bi",
        Value::big_integer(2),
        "#bi ^ 9",
        types::big_integer(),
        2,
        9,
    );
}

// ---------------------------------------------------------------- TernaryOperatorTests

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expression_with_null_condition_type() {
    et().evaluate_and_check_error(
        "null ? 0 : 1",
        SpelMessage::TYPE_CONVERSION_ERROR,
        None,
        &[],
    );
}

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expression_with_invalid_condition_type() {
    et().evaluate_and_check_error(
        "'hello' ? 1 : 2",
        SpelMessage::TYPE_CONVERSION_ERROR,
        None,
        &[],
    );
}

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expression_is_not_writable() {
    let t = et();
    let e = t.parser.parse_expression("1 > 2 ? 3 : 4").unwrap();
    assert!(!e.is_writable(&t.context).unwrap());
}

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expressions() {
    let t = et();
    t.evaluate("2 > 4 ? 1 : 2", v(2), INTEGER);
    t.evaluate("'abc' == 'abc' ? 1 : 2", v(1), INTEGER);
    t.evaluate("1 > 2 ? #var = 4 : #var = 5", v(5), INTEGER);
    t.evaluate(
        "2 > 4 ? (3 > 2 ? true : false) : (5 < 3 ? true : false)",
        v(false),
        BOOLEAN,
    );
}

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expressions_with_implicit_grouping() {
    let t = et();
    t.evaluate("4 % 2 == 0 ? 2 : 3 * 10", v(2), INTEGER);
    t.evaluate("4 % 2 == 1 ? 2 : 3 * 10", v(30), INTEGER);
}

#[test]
fn evaluation_tests__ternary_operator_tests__ternary_expressions_with_explicit_grouping() {
    et().evaluate("((4 % 2 == 0) ? 2 : 1) * 10", v(20), INTEGER);
}

// ---------------------------------------------------------------- MethodConstructorAndFunctionInvocationTests

#[test]
fn evaluation_tests__method_constructor_and_function_invocation_tests__method_call_with_root_reference_through_parameter()
 {
    et().evaluate("placeOfBirth.doubleIt(inventions.length)", v(18), INTEGER);
}

#[test]
fn evaluation_tests__method_constructor_and_function_invocation_tests__ctor_call_with_root_reference_through_parameter()
 {
    et().evaluate(
        "new org.springframework.expression.spel.testresources.PlaceOfBirth(inventions[0].toString()).city",
        s("Telephone repeater"),
        STRING,
    );
}

#[test]
fn evaluation_tests__method_constructor_and_function_invocation_tests__fn_call_with_root_reference_through_parameter()
 {
    et().evaluate(
        "#reverseInt(inventions.length, inventions.length, inventions.length)",
        s("int[3]{9,9,9}"),
        "int[]",
    );
}

#[test]
fn evaluation_tests__method_constructor_and_function_invocation_tests__method_call_with_root_reference_through_parameter_that_is_a_function_call()
 {
    et().evaluate(
        "placeOfBirth.doubleIt(#reverseInt(inventions.length,2,3)[2])",
        v(18),
        INTEGER,
    );
}

// ---------------------------------------------------------------- VariableAndFunctionAccessTests

#[test]
fn evaluation_tests__variable_and_function_access_tests__variable_access() {
    et().evaluate_w("#answer", s("42"), INTEGER, true);
}

#[test]
fn evaluation_tests__variable_and_function_access_tests__function_access() {
    let t = et();
    t.evaluate("#reverseInt(1,2,3)", s("int[3]{3,2,1}"), "int[]");
    t.evaluate("#reverseString('hello')", s("olleh"), STRING);
}

// ---------------------------------------------------------------- TypeReferenceTests

#[test]
fn evaluation_tests__type_reference_tests__type_references() {
    let t = et();
    t.evaluate("T(java.lang.String)", s("class java.lang.String"), CLASS);
    t.evaluate("T(String)", s("class java.lang.String"), CLASS);
}

#[test]
fn evaluation_tests__type_reference_tests__type_references_and_qualified_identifier_caching() {
    let e = SpelExpressionParser::new()
        .parse_raw("T(java.lang.String)")
        .unwrap();
    assert!(!e.is_writable(&EvaluationContext::standard()).unwrap());
    for _ in 0..2 {
        assert_eq!(e.to_string_ast(), "T(java.lang.String)");
        match e.get_value().unwrap() {
            Value::Type(ty) => assert_eq!(ty.name(), STRING),
            other => panic!("expected String.class, got {other:?}"),
        }
    }
}

#[test]
fn evaluation_tests__type_reference_tests__type_references_primitive() {
    let t = et();
    for p in [
        "int", "byte", "char", "boolean", "long", "short", "double", "float",
    ] {
        let e = format!("T({p})");
        let v = t.value(&e);
        assert_eq!(v.to_java_string(), p, "{e}");
        assert_eq!(v.class_name(), CLASS, "{e}");
    }
}

#[test]
fn evaluation_tests__type_reference_tests__static_method_references() {
    let t = et();
    // java.awt.Color is not in the reflection-free registry: register it with its `green`
    // constant (RGB 0xFF00FF00) and `getRGB()`.
    t.context.register_type(
        TypeEntry::new(JavaType::class("java.awt.Color")).static_fields(|name| {
            (name == "green").then(|| {
                Bean::new("java.awt.Color")
                    .methods(|_, m, a| match (m, a) {
                        ("getRGB", []) => Some(Ok(Value::Int(0xFF00FF00u32 as i32))),
                        _ => None,
                    })
                    .into_value()
            })
        }),
    );
    t.evaluate("T(java.awt.Color).green.getRGB() != 0", v(true), BOOLEAN);
    t.evaluate(
        "(T(java.lang.Math).random() * 100.0 ) > 0",
        v(true),
        BOOLEAN,
    );
    t.evaluate("(T(Math).random() * 100.0) > 0", v(true), BOOLEAN);
    t.evaluate(
        "T(Character).isUpperCase('Test'.charAt(0)) ? 'uppercase' : 'lowercase'",
        s("uppercase"),
        STRING,
    );
    t.evaluate(
        "T(Character).isUpperCase('Test'.charAt(1)) ? 'uppercase' : 'lowercase'",
        s("lowercase"),
        STRING,
    );
}

// ---------------------------------------------------------------- IncrementAndDecrementTests

const SPR9751: &str = "org.springframework.expression.spel.EvaluationTests$Spr9751";
const SPR9751_2: &str = "org.springframework.expression.spel.EvaluationTests$Spr9751_2";

fn spr9751_2() -> Value {
    Bean::new(SPR9751_2)
        .field("iii", 99)
        .writable("iii", Some(JavaType::primitive("int")))
        .into_value()
}

/// Spring's `EvaluationTests$Spr9751` (public fields, `m()` and static `isEven(int)`).
fn spr9751() -> Value {
    let int = || Some(JavaType::primitive("int"));
    Bean::new(SPR9751)
        .field("type", "hello")
        .field("bd", Value::big_decimal("2"))
        .field("ddd", 2.0f64)
        .field("fff", 3.0f32)
        .field("lll", 66666i64)
        .field("iii", 42)
        .field("sss", Value::Short(15))
        .field("foo", spr9751_2())
        .field(
            "intArray",
            Value::array(
                JavaType::primitive("int"),
                (1..=5).map(Value::Int).collect(),
            ),
        )
        .field("index1", 2)
        .field(
            "integerArray",
            Value::array(types::integer(), (1..=5).map(Value::Int).collect()),
        )
        .field("index2", 2)
        .field("listOfStrings", Value::list(vec![Value::from("abc")]))
        .field("index3", 0)
        .writable("type", Some(types::string()))
        .writable("bd", Some(types::big_decimal()))
        .writable("ddd", Some(JavaType::primitive("double")))
        .writable("fff", Some(JavaType::primitive("float")))
        .writable("lll", Some(JavaType::primitive("long")))
        .writable("iii", int())
        .writable("sss", Some(JavaType::primitive("short")))
        .writable("foo", Some(JavaType::class(SPR9751_2)))
        .writable("index1", int())
        .writable("index2", int())
        .writable("index3", int())
        .methods(|_, name, args| match (name, args) {
            ("m", []) => Some(Ok(Value::Null)),
            _ => None,
        })
        .into_value()
}

fn field(obj: &Value, name: &str) -> Value {
    match obj {
        Value::Object(o) => o
            .as_any()
            .downcast_ref::<Bean>()
            .expect("a test Bean")
            .get(name),
        other => panic!("not a bean: {other:?}"),
    }
}

fn inc_ctx() -> (EvaluationContext, Value) {
    let helper = spr9751();
    (EvaluationContext::with_root(helper.clone()), helper)
}

fn get_as(ctx: &EvaluationContext, e: &str, ty: JavaType) -> Value {
    eval_as(&SpelExpressionParser::new(), ctx, e, ty)
}

fn expect_fail(ctx: &EvaluationContext, e: &str, msg: SpelMessage) {
    let err = err_of(try_eval(&SpelExpressionParser::new(), ctx, e), e);
    assert!(err.is_evaluation_exception(), "{e}: {err}");
    assert_eq!(code(&err), Some(msg), "{e}: {err}");
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__increment01root() {
    let ctx = EvaluationContext::with_root(42);
    expect_fail(&ctx, "#this++", SpelMessage::NOT_ASSIGNABLE);
    assert_eq!(ctx.root_object(), Value::Int(42));
}

fn f32_of(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

/// Shared body of `increment02postfix` / `decrement02postfix`.
fn step_all(op: &str, delta: i64) {
    let prefix = false;
    let (ctx, h) = inc_ctx();
    let expr = |name: &str| {
        if prefix {
            format!("{op}{name}")
        } else {
            format!("{name}{op}")
        }
    };
    let after = |before: i64| before + delta;
    let ret = |before: i64| if prefix { after(before) } else { before };

    assert_eq!(field(&h, "bd"), Value::big_decimal("2"));
    let r = get_as(&ctx, &expr("bd"), types::big_decimal());
    assert_compares_equal(&r, &ret(2).to_string());
    assert_compares_equal(&field(&h, "bd"), &after(2).to_string());

    assert_eq!(f32_of(&field(&h, "ddd")), 2.0);
    let r = get_as(&ctx, &expr("ddd"), JavaType::primitive("double"));
    assert_eq!(f32_of(&r), ret(2) as f32);
    assert_eq!(f32_of(&field(&h, "ddd")), after(2) as f32);

    assert_eq!(f32_of(&field(&h, "fff")), 3.0);
    let r = get_as(&ctx, &expr("fff"), JavaType::primitive("float"));
    assert_eq!(f32_of(&r), ret(3) as f32);
    assert_eq!(f32_of(&field(&h, "fff")), after(3) as f32);

    assert_eq!(field(&h, "lll"), Value::Long(66666));
    let r = get_as(&ctx, &expr("lll"), JavaType::primitive("long"));
    assert_eq!(r, Value::Long(ret(66666)));
    assert_eq!(field(&h, "lll"), Value::Long(after(66666)));

    assert_eq!(field(&h, "iii"), Value::Int(42));
    let r = get_as(&ctx, &expr("iii"), JavaType::primitive("int"));
    assert_eq!(r, Value::Int(ret(42) as i32));
    assert_eq!(field(&h, "iii"), Value::Int(after(42) as i32));
    let r = get_as(&ctx, &expr("iii"), JavaType::primitive("int"));
    assert_eq!(r, Value::Int(ret(after(42)) as i32));
    assert_eq!(field(&h, "iii"), Value::Int(after(after(42)) as i32));

    assert_eq!(field(&h, "sss"), Value::Short(15));
    let r = get_as(&ctx, &expr("sss"), JavaType::primitive("short"));
    assert_eq!(r, Value::Short(ret(15) as i16));
    assert_eq!(field(&h, "sss"), Value::Short(after(15) as i16));
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__increment02postfix() {
    step_all("++", 1);
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__increment03() {
    let (ctx, _) = inc_ctx();
    expect_fail(&ctx, "m()++", SpelMessage::OPERAND_NOT_INCREMENTABLE);
    expect_fail(&ctx, "++m()", SpelMessage::OPERAND_NOT_INCREMENTABLE);
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__increment04() {
    let ctx = EvaluationContext::with_root(42);
    expect_fail(&ctx, "++1", SpelMessage::NOT_ASSIGNABLE);
    expect_fail(&ctx, "1++", SpelMessage::NOT_ASSIGNABLE);
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__decrement01root() {
    let ctx = EvaluationContext::with_root(42);
    expect_fail(&ctx, "#this--", SpelMessage::NOT_ASSIGNABLE);
    assert_eq!(ctx.root_object(), Value::Int(42));
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__decrement02postfix() {
    step_all("--", -1);
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__decrement03() {
    let (ctx, _) = inc_ctx();
    expect_fail(&ctx, "m()--", SpelMessage::OPERAND_NOT_DECREMENTABLE);
    expect_fail(&ctx, "--m()", SpelMessage::OPERAND_NOT_DECREMENTABLE);
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__decrement04() {
    let ctx = EvaluationContext::with_root(42);
    expect_fail(&ctx, "--1", SpelMessage::NOT_ASSIGNABLE);
    expect_fail(&ctx, "1--", SpelMessage::NOT_ASSIGNABLE);
}

fn int_array_at(h: &Value, i: usize) -> Value {
    match field(h, "intArray") {
        Value::Array(a) => a.get(i).unwrap(),
        other => panic!("intArray: {other:?}"),
    }
}

#[test]
fn evaluation_tests__increment_and_decrement_tests__increment_and_decrement_together() {
    let (ctx, h) = inc_ctx();
    get_as(&ctx, "intArray[#root.index1++]++", types::integer());
    assert_eq!(field(&h, "index1"), Value::Int(3));
    assert_eq!(int_array_at(&h, 2), Value::Int(4));

    assert_eq!(
        get_as(&ctx, "intArray[#root.index1++]--", types::integer()),
        Value::Int(4)
    );
    assert_eq!(field(&h, "index1"), Value::Int(4));
    assert_eq!(int_array_at(&h, 3), Value::Int(3));

    assert_eq!(
        get_as(&ctx, "intArray[--#root.index1]++", types::integer()),
        Value::Int(3)
    );
    assert_eq!(field(&h, "index1"), Value::Int(3));
    assert_eq!(int_array_at(&h, 3), Value::Int(4));
}
