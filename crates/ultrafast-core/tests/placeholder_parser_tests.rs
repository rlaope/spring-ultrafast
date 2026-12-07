//! Ported from Spring's `PlaceholderParserTests` and `PropertyPlaceholderHelperTests`.
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::collections::HashMap;

use ultrafast_core::{PlaceholderParser, PropertyPlaceholderHelper};

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// A resolver that records every lookup (Spring's Mockito `verifyPlaceholderResolutions`).
struct Recorder {
    props: HashMap<String, String>,
    calls: RefCell<Vec<String>>,
}

impl Recorder {
    fn new(pairs: &[(&str, &str)]) -> Self {
        Recorder {
            props: map(pairs),
            calls: RefCell::new(Vec::new()),
        }
    }
    fn resolve(&self, k: &str) -> Option<String> {
        self.calls.borrow_mut().push(k.to_string());
        self.props.get(k).cloned()
    }
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

fn only_placeholder() -> PlaceholderParser {
    PlaceholderParser::new("${", "}", None, None, true)
}

fn default_value() -> PlaceholderParser {
    PlaceholderParser::new("${", "}", Some(":"), None, true)
}

fn escaped() -> PlaceholderParser {
    PlaceholderParser::new("${", "}", Some(":"), Some('\\'), true)
}

fn strict() -> PlaceholderParser {
    PlaceholderParser::new("${", "}", Some(":"), None, false)
}

fn check(parser: &PlaceholderParser, props: &HashMap<String, String>, cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        let got = parser
            .replace_placeholders(text, &|k| props.get(k).cloned())
            .unwrap();
        assert_eq!(&got, expected, "{text}");
    }
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__placeholder_is_replaced() {
    let props = map(&[
        ("firstName", "John"),
        ("nested0", "first"),
        ("nested1", "Name"),
    ]);
    check(
        &only_placeholder(),
        &props,
        &[
            ("${firstName}", "John"),
            ("$${firstName}", "$John"),
            ("}${firstName}", "}John"),
            ("${firstName}$", "John$"),
            ("${firstName}}", "John}"),
            ("${firstName} ${firstName}", "John John"),
            ("First name: ${firstName}", "First name: John"),
            ("${firstName} is the first name", "John is the first name"),
            ("${first${nested1}}", "John"),
            ("${${nested0}${nested1}}", "John"),
        ],
    );
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__nested_placeholders_are_replaced() {
    let props = map(&[
        ("p1", "v1"),
        ("p2", "v2"),
        ("p3", "${p1}:${p2}"),
        ("p4", "${p3}"),
        ("p5", "${p1}:${p2}:${bogus}"),
    ]);
    check(
        &only_placeholder(),
        &props,
        &[
            ("${p1}:${p2}", "v1:v2"),
            ("${p3}", "v1:v2"),
            ("${p4}", "v1:v2"),
            ("${p5}", "v1:v2:${bogus}"),
            ("${p0${p0}}", "${p0${p0}}"),
        ],
    );
}

fn run(parser: &PlaceholderParser, r: &Recorder, text: &str) -> String {
    parser
        .replace_placeholders(text, &|k| r.resolve(k))
        .unwrap()
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__parse_with_single_placeholder() {
    let r = Recorder::new(&[("firstName", "John")]);
    assert_eq!(run(&only_placeholder(), &r, "${firstName}"), "John");
    assert_eq!(r.calls(), ["firstName"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__parse_with_placeholder_and_prefix_text() {
    let r = Recorder::new(&[("firstName", "John")]);
    assert_eq!(
        run(&only_placeholder(), &r, "This is ${firstName}"),
        "This is John"
    );
    assert_eq!(r.calls(), ["firstName"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__parse_with_multiple_placeholders_and_text() {
    let r = Recorder::new(&[("firstName", "John"), ("lastName", "Smith")]);
    assert_eq!(
        run(&only_placeholder(), &r, "User: ${firstName} - ${lastName}."),
        "User: John - Smith."
    );
    assert_eq!(r.calls(), ["firstName", "lastName"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__parse_with_nested_placeholder_in_key() {
    let r = Recorder::new(&[("nested", "Name"), ("firstName", "John")]);
    assert_eq!(run(&only_placeholder(), &r, "${first${nested}}"), "John");
    assert_eq!(r.calls(), ["nested", "firstName"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__parse_with_multiple_nested_placeholders_in_key()
 {
    let r = Recorder::new(&[
        ("nested0", "first"),
        ("nested1", "Name"),
        ("firstName", "John"),
    ]);
    assert_eq!(
        run(&only_placeholder(), &r, "${${nested0}${nested1}}"),
        "John"
    );
    assert_eq!(r.calls(), ["nested0", "nested1", "firstName"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__placeholder_value_containing_separator_is_handled_as_is()
 {
    let r = Recorder::new(&[("my:test", "value")]);
    assert_eq!(run(&only_placeholder(), &r, "${my:test}"), "value");
    assert_eq!(r.calls(), ["my:test"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__placeholders_without_escape_char_are_not_escaped()
 {
    let r = Recorder::new(&[("p1", "v1"), ("p2", "v2"), ("p3", "v3"), ("p4", "v4")]);
    let p = only_placeholder();
    assert_eq!(run(&p, &r, "\\${p1}"), "\\v1");
    assert_eq!(run(&p, &r, "\\\\${p2}"), "\\\\v2");
    assert_eq!(run(&p, &r, "\\${p3}\\"), "\\v3\\");
    assert_eq!(run(&p, &r, "a\\${p4}\\z"), "a\\v4\\z");
    assert_eq!(r.calls(), ["p1", "p2", "p3", "p4"]);
}

#[test]
fn placeholder_parser_tests__only_placeholder_tests__text_with_invalid_placeholder_syntax_is_merged()
 {
    let text = "test${of${with${and${";
    let got = only_placeholder()
        .replace_placeholders(text, &|_| panic!("must not resolve"))
        .unwrap();
    assert_eq!(got, text);
}

#[test]
fn placeholder_parser_tests__default_value_tests__placeholder_is_replaced() {
    let props = map(&[
        ("firstName", "John"),
        ("nested0", "first"),
        ("nested1", "Name"),
    ]);
    check(
        &default_value(),
        &props,
        &[
            ("${invalid:John}", "John"),
            ("${first${invalid:Name}}", "John"),
            ("${invalid:${firstName}}", "John"),
            ("${invalid:${${nested0}${nested1}}}", "John"),
            ("${invalid:$${firstName}}", "$John"),
            ("${invalid: }${firstName}", " John"),
            ("${invalid:}", ""),
            ("${:}", ""),
        ],
    );
}

#[test]
fn placeholder_parser_tests__default_value_tests__nested_placeholders_are_replaced() {
    let props = map(&[
        ("p1", "v1"),
        ("p2", "v2"),
        ("p3", "${p1}:${p2}"),
        ("p4", "${p3}"),
        ("p5", "${p1}:${p2}:${bogus}"),
        ("p6", "${p1}:${p2}:${bogus:def}"),
    ]);
    check(
        &default_value(),
        &props,
        &[
            ("${p6}", "v1:v2:def"),
            ("${p6:not-used}", "v1:v2:def"),
            ("${p6:${invalid}}", "v1:v2:def"),
            ("${invalid:${p1}:${p2}}", "v1:v2"),
            ("${invalid:${p3}}", "v1:v2"),
            ("${invalid:${p4}}", "v1:v2"),
            ("${invalid:${p5}}", "v1:v2:${bogus}"),
            ("${invalid:${p6}}", "v1:v2:def"),
        ],
    );
}

#[test]
fn placeholder_parser_tests__default_value_tests__placeholders_with_exact_match_are_considered() {
    let props = map(&[
        ("prefix://my-service", "example-service"),
        ("px", "prefix"),
        ("p1", "${prefix://my-service}"),
    ]);
    check(
        &default_value(),
        &props,
        &[
            ("${prefix://my-service}", "example-service"),
            ("${p1}", "example-service"),
        ],
    );
}

#[test]
fn placeholder_parser_tests__default_value_tests__parse_with_key_equals_to_text() {
    let r = Recorder::new(&[("firstName", "Steve")]);
    assert_eq!(run(&default_value(), &r, "${firstName}"), "Steve");
    assert_eq!(r.calls(), ["firstName"]);
}

#[test]
fn placeholder_parser_tests__default_value_tests__parse_with_hardcoded_fallback() {
    let r = Recorder::new(&[]);
    assert_eq!(run(&default_value(), &r, "${firstName:Steve}"), "Steve");
    assert_eq!(r.calls(), ["firstName:Steve", "firstName"]);
}

#[test]
fn placeholder_parser_tests__default_value_tests__parse_with_nested_placeholder_in_key_using_fallback()
 {
    let r = Recorder::new(&[("firstName", "John")]);
    assert_eq!(run(&default_value(), &r, "${first${invalid:Name}}"), "John");
    assert_eq!(r.calls(), ["invalid:Name", "invalid", "firstName"]);
}

#[test]
fn placeholder_parser_tests__default_value_tests__parse_with_fallback_using_placeholder() {
    let r = Recorder::new(&[("firstName", "John")]);
    assert_eq!(run(&default_value(), &r, "${invalid:${firstName}}"), "John");
    assert_eq!(r.calls(), ["invalid", "firstName"]);
}

#[test]
fn placeholder_parser_tests__escaped_tests__escaped_placeholder_is_not_replaced() {
    let props = map(&[
        ("firstName", "John"),
        ("${test}", "John"),
        ("p1", "v1"),
        ("p2", "\\${p1:default}"),
        ("p3", "${p2}"),
        ("p4", "adc${p0:\\${p1}}"),
        ("p5", "adc${\\${p0}:${p1}}"),
        ("p6", "adc${p0:def\\${p1}}"),
        ("p7", "adc\\${"),
    ]);
    check(
        &escaped(),
        &props,
        &[
            ("\\${firstName}", "${firstName}"),
            ("First name: \\${firstName}", "First name: ${firstName}"),
            ("$\\${firstName}", "$${firstName}"),
            ("\\}${firstName}", "\\}John"),
            ("${\\${test}}", "John"),
            ("${p2}", "${p1:default}"),
            ("${p3}", "${p1:default}"),
            ("${p4}", "adc${p1}"),
            ("${p5}", "adcv1"),
            ("${p6}", "adcdef${p1}"),
            ("${p7}", "adc\\${"),
            ("DOMAIN\\\\${user.name}", "DOMAIN\\${user.name}"),
            ("triple\\\\\\${backslash}", "triple\\\\${backslash}"),
            (
                "start\\${prop1}middle\\${prop2}end",
                "start${prop1}middle${prop2}end",
            ),
        ],
    );
}

#[test]
fn placeholder_parser_tests__escaped_tests__escaped_separator_is_not_replaced() {
    let props = map(&[("first:Name", "John")]);
    check(
        &escaped(),
        &props,
        &[
            ("${first\\:Name}", "John"),
            ("${last\\:Name}", "${last:Name}"),
        ],
    );
}

#[test]
fn placeholder_parser_tests__escaped_tests__escaped_separator_in_nested_placeholder_is_not_replaced()
 {
    let props = map(&[
        ("app.environment", "qa"),
        ("app.service", "protocol"),
        ("protocol://host/qa/name", "protocol://example.com/qa/name"),
        ("service/host/qa/name", "https://example.com/qa/name"),
        (
            "service/host/qa/name:value",
            "https://example.com/qa/name-value",
        ),
    ]);
    check(
        &escaped(),
        &props,
        &[
            (
                "${protocol\\://host/${app.environment}/name}",
                "protocol://example.com/qa/name",
            ),
            (
                "${${app.service}\\://host/${app.environment}/name}",
                "protocol://example.com/qa/name",
            ),
            (
                "${service/host/${app.environment}/name:\\value}",
                "https://example.com/qa/name",
            ),
            (
                "${service/host/${name\\:value}/}",
                "${service/host/${name:value}/}",
            ),
        ],
    );
}

#[test]
fn placeholder_parser_tests__exception_tests__text_with_circular_reference() {
    let props = map(&[("pL", "${pR}"), ("pR", "${pL}")]);
    let err = strict()
        .replace_placeholders("${pL}", &|k| props.get(k).cloned())
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Circular placeholder reference 'pL' in value \"${pL}\" <-- \"${pR}\" <-- \"${pL}\""
    );
}

#[test]
fn placeholder_parser_tests__exception_tests__unresolvable_placeholder_is_reported() {
    let err = strict()
        .replace_placeholders("X${bogus}Z", &|_| None)
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Could not resolve placeholder 'bogus' in value \"X${bogus}Z\""
    );
    assert_eq!(err.placeholder(), "bogus");
}

#[test]
fn placeholder_parser_tests__exception_tests__unresolvable_placeholder_in_nested_placeholder_is_reported_with_chain()
 {
    let props = map(&[("p1", "v1"), ("p2", "v2"), ("p3", "${p1}:${p2}:${bogus}")]);
    let err = strict()
        .replace_placeholders("${p3}", &|k| props.get(k).cloned())
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Could not resolve placeholder 'bogus' in value \"${p1}:${p2}:${bogus}\" <-- \"${p3}\""
    );
}

// ---------------------------------------------------------------- PropertyPlaceholderHelperTests

fn helper() -> PropertyPlaceholderHelper {
    PropertyPlaceholderHelper::new("${", "}")
}

#[test]
fn property_placeholder_helper_tests__with_properties() {
    let props = map(&[("foo", "bar")]);
    assert_eq!(
        helper()
            .replace_placeholders_map("foo=${foo}", &props)
            .unwrap(),
        "foo=bar"
    );
}

#[test]
fn property_placeholder_helper_tests__with_multiple_properties() {
    let props = map(&[("foo", "bar"), ("bar", "baz")]);
    assert_eq!(
        helper()
            .replace_placeholders_map("foo=${foo},bar=${bar}", &props)
            .unwrap(),
        "foo=bar,bar=baz"
    );
}

#[test]
fn property_placeholder_helper_tests__recurse_in_property() {
    let props = map(&[("bar", "${baz}"), ("baz", "bar")]);
    assert_eq!(
        helper()
            .replace_placeholders_map("foo=${bar}", &props)
            .unwrap(),
        "foo=bar"
    );
}

#[test]
fn property_placeholder_helper_tests__recurse_in_placeholder() {
    let props = map(&[("bar", "bar"), ("inner", "ar")]);
    assert_eq!(
        helper()
            .replace_placeholders_map("foo=${b${inner}}", &props)
            .unwrap(),
        "foo=bar"
    );
    let props = map(&[
        ("top", "${child}+${child}"),
        ("child", "${${differentiator}.grandchild}"),
        ("differentiator", "first"),
        ("first.grandchild", "actualValue"),
    ]);
    assert_eq!(
        helper().replace_placeholders_map("${top}", &props).unwrap(),
        "actualValue+actualValue"
    );
}

#[test]
fn property_placeholder_helper_tests__with_resolver() {
    let got = helper()
        .replace_placeholders("foo=${foo}", &|k| (k == "foo").then(|| "bar".to_string()))
        .unwrap();
    assert_eq!(got, "foo=bar");
}

#[test]
fn property_placeholder_helper_tests__unresolved_placeholder_is_ignored() {
    let props = map(&[("foo", "bar")]);
    assert_eq!(
        helper()
            .replace_placeholders_map("foo=${foo},bar=${bar}", &props)
            .unwrap(),
        "foo=bar,bar=${bar}"
    );
}

#[test]
fn property_placeholder_helper_tests__unresolved_placeholder_as_error() {
    let props = map(&[("foo", "bar")]);
    let h = PropertyPlaceholderHelper::with("${", "}", None, None, false);
    assert!(
        h.replace_placeholders_map("foo=${foo},bar=${bar}", &props)
            .is_err()
    );
}

fn default_helper() -> PropertyPlaceholderHelper {
    PropertyPlaceholderHelper::with("${", "}", Some(":"), None, true)
}

#[test]
fn property_placeholder_helper_tests__default_value_tests__default_value_is_applied() {
    let props = map(&[("one", "1"), ("two", "2")]);
    for (text, value) in [
        ("${invalid:test}", "test"),
        ("${invalid:${one}}", "1"),
        ("${invalid:${one}${two}}", "12"),
        ("${invalid:${one}:${two}}", "1:2"),
        ("${invalid:${also_invalid:test}}", "test"),
        ("${invalid:${also_invalid:${one}}}", "1"),
    ] {
        assert_eq!(
            default_helper()
                .replace_placeholders_map(text, &props)
                .unwrap(),
            value,
            "{text}"
        );
    }
}

#[test]
fn property_placeholder_helper_tests__default_value_tests__default_value_is_not_evaluated_early() {
    let r = Recorder::new(&[("one", "1")]);
    let got = default_helper()
        .replace_placeholders("This is ${one:or${two}}", &|k| r.resolve(k))
        .unwrap();
    assert_eq!(got, "This is 1");
    assert!(r.calls().contains(&"one".to_string()));
    assert!(!r.calls().contains(&"two".to_string()));
}

#[test]
fn property_placeholder_helper_tests__default_value_tests__placeholders_with_exact_match_are_considered()
 {
    let props = map(&[
        ("prefix://my-service", "example-service"),
        ("px", "prefix"),
        ("p1", "${prefix://my-service}"),
    ]);
    for (text, expected) in [
        ("${prefix://my-service}", "example-service"),
        ("${p1}", "example-service"),
    ] {
        assert_eq!(
            default_helper()
                .replace_placeholders_map(text, &props)
                .unwrap(),
            expected
        );
    }
}
