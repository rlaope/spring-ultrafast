//! Port of Spring's `org.springframework.web.util.UriComponentsTests` (ultrafast has one URI
//! parser, so each `@ParameterizedTest` over `ParserType` runs once).
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_web::UriComponentsBuilder;

fn from(u: &str) -> UriComponentsBuilder {
    UriComponentsBuilder::from_uri_string(u).expect("valid uri")
}

#[test]
fn uri_components_tests__expand_and_encode() {
    let uri = UriComponentsBuilder::from_path("/hotel list/{city} specials")
        .query_param("q", &["{value}"])
        .build()
        .expand(&["Z\u{00fc}rich", "a+b"])
        .unwrap()
        .encode();
    assert_eq!(
        uri.to_string(),
        "/hotel%20list/Z%C3%BCrich%20specials?q=a+b"
    );
}

#[test]
fn uri_components_tests__encode_and_expand() {
    let uri = UriComponentsBuilder::from_path("/hotel list/{city} specials")
        .query_param("q", &["{value}"])
        .encode()
        .build()
        .expand(&["Z\u{00fc}rich", "a+b"])
        .unwrap();
    assert_eq!(
        uri.to_string(),
        "/hotel%20list/Z%C3%BCrich%20specials?q=a%2Bb"
    );
}

#[test]
fn uri_components_tests__encode_and_expand_with_dollar_sign() {
    let uri = UriComponentsBuilder::from_path("/path")
        .query_param("q", &["{value}"])
        .encode()
        .build();
    assert_eq!(
        uri.expand(&["JavaClass$1.class"]).unwrap().to_string(),
        "/path?q=JavaClass%241.class"
    );
}

#[test]
fn uri_components_tests__to_uri_encoded() {
    let uri = from("https://example.com/hotel list/Z\u{00fc}rich").build();
    assert_eq!(
        uri.encode().to_uri().unwrap(),
        "https://example.com/hotel%20list/Z%C3%BCrich"
    );
}

#[test]
fn uri_components_tests__to_uri_already_encoded() {
    let uri = from("https://example.com/hotel%20list/Z%C3%BCrich").build_encoded(true);
    assert_eq!(
        uri.encode().to_uri().unwrap(),
        "https://example.com/hotel%20list/Z%C3%BCrich"
    );
}

#[test]
fn uri_components_tests__to_uri_with_ipv6_host_already_encoded() {
    let uri = from("http://[1abc:2abc:3abc::5ABC:6abc]:8080/hotel%20list/Z%C3%BCrich")
        .build_encoded(true);
    assert_eq!(
        uri.encode().to_uri().unwrap(),
        "http://[1abc:2abc:3abc::5ABC:6abc]:8080/hotel%20list/Z%C3%BCrich"
    );
}

#[test]
fn uri_components_tests__to_uri_string_with_port_variable() {
    let url = "http://localhost:{port}/first";
    assert_eq!(from(url).build().to_uri_string(), url);
}

#[test]
fn uri_components_tests__expand() {
    let uri = from("https://example.com").path("/{foo} {bar}").build();
    let uri = uri.expand(&["1 2", "3 4"]).unwrap();
    assert_eq!(uri.get_path().as_deref(), Some("/1 2 3 4"));
    assert_eq!(uri.to_uri_string(), "https://example.com/1 2 3 4");
}

#[test]
fn uri_components_tests__expand_with_regex_var() {
    let template = "/myurl/{name:[a-z]{1,5}}/show";
    let uri = from(template).build();
    let uri = uri.expand_map(&HashMap::from([("name", "test")])).unwrap();
    assert_eq!(uri.get_path().as_deref(), Some("/myurl/test/show"));
}

#[test]
fn uri_components_tests__uir_template_expand_with_mismatched_curly_braces() {
    let uri = from("/myurl/?q={{{{").encode().build();
    assert_eq!(uri.to_uri_string(), "/myurl/?q=%7B%7B%7B%7B");
}

#[test]
fn uri_components_tests__expand_with_fragment_order() {
    let uri = from("https://{host}/{path}#{fragment}")
        .build()
        .expand(&["example.com", "foo", "bar"])
        .unwrap();
    assert_eq!(uri.to_uri_string(), "https://example.com/foo#bar");
}

#[test]
fn uri_components_tests__port() {
    let uri1 = from("https://example.com:8080/bar").build();
    let uri2 = from("https://example.com/bar").port(8080).build();
    let uri3 = from("https://example.com/bar")
        .port_str("{port}")
        .build()
        .expand(&["8080"])
        .unwrap();
    let uri4 = from("https://example.com/bar")
        .port_str("808{digit}")
        .build()
        .expand(&["0"])
        .unwrap();
    for uri in [uri1, uri2, uri3, uri4] {
        assert_eq!(uri.get_port(), 8080);
        assert_eq!(uri.to_uri_string(), "https://example.com:8080/bar");
    }
}

#[test]
fn uri_components_tests__empty_port_set() {
    let uri_components = from("https://example.com/bar").port_str("").build();
    assert_eq!(uri_components.get_port(), -1);
}

#[test]
fn uri_components_tests__equals_hierarchical_uri_components() {
    let url = "https://example.com";
    let uric1 = from(url).path("/{foo}").query(Some("bar={baz}")).build();
    let uric2 = from(url).path("/{foo}").query(Some("bar={baz}")).build();
    let uric3 = from(url).path("/{foo}").query(Some("bin={baz}")).build();
    assert!(uric1.get_path().is_some(), "hierarchical");
    assert_eq!(uric1, uric1.clone());
    assert_eq!(uric1, uric2);
    assert_ne!(uric1, uric3);
}

#[test]
fn uri_components_tests__equals_opaque_uri_components() {
    let base_url = "http:example.com";
    let uric1 = from(&format!("{base_url}/foo/bar")).build();
    let uric2 = from(&format!("{base_url}/foo/bar")).build();
    let uric3 = from(&format!("{base_url}/foo/bin")).build();
    assert_eq!(uric1, uric1.clone());
    assert_eq!(uric1, uric2);
    assert_ne!(uric1, uric3);
}

#[test]
fn uri_components_tests__copy_to_uri_components_builder() {
    let source = UriComponentsBuilder::from_path("/foo/bar")
        .path_segment(&["ba/z"])
        .build();
    let target_builder = UriComponentsBuilder::new_instance().uri_components(&source);
    let result = target_builder.build().encode();
    assert_eq!(result.get_path().as_deref(), Some("/foo/bar/ba%2Fz"));
    assert_eq!(result.get_path_segments(), vec!["foo", "bar", "ba%2Fz"]);
}
