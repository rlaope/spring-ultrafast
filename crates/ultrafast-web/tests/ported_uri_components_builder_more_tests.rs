//! Port of the remaining `org.springframework.web.util.UriComponentsBuilderTests` methods
//! (the first 43 live in `uri_components_builder_tests.rs`). ultrafast has one URI parser, so
//! each `@ParameterizedTest` over `ParserType` runs once with the RFC-parser expectation.
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_web::UriComponentsBuilder;

fn from(u: &str) -> UriComponentsBuilder {
    UriComponentsBuilder::from_uri_string(u).expect("valid uri")
}

#[test]
fn uri_components_builder_tests__expand_port_and_path_without_separator() {
    let uri = from("ws://localhost:{port}/{path}")
        .build_and_expand(&["7777", "test"])
        .unwrap()
        .to_uri()
        .unwrap();
    assert_eq!(uri, "ws://localhost:7777/test");
}

#[test]
fn uri_components_builder_tests__from_http_url_invalid_i_pv6_host() {
    assert!(
        UriComponentsBuilder::from_uri_string("http://[1abc:2abc:3abc::5ABC:6abc:8080/resource")
            .is_err()
    );
}

#[test]
fn uri_components_builder_tests__from_http_url_query_param_encoded_and_containing_plus() {
    let http_url = "http://localhost:8080/test/print?value=%EA%B0%80+%EB%82%98";
    let uri = from(http_url).build_encoded(true).to_uri().unwrap();
    assert_eq!(uri, http_url);
}

#[test]
fn uri_components_builder_tests__from_opaque_uri_with_urn_scheme() {
    let uri = from("urn:text:service-{region}:{prefix}/{id}")
        .build()
        .expand(&["US", "prefix1", "Id-2"])
        .unwrap();
    assert_eq!(uri.get_scheme(), Some("urn"));
    // opaque: no hierarchical path
    assert_eq!(uri.get_path(), None);
    assert_eq!(
        uri.get_scheme_specific_part().as_deref(),
        Some("text:service-US:prefix1/Id-2")
    );
}

#[test]
fn uri_components_builder_tests__from_uri_string_no_path_with_reserved_char_in_query() {
    let result = from("https://example.com?foo=bar@baz").build();
    assert_eq!(result.get_user_info(), None);
    assert_eq!(result.get_host(), Some("example.com"));
    assert!(result.get_query_params().contains_key("foo"));
    assert_eq!(result.get_query_params().get_first("foo"), Some("bar@baz"));
}

#[test]
fn uri_components_builder_tests__parse_build_and_expand_query_param_with_same_name() {
    let result = from("/?{pk1}={pv1}&{pk2}={pv2}")
        .build_and_expand(&["k1", "v1", "k1", "v2"])
        .unwrap();
    assert_eq!(result.get_query().as_deref(), Some("k1=v1&k1=v2"));
    let params = result.get_query_params();
    assert_eq!(params.keys(), vec!["k1"]);
    assert_eq!(
        params.get("k1"),
        Some(&vec![Some("v1".to_string()), Some("v2".to_string())])
    );
}

#[test]
fn uri_components_builder_tests__parses_empty_fragment() {
    let components = from("/example#").build();
    assert_eq!(components.get_fragment(), None);
    assert_eq!(components.to_string(), "/example");
}

#[test]
fn uri_components_builder_tests__parses_empty_uri() {
    let components = from("").build();
    assert!(components.to_string().is_empty());
}

#[test]
fn uri_components_builder_tests__path_segments_then_path_segments() {
    let result = UriComponentsBuilder::new_instance()
        .path_segment(&["foo"])
        .path_segment(&["bar"])
        .build();
    assert_eq!(result.get_path().as_deref(), Some("/foo/bar"));
    assert_eq!(result.get_path_segments(), vec!["foo", "bar"]);
}

#[test]
fn uri_components_builder_tests__query_param_if_present_collection() {
    let values = ["foo", "bar"];
    let result = UriComponentsBuilder::new_instance()
        .query_param_if_present("baz", Some(&values[..]))
        .build();
    assert_eq!(result.get_query().as_deref(), Some("baz=foo&baz=bar"));
    assert_eq!(result.get_query_params().keys(), vec!["baz"]);
    assert_eq!(
        result.get_query_params().get("baz"),
        Some(&vec![Some("foo".to_string()), Some("bar".to_string())])
    );
}

#[test]
fn uri_components_builder_tests__query_param_with_list() {
    let values = ["qux", "42"];
    let result = UriComponentsBuilder::new_instance()
        .query_param("baz", &values)
        .build();
    assert_eq!(result.get_query().as_deref(), Some("baz=qux&baz=42"));
    assert_eq!(result.get_query_params().keys(), vec!["baz"]);
    assert_eq!(
        result.get_query_params().get("baz"),
        Some(&vec![Some("qux".to_string()), Some("42".to_string())])
    );
}

#[test]
fn uri_components_builder_tests__replace_query_params() {
    let builder = UriComponentsBuilder::new_instance().query_param("baz", &["qux", "42"]);
    let result = builder.replace_query_param("baz", &["xuq", "24"]).build();
    assert_eq!(result.get_query().as_deref(), Some("baz=xuq&baz=24"));

    let builder = UriComponentsBuilder::new_instance().query_param("baz", &["qux", "42"]);
    let result = builder.replace_query_param("baz", &[]).build();
    assert_eq!(
        result.get_query(),
        None,
        "Query param should have been deleted"
    );
}

#[test]
fn uri_components_builder_tests__scheme_variable_mixed_case() {
    for (scheme, value) in [
        ("{TheScheme}", "wss"),
        ("{TheScheme}s", "ws"),
        ("ws{TheScheme}", "s"),
    ] {
        let uri = from(&format!("{scheme}://example.org"))
            .build_and_expand_map(&HashMap::from([("TheScheme", value)]))
            .unwrap()
            .to_uri()
            .unwrap();
        assert_eq!(uri, "wss://example.org", "scheme {scheme}");
    }
}

#[test]
fn uri_components_builder_tests__single_char_fragment() {
    let uri = from("https://localhost/resource#a")
        .build()
        .to_uri()
        .unwrap();
    assert_eq!(uri, "https://localhost/resource#a");
}
