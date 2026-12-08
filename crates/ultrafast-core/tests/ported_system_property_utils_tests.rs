//! Ported from `org.springframework.util.SystemPropertyUtilsTests`.
//!
//! Rust has no JVM system properties; `SystemPropertyUtils.resolvePlaceholders` is the standard
//! placeholder parser (`${`, `}`, `:`, `\`) over a property map, and `replaceFromEnv` uses the
//! environment's `systemEnvironment` source.
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_core::{PlaceholderParser, StandardEnvironment};

fn resolve(text: &str, props: &[(&str, &str)], ignore: bool) -> Result<String, String> {
    let map: HashMap<String, String> = props
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    PlaceholderParser::standard(ignore)
        .replace_placeholders(text, &|k| map.get(k).cloned())
        .map_err(|e| e.to_string())
}

#[test]
fn system_property_utils_tests__replace_from_system_property() {
    assert_eq!(
        resolve("${test.prop}", &[("test.prop", "bar")], false).unwrap(),
        "bar"
    );
}

#[test]
fn system_property_utils_tests__replace_from_system_property_with_default() {
    assert_eq!(
        resolve("${test.prop:foo}", &[("test.prop", "bar")], false).unwrap(),
        "bar"
    );
}

#[test]
fn system_property_utils_tests__replace_from_system_property_with_expression_default() {
    assert_eq!(
        resolve("${test.prop:#{foo.bar}}", &[("test.prop", "bar")], false).unwrap(),
        "bar"
    );
}

#[test]
fn system_property_utils_tests__replace_from_system_property_with_expression_containing_default() {
    assert_eq!(
        resolve("${test.prop:Y#{foo.bar}X}", &[("test.prop", "bar")], false).unwrap(),
        "bar"
    );
}

#[test]
fn system_property_utils_tests__replace_with_default() {
    assert_eq!(resolve("${test.prop:foo}", &[], false).unwrap(), "foo");
}

#[test]
fn system_property_utils_tests__replace_with_expression_default() {
    assert_eq!(
        resolve("${test.prop:#{foo.bar}}", &[], false).unwrap(),
        "#{foo.bar}"
    );
}

#[test]
fn system_property_utils_tests__replace_with_expression_containing_default() {
    assert_eq!(
        resolve("${test.prop:Y#{foo.bar}X}", &[], false).unwrap(),
        "Y#{foo.bar}X"
    );
}

#[test]
fn system_property_utils_tests__replace_with_no_default() {
    let err = resolve("${test.prop}", &[], false).unwrap_err();
    assert!(
        err.contains("Could not resolve placeholder 'test.prop'"),
        "{err}"
    );
}

#[test]
fn system_property_utils_tests__replace_with_no_default_ignored() {
    assert_eq!(resolve("${test.prop}", &[], true).unwrap(), "${test.prop}");
}

#[test]
fn system_property_utils_tests__replace_with_empty_default() {
    assert_eq!(resolve("${test.prop:}", &[], false).unwrap(), "");
}

#[test]
fn system_property_utils_tests__recursive_from_system_property() {
    assert_eq!(
        resolve(
            "${test.prop}",
            &[("test.prop", "foo=${bar}"), ("bar", "baz")],
            false
        )
        .unwrap(),
        "foo=baz"
    );
}

#[test]
fn system_property_utils_tests__replace_from_env() {
    let env = StandardEnvironment::new();
    let path = std::env::var("PATH").expect("PATH is set for cargo test");
    assert_eq!(env.resolve_required_placeholders("${PATH}").unwrap(), path);
}
