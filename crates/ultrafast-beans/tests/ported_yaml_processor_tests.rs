//! Ported from `org.springframework.beans.factory.config.YamlProcessorTests` and
//! `YamlPropertiesFactoryBeanTests`.
//!
//! ultrafast's YAML flattening lives in `ultrafast_core::env::parse_yaml` (Spring:
//! `YamlProcessor#getFlattenedMap` / `YamlPropertiesFactoryBean#getObject` for a single
//! resource). It returns the flattened `(key, value)` pairs in document order, later documents
//! overriding earlier ones; null values are flattened to `""`.
#![allow(non_snake_case)]

use ultrafast_core::env::parse_yaml;

fn props(yaml: &str) -> Vec<(String, String)> {
    parse_yaml(yaml).unwrap()
}

fn get<'a>(p: &'a [(String, String)], key: &str) -> Option<&'a str> {
    p.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

// ------------------------------------------------------------------ YamlProcessorTests

#[test]
fn yaml_processor_tests__array_converted_to_indexed_bean_reference() {
    let p = props("foo: bar\nbar: [1,2,3]");
    assert_eq!(p.len(), 4);
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "bar[0]"), Some("1"));
    assert_eq!(get(&p, "bar[1]"), Some("2"));
    assert_eq!(get(&p, "bar[2]"), Some("3"));
}

#[test]
fn yaml_processor_tests__map_converted_to_indexed_bean_reference() {
    let p = props("foo: bar\nbar:\n spam: bucket");
    assert_eq!(get(&p, "bar.spam"), Some("bucket"));
    assert_eq!(p.len(), 2);
}

#[test]
fn yaml_processor_tests__flattened_map_is_same_as_properties_but_ordered() {
    let p = props("cat: dog\nfoo: bar\nbar:\n spam: bucket");
    assert_eq!(p.len(), 3);
    assert_eq!(get(&p, "bar.spam"), Some("bucket"));
    let keys: Vec<&str> = p.iter().map(|(k, _)| k.as_str()).collect();
    // The flattened map retains the order from the input.
    assert_eq!(keys, ["cat", "foo", "bar.spam"]);
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(sorted, ["bar.spam", "cat", "foo"]);
}

#[test]
fn yaml_processor_tests__bad_resource() {
    assert!(parse_yaml("foo: bar\ncd\nspam:\n  foo: baz").is_err());
}

#[test]
fn yaml_processor_tests__bad_document_start() {
    assert!(parse_yaml("foo # a document\nbar: baz").is_err());
}

#[test]
fn yaml_processor_tests__process_and_flatten_with_included_blank_string() {
    let p = props("avalue: value\nanull: null\natilde: ~\nparent:\n  anempty: {}\n");
    let mut sorted = p.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        [
            ("anull".to_string(), String::new()),
            ("atilde".to_string(), String::new()),
            ("avalue".to_string(), "value".to_string()),
            ("parent.anempty".to_string(), String::new()),
        ]
    );
}

#[test]
fn yaml_processor_tests__process_and_flatten_with_included_empty_root_mapping() {
    assert!(props("{}").is_empty());
}

// ------------------------------------------------------------------ YamlPropertiesFactoryBeanTests

#[test]
fn yaml_properties_factory_bean_tests__load_resource() {
    let p = props("foo: bar\nspam:\n  foo: baz");
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "spam.foo"), Some("baz"));
}

#[test]
fn yaml_properties_factory_bean_tests__bad_resource() {
    assert!(parse_yaml("foo: bar\ncd\nspam:\n  foo: baz").is_err());
}

#[test]
fn yaml_properties_factory_bean_tests__load_resource_with_multiple_documents() {
    let p = props("foo: bar\nspam: baz\n---\nfoo: bag");
    assert_eq!(get(&p, "foo"), Some("bag"));
    assert_eq!(get(&p, "spam"), Some("baz"));
}

#[test]
fn yaml_properties_factory_bean_tests__load_null() {
    let p = props("foo: bar\nspam:");
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "spam"), Some(""));
}

#[test]
fn yaml_properties_factory_bean_tests__load_empty_array_value() {
    let p = props("a: alpha\ntest: []");
    assert_eq!(get(&p, "a"), Some("alpha"));
    assert_eq!(get(&p, "test"), Some(""));
}

#[test]
fn yaml_properties_factory_bean_tests__load_array_of_string() {
    let p = props("foo:\n- bar\n- baz");
    assert_eq!(get(&p, "foo[0]"), Some("bar"));
    assert_eq!(get(&p, "foo[1]"), Some("baz"));
    assert_eq!(get(&p, "foo"), None);
}

#[test]
fn yaml_properties_factory_bean_tests__load_array_of_integer() {
    let p = props("foo:\n- 1\n- 2");
    assert_eq!(get(&p, "foo[0]"), Some("1"));
    assert_eq!(get(&p, "foo[1]"), Some("2"));
    assert_eq!(get(&p, "foo"), None);
}

#[test]
fn yaml_properties_factory_bean_tests__load_array_of_object() {
    let p = props("foo:\n- bar:\n    spam: crap\n- baz\n- one: two\n  three: four");
    assert_eq!(get(&p, "foo[0].bar.spam"), Some("crap"));
    assert_eq!(get(&p, "foo[1]"), Some("baz"));
    assert_eq!(get(&p, "foo[2].one"), Some("two"));
    assert_eq!(get(&p, "foo[2].three"), Some("four"));
    assert_eq!(get(&p, "foo"), None);
}

#[test]
fn yaml_properties_factory_bean_tests__load_resources_with_internal_override() {
    assert!(parse_yaml("foo: bar\nspam:\n  foo: baz\nfoo: bucket").is_err());
}

#[test]
fn yaml_properties_factory_bean_tests__load_resources_with_nested_internal_override() {
    assert!(parse_yaml("foo:\n  bar: spam\n  foo: baz\nbreak: it\nfoo: bucket").is_err());
}
