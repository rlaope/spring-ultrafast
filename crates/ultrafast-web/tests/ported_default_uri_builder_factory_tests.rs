//! Port of the `DefaultUriBuilderFactoryTests` scenarios that ultrafast's `UriComponentsBuilder`
//! expresses. Spring's `DefaultUriBuilderFactory` (default `EncodingMode.TEMPLATE_AND_VALUES`)
//! builds with `UriComponentsBuilder.fromUriString(template).encode().build().expand(vars)
//! .toUri()`; `build_uri` below is that composition. ultrafast has no `DefaultUriBuilderFactory`
//! (base URI, default variables, encoding modes); those tests are listed in
//! `docs/compat/gaps-spring-web.md`.
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_web::UriComponentsBuilder;

fn build_uri(template: &str, values: &[&str]) -> String {
    UriComponentsBuilder::from_uri_string(template)
        .unwrap()
        .encode()
        .build()
        .expand(values)
        .unwrap()
        .to_uri()
        .unwrap()
}

fn build_uri_map(template: &str, values: &HashMap<&str, &str>) -> String {
    UriComponentsBuilder::from_uri_string(template)
        .unwrap()
        .encode()
        .build()
        .expand_map(values)
        .unwrap()
        .to_uri()
        .unwrap()
}

#[test]
fn default_uri_builder_factory_tests__default_settings() {
    assert_eq!(build_uri("/foo/{id}", &["a/b"]), "/foo/a%2Fb");
}

#[test]
fn default_uri_builder_factory_tests__default_settings_with_builder() {
    let uri = UriComponentsBuilder::new_instance()
        .path("/foo/{id}")
        .build_uri(&["a/b"])
        .unwrap();
    assert_eq!(uri, "/foo/a%2Fb");
}

#[test]
fn default_uri_builder_factory_tests__encode_template_and_values() {
    let template = "/hotel list/{city} specials?q={value}";
    let expected = "/hotel%20list/Z%C3%BCrich%20specials?q=a%2Bb";
    assert_eq!(build_uri(template, &["Z\u{00fc}rich", "a+b"]), expected);
    let vars = HashMap::from([("city", "Z\u{00fc}rich"), ("value", "a+b")]);
    assert_eq!(build_uri_map(template, &vars), expected);
}

#[test]
fn default_uri_builder_factory_tests__path_with_trailing_slash() {
    assert_eq!(
        build_uri("https://localhost:8080/spring/", &[]),
        "https://localhost:8080/spring/"
    );
}

#[test]
fn default_uri_builder_factory_tests__path_with_duplicate_slashes() {
    // Spring's `expand(template)` builds the template with `path(...)` semantics, which collapse
    // duplicate slashes.
    let uri = UriComponentsBuilder::from_path("/foo/////////bar")
        .encode()
        .build()
        .expand(&[])
        .unwrap()
        .to_uri()
        .unwrap();
    assert_eq!(uri, "/foo/bar");
}
