//! Ported from `org.springframework.expression.spel.OperatorTests` and `ast.OpPlusTests`.
#![allow(non_snake_case)]

mod common;

use std::any::Any;
use std::cmp::Ordering;
use std::sync::Arc;

use common::{T, bd, i, s, st, t, v};
use ultrafast_expression::{
    EvaluationContext, Function, JavaType, SpelExpressionParser, SpelMessage, SpelObject,
    SpelResult, TypeEntry, Value, convert::types,
};

const BOOLEAN: &str = "java.lang.Boolean";
const BIG_DECIMAL: &str = "java.math.BigDecimal";
const BIG_INTEGER: &str = "java.math.BigInteger";

/// Spring's `OperatorTests$BaseComparable` and subclasses (compare by id).
struct Comparable {
    class: &'static str,
    id: i32,
}

impl SpelObject for Comparable {
    fn type_name(&self) -> &str {
        self.class
    }
    fn compare_to(&self, other: &Value) -> Option<Ordering> {
        let Value::Object(o) = other else { return None };
        let o = o.as_any().downcast_ref::<Comparable>()?;
        Some(self.id.cmp(&o.id))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn op_t() -> T {
    let t = t();
    for name in ["SubComparable", "OtherSubComparable"] {
        let class: &'static str = Box::leak(
            format!("org.springframework.expression.spel.OperatorTests${name}").into_boxed_str(),
        );
        t.context.register_type(
            TypeEntry::new(JavaType::class(class)).constructor(move |args| {
                let id = match args {
                    [] => 0,
                    [Value::Int(i)] => *i,
                    _ => return None,
                };
                Some(Ok(Value::Object(Arc::new(Comparable { class, id }))))
            }),
        );
    }
    t
}

fn b(t: &T, cases: &[(&str, bool)]) {
    for (e, x) in cases {
        t.evaluate(e, v(*x), BOOLEAN);
    }
}

const SUB: &str = "new org.springframework.expression.spel.OperatorTests$SubComparable";
const OTHER: &str = "new org.springframework.expression.spel.OperatorTests$OtherSubComparable";

fn relational_cases(op: &str, expect: [bool; 13]) -> Vec<(String, bool)> {
    let exprs = [
        format!("new java.math.BigDecimal('5') {op} new java.math.BigDecimal('5')"),
        format!("new java.math.BigDecimal('3') {op} new java.math.BigDecimal('5')"),
        format!("new java.math.BigDecimal('5') {op} new java.math.BigDecimal('3')"),
        format!("3 {op} new java.math.BigDecimal('5')"),
        format!("new java.math.BigDecimal('3') {op} 5"),
        format!("3L {op} new java.math.BigDecimal('5')"),
        format!("3.0d {op} new java.math.BigDecimal('5')"),
        format!("3L {op} new java.math.BigDecimal('3.1')"),
        format!("3.0d {op} new java.math.BigDecimal('3.1')"),
        format!("3.0d {op} new java.math.BigDecimal('3.0')"),
        format!("'abc' {op} 'abc'"),
        format!("'abc' {op} 'def'"),
        format!("'def' {op} 'abc'"),
    ];
    exprs.into_iter().zip(expect).collect()
}

fn run(t: &T, cases: Vec<(String, bool)>) {
    for (e, x) in cases {
        t.evaluate(&e, v(x), BOOLEAN);
    }
}

#[test]
fn operator_tests__equal() {
    let t = op_t();
    for op in ["==", "eq", "EQ", "Eq"] {
        b(
            &t,
            &[
                (&format!("3 {op} 5"), false),
                (&format!("6 {op} 6"), true),
                (&format!("3.0f {op} 5.0f"), false),
                (&format!("3.0f {op} 3.0f"), true),
                (&format!("3.0f {op} 3.0d"), true),
                (&format!("10 {op} '10'"), false),
                (
                    &format!("'abc' {op} new java.lang.StringBuilder('abc')"),
                    true,
                ),
                (&format!("'abc' {op} null"), false),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    true, false, false, false, false, false, false, false, false, true, true,
                    false, false,
                ],
            ),
        );
    }
    b(
        &t,
        &[
            (&format!("{SUB}(0) == {OTHER}(0)"), true),
            (&format!("{SUB}(1) < {OTHER}(2)"), true),
            (&format!("{SUB}(2) > {OTHER}(1)"), true),
            (&format!("{SUB}() eq {OTHER}()"), true),
        ],
    );
}

#[test]
fn operator_tests__not_equal() {
    let t = op_t();
    for op in ["!=", "ne", "NE", "nE"] {
        b(
            &t,
            &[
                (&format!("3 {op} 5"), true),
                (&format!("6 {op} 6"), false),
                (&format!("3.0f {op} 5.0f"), true),
                (&format!("3.0f {op} 3.0f"), false),
                (&format!("3.0f {op} 3.0d"), false),
                (&format!("10 {op} '10'"), true),
                (
                    &format!("'abc' {op} new java.lang.StringBuilder('abc')"),
                    false,
                ),
                (&format!("'abc' {op} null"), true),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    false, true, true, true, true, true, true, true, true, false, false, true, true,
                ],
            ),
        );
    }
    b(
        &t,
        &[
            (&format!("{SUB}() != {OTHER}()"), false),
            (&format!("{SUB}() ne {OTHER}()"), false),
        ],
    );
}

#[test]
fn operator_tests__less_than() {
    let t = op_t();
    for op in ["<", "lt", "LT", "lT"] {
        b(
            &t,
            &[
                (&format!("5 {op} 5"), false),
                (&format!("3 {op} 5"), true),
                (&format!("5 {op} 3"), false),
                (&format!("3L {op} 5L"), true),
                (&format!("5L {op} 3L"), false),
                (&format!("3.0d {op} 5.0d"), true),
                (&format!("5.0d {op} 3.0d"), false),
                (
                    &format!("'abc' {op} new java.lang.StringBuilder('def')"),
                    true,
                ),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    false, true, false, true, true, true, true, true, true, false, false, true,
                    false,
                ],
            ),
        );
    }
}

#[test]
fn operator_tests__less_than_or_equal() {
    let t = op_t();
    for op in ["<=", "le", "LE", "Le"] {
        b(
            &t,
            &[
                (&format!("3 {op} 5"), true),
                (&format!("5 {op} 3"), false),
                (&format!("6 {op} 6"), true),
                (&format!("3L {op} 5L"), true),
                (&format!("5L {op} 3L"), false),
                (&format!("5L {op} 5L"), true),
                (&format!("3.0d {op} 5.0d"), true),
                (&format!("5.0d {op} 3.0d"), false),
                (&format!("5.0d {op} 5.0d"), true),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    true, true, false, true, true, true, true, true, true, true, true, true, false,
                ],
            ),
        );
    }
}

#[test]
fn operator_tests__greater_than() {
    let t = op_t();
    for op in [">", "gt", "GT", "gT"] {
        b(
            &t,
            &[
                (&format!("3 {op} 5"), false),
                (&format!("5 {op} 3"), true),
                (&format!("3L {op} 5L"), false),
                (&format!("5L {op} 3L"), true),
                (&format!("3.0d {op} 5.0d"), false),
                (&format!("5.0d {op} 3.0d"), true),
                (
                    &format!("'abc' {op} new java.lang.StringBuilder('def')"),
                    false,
                ),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    false, false, true, false, false, false, false, false, false, false, false,
                    false, true,
                ],
            ),
        );
    }
}

#[test]
fn operator_tests__greater_than_or_equal() {
    let t = op_t();
    for op in [">=", "ge", "GE", "gE"] {
        b(
            &t,
            &[
                (&format!("3 {op} 5"), false),
                (&format!("5 {op} 3"), true),
                (&format!("6 {op} 6"), true),
                (&format!("3L {op} 5L"), false),
                (&format!("5L {op} 3L"), true),
                (&format!("5L {op} 5L"), true),
                (&format!("3.0d {op} 5.0d"), false),
                (&format!("5.0d {op} 3.0d"), true),
                (&format!("5.0d {op} 5.0d"), true),
            ],
        );
        run(
            &t,
            relational_cases(
                op,
                [
                    true, false, true, false, false, false, false, false, false, true, true, false,
                    true,
                ],
            ),
        );
    }
}

#[test]
fn operator_tests__integer_literal() {
    t().evaluate("3", v(3), "java.lang.Integer");
}

#[test]
fn operator_tests__real_literal() {
    t().evaluate("3.5", v(3.5), "java.lang.Double");
}

#[test]
fn operator_tests__multiply_double_double_gives_double() {
    t().evaluate("3.0d * 5.0d", v(15.0), "java.lang.Double");
}

#[test]
fn operator_tests__mixed_operands_big_decimal() {
    let t = t();
    for (e, x) in [
        ("3 * new java.math.BigDecimal('5')", "15"),
        ("3L * new java.math.BigDecimal('5')", "15"),
        ("3.0d * new java.math.BigDecimal('5')", "15.0"),
        ("3 + new java.math.BigDecimal('5')", "8"),
        ("3L + new java.math.BigDecimal('5')", "8"),
        ("3.0d + new java.math.BigDecimal('5')", "8.0"),
        ("3 - new java.math.BigDecimal('5')", "-2"),
        ("3L - new java.math.BigDecimal('5')", "-2"),
        ("3.0d - new java.math.BigDecimal('5')", "-2.0"),
        ("3 / new java.math.BigDecimal('5')", "1"),
        ("3 / new java.math.BigDecimal('5.0')", "0.6"),
        ("3 / new java.math.BigDecimal('5.00')", "0.60"),
        ("3L / new java.math.BigDecimal('5.0')", "0.6"),
        ("3.0d / new java.math.BigDecimal('5.0')", "0.6"),
        ("5 % new java.math.BigDecimal('3')", "2"),
        ("3 % new java.math.BigDecimal('5')", "3"),
        ("3L % new java.math.BigDecimal('5')", "3"),
        ("3.0d % new java.math.BigDecimal('5')", "3.0"),
    ] {
        t.evaluate(e, v(bd(x)), BIG_DECIMAL);
    }
}

#[test]
fn operator_tests__math_operator_add02() {
    t().evaluate(
        "'hello' + ' ' + 'world'",
        s("hello world"),
        "java.lang.String",
    );
}

#[test]
fn operator_tests__math_operators_in_chains() {
    let t = t();
    t.evaluate("1+2+3", v(6), "java.lang.Integer");
    t.evaluate("2*3*4", v(24), "java.lang.Integer");
    t.evaluate("12-1-2", v(9), "java.lang.Integer");
}

#[test]
fn operator_tests__integer_arithmetic() {
    let t = t();
    t.evaluate("2 + 4", s("6"), "java.lang.Integer");
    t.evaluate("5 - 4", s("1"), "java.lang.Integer");
    t.evaluate("3 * 5", v(15), "java.lang.Integer");
    t.evaluate("3.2d * 5", v(16.0), "java.lang.Double");
    t.evaluate("3 * 5f", v(15f32), "java.lang.Float");
    t.evaluate("3 / 1", v(3), "java.lang.Integer");
    t.evaluate("3 % 2", v(1), "java.lang.Integer");
    for m in ["mod", "mOd", "Mod", "MOD"] {
        t.evaluate(&format!("3 {m} 2"), v(1), "java.lang.Integer");
    }
}

#[test]
fn operator_tests__plus() {
    let t = t();
    t.evaluate("7 + 2", s("9"), "java.lang.Integer");
    t.evaluate("3.0f + 5.0f", v(8f32), "java.lang.Float");
    t.evaluate("3.0d + 5.0d", v(8.0), "java.lang.Double");
    t.evaluate("3 + new java.math.BigDecimal('5')", v(bd("8")), BIG_DECIMAL);
    t.evaluate("5 + new Integer('37')", v(42), "java.lang.Integer");
    assert_eq!(t.parser.parse_raw("+3").unwrap().to_string_ast(), "+3");
    assert_eq!(
        t.parser.parse_raw("2+3").unwrap().to_string_ast(),
        "(2 + 3)"
    );
    t.evaluate("+5d", v(5.0), "java.lang.Double");
    t.evaluate("+5L", v(5i64), "java.lang.Long");
    t.evaluate("+5", v(5), "java.lang.Integer");
    t.evaluate("+new java.math.BigDecimal('5')", v(bd("5")), BIG_DECIMAL);
    t.evaluate_and_check_error(
        "+'abc'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
}

#[test]
fn operator_tests__minus() {
    let t = t();
    t.evaluate("'c' - 2", s("a"), "java.lang.String");
    t.evaluate("3.0f - 5.0f", v(-2f32), "java.lang.Float");
    t.evaluate_and_check_error(
        "'ab' - 2",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
    t.evaluate_and_check_error(
        "2-'ab'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
    assert_eq!(t.parser.parse_raw("-3").unwrap().to_string_ast(), "-3");
    assert_eq!(
        t.parser.parse_raw("2-3").unwrap().to_string_ast(),
        "(2 - 3)"
    );
    t.evaluate("-5d", v(-5.0), "java.lang.Double");
    t.evaluate("-5L", v(-5i64), "java.lang.Long");
    t.evaluate("-5", v(-5), "java.lang.Integer");
    t.evaluate("-new java.math.BigDecimal('5')", v(bd("-5")), BIG_DECIMAL);
    t.evaluate_and_check_error(
        "-'abc'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
}

#[test]
fn operator_tests__modulus() {
    let t = t();
    t.evaluate("3%2", v(1), "java.lang.Integer");
    t.evaluate("3L%2L", v(1i64), "java.lang.Long");
    t.evaluate("3.0f%2.0f", v(1f32), "java.lang.Float");
    t.evaluate("5.0d % 3.1d", v(5.0f64 % 3.1), "java.lang.Double");
    t.evaluate(
        "new java.math.BigDecimal('5') % new java.math.BigDecimal('3')",
        v(bd("2")),
        BIG_DECIMAL,
    );
    t.evaluate("new java.math.BigDecimal('5') % 3", v(bd("2")), BIG_DECIMAL);
    t.evaluate_and_check_error(
        "'abc'%'def'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
}

#[test]
fn operator_tests__divide() {
    let t = t();
    t.evaluate("3.0f / 5.0f", v(0.6f32), "java.lang.Float");
    t.evaluate("4L/2L", v(2i64), "java.lang.Long");
    t.evaluate("3.0f div 5.0f", v(0.6f32), "java.lang.Float");
    t.evaluate("4L DIV 2L", v(2i64), "java.lang.Long");
    t.evaluate("new java.math.BigDecimal('3') / 5", v(bd("1")), BIG_DECIMAL);
    t.evaluate(
        "new java.math.BigDecimal('3.0') / 5",
        v(bd("0.6")),
        BIG_DECIMAL,
    );
    t.evaluate(
        "new java.math.BigDecimal('3.00') / 5",
        v(bd("0.60")),
        BIG_DECIMAL,
    );
    t.evaluate(
        "new java.math.BigDecimal('3.00') / new java.math.BigDecimal('5.0000')",
        v(bd("0.6000")),
        BIG_DECIMAL,
    );
    t.evaluate_and_check_error(
        "'abc'/'def'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
}

#[test]
fn operator_tests__math_operator_divide_convert_to_double() {
    t().evaluate_as("8/4", Value::Double(2.0), types::double());
}

#[test]
fn operator_tests__math_operator_divide04_convert_to_float() {
    t().evaluate_as("8/4", Value::Float(2.0), types::float());
}

#[test]
fn operator_tests__doubles() {
    let t = t();
    b(
        &t,
        &[
            ("3.0d == 5.0d", false),
            ("3.0d == 3.0d", true),
            ("3.0d != 5.0d", true),
            ("3.0d != 3.0d", false),
        ],
    );
    t.evaluate("3.0d + 5.0d", v(8.0), "java.lang.Double");
    t.evaluate("3.0d - 5.0d", v(-2.0), "java.lang.Double");
    t.evaluate("3.0d * 5.0d", v(15.0), "java.lang.Double");
    t.evaluate("3.0d / 5.0d", v(0.6), "java.lang.Double");
    t.evaluate("6.0d % 3.5d", v(2.5), "java.lang.Double");
}

#[test]
fn operator_tests__big_decimals() {
    let t = t();
    t.evaluate("3 + new java.math.BigDecimal('5')", v(bd("8")), BIG_DECIMAL);
    t.evaluate(
        "3 - new java.math.BigDecimal('5')",
        v(bd("-2")),
        BIG_DECIMAL,
    );
    t.evaluate(
        "3 * new java.math.BigDecimal('5')",
        v(bd("15")),
        BIG_DECIMAL,
    );
    t.evaluate("3 / new java.math.BigDecimal('5')", v(bd("1")), BIG_DECIMAL);
    t.evaluate("5 % new java.math.BigDecimal('3')", v(bd("2")), BIG_DECIMAL);
    t.evaluate("new java.math.BigDecimal('5') % 3", v(bd("2")), BIG_DECIMAL);
    t.evaluate(
        "new java.math.BigDecimal('5') ^ 3",
        v(bd("125")),
        BIG_DECIMAL,
    );
}

#[test]
fn operator_tests__operator_names() {
    let p = SpelExpressionParser::new();
    for (e, name) in [
        ("1==3", "=="),
        ("1!=3", "!="),
        ("3/3", "/"),
        ("3+3", "+"),
        ("3-3", "-"),
        ("3<4", "<"),
        ("3<=4", "<="),
        ("3*4", "*"),
        ("3%4", "%"),
        ("3>=4", ">="),
        ("3 between 4", "between"),
        ("3 ^ 4", "^"),
    ] {
        assert_eq!(
            p.parse_raw(e).unwrap().ast().operator_name(),
            Some(name),
            "{e}"
        );
    }
}

#[test]
fn operator_tests__operator_overloading() {
    let t = t();
    t.evaluate_and_check_error(
        "'a' * '2'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
    t.evaluate_and_check_error(
        "'a' ^ '2'",
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        None,
        &[],
    );
}

#[test]
fn operator_tests__power() {
    let t = t();
    t.evaluate("3^2", v(9), "java.lang.Integer");
    t.evaluate("3.0d^2.0d", v(9.0), "java.lang.Double");
    t.evaluate("3L^2L", v(9i64), "java.lang.Long");
    t.evaluate("(2^32)^2", v(9223372036854775807i64), "java.lang.Long");
    t.evaluate(
        "new java.math.BigDecimal('5') ^ 3",
        v(bd("125")),
        BIG_DECIMAL,
    );
}

#[test]
fn operator_tests__mixed_operands_floats_and_doubles() {
    let t = t();
    t.evaluate("3.0d + 5.0f", v(8.0), "java.lang.Double");
    t.evaluate("3.0D - 5.0f", v(-2.0), "java.lang.Double");
    t.evaluate("3.0f * 5.0d", v(15.0), "java.lang.Double");
    t.evaluate("3.0f / 5.0D", v(0.6), "java.lang.Double");
    t.evaluate("5.0D % 3f", v(2.0), "java.lang.Double");
}

#[test]
fn operator_tests__mixed_operands_doubles_and_ints() {
    let t = t();
    t.evaluate("3.0d + 5", v(8.0), "java.lang.Double");
    t.evaluate("3.0D - 5", v(-2.0), "java.lang.Double");
    t.evaluate("3.0f * 5", v(15f32), "java.lang.Float");
    t.evaluate("6.0f / 2", v(3f32), "java.lang.Float");
    t.evaluate("6.0f / 4", v(1.5f32), "java.lang.Float");
    t.evaluate("5.0D % 3", v(2.0), "java.lang.Double");
    t.evaluate("5.5D % 3", v(2.5), "java.lang.Double");
}

#[test]
fn operator_tests__strings() {
    b(
        &t(),
        &[
            ("'abc' == 'abc'", true),
            ("'abc' == 'def'", false),
            ("'abc' != 'abc'", false),
            ("'abc' != 'def'", true),
        ],
    );
}

#[test]
fn operator_tests__string_repeat() {
    let t = t();
    t.evaluate("'' * 0", s(""), "java.lang.String");
    t.evaluate("'' * 2", s(""), "java.lang.String");
    t.evaluate("'abc' * 0", s(""), "java.lang.String");
    t.evaluate("'Abc' * 1", s("Abc"), "java.lang.String");
    t.evaluate("'Abc' * 2", s("AbcAbc"), "java.lang.String");
    t.evaluate("'Abc' * 3", s("AbcAbcAbc"), "java.lang.String");
    assert_eq!(t.value("'a' * 256").to_java_string().len(), 256);
    t.evaluate_as_and_check_error(
        "'a' * 257",
        types::string(),
        SpelMessage::MAX_REPEATED_TEXT_SIZE_EXCEEDED,
        Some(6),
        &[],
    );
    let repeat = i32::MAX / 2 + 1;
    t.evaluate_as_and_check_error(
        &format!("'ab' * {repeat}"),
        types::string(),
        SpelMessage::MAX_REPEATED_TEXT_SIZE_EXCEEDED,
        Some(7),
        &[],
    );
}

#[test]
fn operator_tests__string_repeat_with_negative_repeat_count() {
    t().evaluate_as_and_check_error(
        "'a' * -1",
        types::string(),
        SpelMessage::NEGATIVE_REPEATED_TEXT_COUNT,
        Some(4),
        &[i(-1)],
    );
}

fn text(n: usize) -> Value {
    Value::from("\0".repeat(n))
}

#[test]
fn operator_tests__string_concatenation() {
    let t = t();
    for (e, x) in [
        ("'' + ''", ""),
        ("'' + null", "null"),
        ("null + ''", "null"),
        ("'ab' + null", "abnull"),
        ("null + 'ab'", "nullab"),
        ("'ab' + 2", "ab2"),
        ("2 + 'ab'", "2ab"),
        ("'abc' + 'def'", "abcdef"),
    ] {
        t.evaluate(e, s(x), "java.lang.String");
    }
    let max = 100_000;
    let len = |e: &str| t.value(e).to_java_string().len();
    t.context.set_variable("text1", text(max));
    assert_eq!(len("#text1 + ''"), max);
    assert_eq!(len("'' + #text1"), max);
    t.context.set_variable("text1", text(max / 2));
    assert_eq!(len("#text1 + #text1"), max);
    let err = |e: &str, pos: i32| {
        t.evaluate_as_and_check_error(
            e,
            types::string(),
            SpelMessage::MAX_CONCATENATED_STRING_LENGTH_EXCEEDED,
            Some(pos),
            &[],
        )
    };
    t.context.set_variable("text1", text(max));
    t.context.set_variable("text2", text(max));
    err("#text1 + #text2", 7);
    t.context.set_variable("text1", text(max + 1));
    err("#text1 + ''", 7);
    err("#text1 + true", 7);
    err("'' + #text1", 3);
    err("true + #text1", 5);
    t.context.set_variable("text1", text(max - 1));
    err("#text1 + 'YZ'", 7);
    t.context.set_variable("text1", text(max / 2));
    t.context.set_variable("text2", text(max / 2 + 1));
    err("#text1 + #text2", 7);
    err("#text1 + #text2 + true", 7);
    err("#text1 + true + #text2", 14);
    err("true + #text1 + #text2", 14);
    err("#text2 + #text1", 7);
    err("#text2 + #text1 + true", 7);
    err("#text2 + true + #text1", 14);
    err("true + #text2 + #text1", 14);
    t.context.set_variable("text1", text(max / 3 + 1));
    err("#text1 + #text1 + #text1", 16);
    err("(#text1 + #text1) + #text1", 18);
    err("#text1 + (#text1 + #text1)", 7);
}

#[test]
fn operator_tests__longs() {
    let t = t();
    b(
        &t,
        &[
            ("3L == 4L", false),
            ("3L == 3L", true),
            ("3L != 4L", true),
            ("3L != 3L", false),
        ],
    );
    t.evaluate("3L * 50L", v(150i64), "java.lang.Long");
    t.evaluate("3L + 50L", v(53i64), "java.lang.Long");
    t.evaluate("3L - 50L", v(-47i64), "java.lang.Long");
}

#[test]
fn operator_tests__big_integers() {
    let t = t();
    let bi = |n: i64| v(Value::big_integer(n));
    t.evaluate("3 + new java.math.BigInteger('5')", bi(8), BIG_INTEGER);
    t.evaluate("3 - new java.math.BigInteger('5')", bi(-2), BIG_INTEGER);
    t.evaluate("3 * new java.math.BigInteger('5')", bi(15), BIG_INTEGER);
    t.evaluate("3 / new java.math.BigInteger('5')", bi(0), BIG_INTEGER);
    t.evaluate("5 % new java.math.BigInteger('3')", bi(2), BIG_INTEGER);
    t.evaluate("new java.math.BigInteger('5') % 3", bi(2), BIG_INTEGER);
    t.evaluate("new java.math.BigInteger('5') ^ 3", bi(125), BIG_INTEGER);
}

#[test]
fn operator_tests__big_int_function() {
    let ctx = EvaluationContext::standard();
    ctx.register_function(
        "bigInt",
        Function::method("valueOf", vec![JavaType::primitive("long")], |a| {
            Ok(Value::big_integer(a[0].long_value().unwrap_or(0)))
        }),
    );
    let r = SpelExpressionParser::new()
        .parse_expression("3 + #bigInt(5)")
        .unwrap()
        .get_value_as(&ctx, &types::big_integer())
        .unwrap();
    assert_eq!(r, Value::big_integer(8));
}

// ------------------------------------------------------------------ OpPlusTests

fn eval_plus(e: &str) -> SpelResult<Value> {
    SpelExpressionParser::new()
        .parse_raw(e)
        .unwrap()
        .get_value()
}

#[test]
fn op_plus_tests__unary_plus_with_string_literal() {
    assert!(eval_plus("+'word'").unwrap_err().message_code().is_some());
}

#[test]
fn op_plus_tests__unary_plus_with_integer_operand() {
    assert_eq!(eval_plus("+123").unwrap(), Value::Int(123));
}

#[test]
fn op_plus_tests__unary_plus_with_long_operand() {
    assert_eq!(eval_plus("+123L").unwrap(), Value::Long(123));
}

#[test]
fn op_plus_tests__unary_plus_with_real_operand() {
    assert_eq!(eval_plus("+123.00").unwrap(), Value::Double(123.0));
}

#[test]
fn op_plus_tests__binary_plus_with_integer_operands() {
    let r = eval_plus("123 + 456").unwrap();
    assert_eq!(r.class_name(), "java.lang.Integer");
    assert_eq!(r, Value::Int(579));
}

#[test]
fn op_plus_tests__binary_plus_with_long_operands() {
    let r = eval_plus("123L + 456L").unwrap();
    assert_eq!(r.class_name(), "java.lang.Long");
    assert_eq!(r, Value::Long(579));
}

#[test]
fn op_plus_tests__binary_plus_with_real_operands() {
    let r = eval_plus("123.00 + 456.00").unwrap();
    assert_eq!(r.class_name(), "java.lang.Double");
    assert_eq!(r, Value::Double(579.0));
}

#[test]
fn op_plus_tests__binary_plus_with_string_operands() {
    assert_eq!(
        eval_plus("\"foo\" + \"bar\"").unwrap(),
        Value::from("foobar")
    );
}

#[test]
fn op_plus_tests__binary_plus_with_left_string_operand() {
    assert_eq!(
        eval_plus("\"number is \" + 123L").unwrap(),
        Value::from("number is 123")
    );
}

#[test]
fn op_plus_tests__binary_plus_with_right_string_operand() {
    assert_eq!(
        eval_plus("123L + \" is a number\"").unwrap(),
        Value::from("123 is a number")
    );
}

#[allow(dead_code)]
fn _unused() {
    let _ = st("");
}
