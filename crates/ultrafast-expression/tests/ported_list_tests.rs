//! Ported from `org.springframework.expression.spel.ListTests`.
#![allow(non_snake_case)]

mod common;

use common::{s, t};
use ultrafast_expression::{ExceptionKind, SpelExpressionParser, SpelMessage};

const UNMODIFIABLE: &str = "java.util.Collections$UnmodifiableRandomAccessList";
const ARRAY_LIST: &str = "java.util.ArrayList";
const BOOLEAN: &str = "java.lang.Boolean";

#[test]
fn list_tests__inline_list_creation() {
    let t = t();
    t.evaluate("{1, 2, 3, 4, 5}", s("[1, 2, 3, 4, 5]"), UNMODIFIABLE);
    t.evaluate("{'abc', 'xyz'}", s("[abc, xyz]"), UNMODIFIABLE);
    t.evaluate("{}", s("[]"), UNMODIFIABLE);
    t.evaluate("{'abc'=='xyz'}", s("[false]"), ARRAY_LIST);
}

#[test]
fn list_tests__inline_list_and_nesting() {
    let t = t();
    t.evaluate(
        "{{1,2,3},{4,5,6}}",
        s("[[1, 2, 3], [4, 5, 6]]"),
        UNMODIFIABLE,
    );
    t.evaluate(
        "{{1,'2',3},{4,{'a','b'},5,6}}",
        s("[[1, 2, 3], [4, [a, b], 5, 6]]"),
        UNMODIFIABLE,
    );
}

#[test]
fn list_tests__inline_list_error() {
    t().parse_and_check_error("{'abc'", SpelMessage::OOD, None, &[]);
}

#[test]
fn list_tests__inline_list_and_instanceof_operator() {
    t().evaluate(
        "{1, 2, 3, 4, 5} instanceof T(java.util.List)",
        s("true"),
        BOOLEAN,
    );
}

#[test]
fn list_tests__inline_list_and_between_operator_for_integers() {
    let t = t();
    for (e, r) in [
        ("1 between {1,5}", "true"),
        ("3 between {1,5}", "true"),
        ("5 between {1,5}", "true"),
        ("0 between {1,5}", "false"),
        ("8 between {1,5}", "false"),
    ] {
        t.evaluate(e, s(r), BOOLEAN);
    }
}

#[test]
fn list_tests__inline_list_and_between_operator_for_strings() {
    let t = t();
    for (e, r) in [
        ("'a' between {'a', 'c'}", "true"),
        ("'b' between {'a', 'c'}", "true"),
        ("'c' between {'a', 'c'}", "true"),
        ("'z' between {'a', 'c'}", "false"),
        ("'efg' between {'abc', 'xyz'}", "true"),
    ] {
        t.evaluate(e, s(r), BOOLEAN);
    }
}

#[test]
fn list_tests__inline_list_and_between_operator_for_big_decimals() {
    let t = t();
    let one_to_five = "{new java.math.BigDecimal('1'),new java.math.BigDecimal('5')}";
    for (n, r) in [("1", "true"), ("3", "true"), ("5", "true"), ("8", "false")] {
        let e = format!("new java.math.BigDecimal('{n}') between {one_to_five}");
        let e: &'static str = Box::leak(e.into_boxed_str());
        t.evaluate(e, s(r), BOOLEAN);
    }
}

#[test]
fn list_tests__inline_list_and_between_operator_with_non_matching_types() {
    t().evaluate_and_check_error(
        "'abc' between {5,7}",
        SpelMessage::NOT_COMPARABLE,
        Some(6),
        &[],
    );
}

#[test]
fn list_tests__projection_on_list() {
    t().evaluate(
        "listOfNumbersUpToTen.![#this<5?'y':'n']",
        s("[y, y, y, y, n, n, n, n, n, n]"),
        ARRAY_LIST,
    );
}

#[test]
fn list_tests__projection_on_inline_list() {
    let t = t();
    t.evaluate(
        "{1,2,3,4,5,6}.![#this>3]",
        s("[false, false, false, true, true, true]"),
        ARRAY_LIST,
    );
    t.evaluate(
        "{1,2,3,4,5,6,7,8,9,10}.![#this<5?'y':'n']",
        s("[y, y, y, y, n, n, n, n, n, n]"),
        ARRAY_LIST,
    );
}

#[test]
fn list_tests__selection_on_inline_list() {
    let t = t();
    t.evaluate("{1,2,3,4,5,6}.?[#this>3]", s("[4, 5, 6]"), ARRAY_LIST);
    t.evaluate(
        "{1,2,3,4,5,6,7,8,9,10}.?[#isEven(#this) == 'y']",
        s("[2, 4, 6, 8, 10]"),
        ARRAY_LIST,
    );
}

#[test]
fn list_tests__selection_on_list_with_non_boolean_selection_criteria() {
    t().evaluate_and_check_error(
        "listOfNumbersUpToTen.?['nonboolean']",
        SpelMessage::RESULT_OF_SELECTION_CRITERIA_IS_NOT_BOOLEAN,
        None,
        &[],
    );
}

#[test]
fn list_tests__select_first_on_list() {
    t().evaluate(
        "listOfNumbersUpToTen.^[#isEven(#this) == 'y']",
        s("2"),
        "java.lang.Integer",
    );
}

#[test]
fn list_tests__select_last_on_list() {
    t().evaluate(
        "listOfNumbersUpToTen.$[#isEven(#this) == 'y']",
        s("10"),
        "java.lang.Integer",
    );
}

#[test]
fn list_tests__set_construction_with_inline_list() {
    t().evaluate(
        "new java.util.HashSet().addAll({'a','b','c'})",
        s("true"),
        BOOLEAN,
    );
}

#[test]
fn list_tests__constant_representation() {
    let parser = SpelExpressionParser::new();
    for (e, constant) in [
        ("{1,2,3,4,5}", true),
        ("{'abc'}", true),
        ("{}", true),
        ("{#a,2,3}", false),
        ("{1,2,Integer.valueOf(4)}", false),
        ("{1,2,{#a}}", false),
    ] {
        let expr = parser.parse_raw(e).unwrap();
        let ast = expr.ast();
        assert!(
            matches!(
                ast.kind,
                ultrafast_expression::ast::NodeKind::InlineList { .. }
            ),
            "{e} should be an InlineList, was {}",
            ast.to_string_ast()
        );
        assert_eq!(ast.is_constant(), constant, "isConstant of {e}");
    }
}

#[test]
fn list_tests__inline_list_writing() {
    let t = t();
    let err = t
        .parser
        .parse_expression("{1, 2, 3, 4, 5}[0]=6")
        .unwrap()
        .get_value_in(&t.context)
        .expect_err("writing into an inline list");
    assert_eq!(err.kind(), &ExceptionKind::UnsupportedOperation);
}
