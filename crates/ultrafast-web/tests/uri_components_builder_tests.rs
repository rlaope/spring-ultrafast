//! Port of Spring's `UriComponentsBuilderTests` (one parser type: Spring's RFC parser).
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_web::UriComponentsBuilder;

fn from(u: &str) -> UriComponentsBuilder {
    UriComponentsBuilder::from_uri_string(u).expect("valid uri")
}

#[test]
fn uri_components_builder_tests__examples_in_reference_manual() {
    let expected = "/hotel%20list/New%20York?q=foo%2Bbar";
    let uri = UriComponentsBuilder::from_path("/hotel list/{city}")
        .query_param("q", &["{q}"])
        .encode()
        .build_and_expand(&["New York", "foo+bar"])
        .unwrap()
        .to_uri()
        .unwrap();
    assert_eq!(uri, expected);
    let uri = UriComponentsBuilder::from_path("/hotel list/{city}")
        .query_param("q", &["{q}"])
        .build_uri(&["New York", "foo+bar"])
        .unwrap();
    assert_eq!(uri, expected);
    let uri = from("/hotel list/{city}?q={q}")
        .build_uri(&["New York", "foo+bar"])
        .unwrap();
    assert_eq!(uri, expected);
}

#[test]
fn uri_components_builder_tests__plain() {
    let r = UriComponentsBuilder::new_instance()
        .scheme("https")
        .host("example.com")
        .path("foo")
        .query_param("bar", &[])
        .fragment("baz")
        .build();
    assert_eq!(r.get_scheme(), Some("https"));
    assert_eq!(r.get_host(), Some("example.com"));
    assert_eq!(r.get_path().as_deref(), Some("foo"));
    assert_eq!(r.get_query().as_deref(), Some("bar"));
    assert_eq!(r.get_fragment(), Some("baz"));
    assert_eq!(r.to_uri().unwrap(), "https://example.com/foo?bar#baz");
}

#[test]
fn uri_components_builder_tests__multiple_from_same_builder() {
    let b = UriComponentsBuilder::new_instance()
        .scheme("https")
        .host("example.com")
        .path_segment(&["foo"]);
    let r1 = b.build();
    let b = b
        .path_segment(&["foo2"])
        .query_param("bar", &[])
        .fragment("baz");
    let r2 = b.build();
    assert_eq!(r1.get_path().as_deref(), Some("/foo"));
    assert_eq!(r1.to_uri().unwrap(), "https://example.com/foo");
    assert_eq!(r2.get_path().as_deref(), Some("/foo/foo2"));
    assert_eq!(r2.get_query().as_deref(), Some("bar"));
    assert_eq!(r2.get_fragment(), Some("baz"));
    assert_eq!(r2.to_uri().unwrap(), "https://example.com/foo/foo2?bar#baz");
}

#[test]
fn uri_components_builder_tests__from_path() {
    let r = UriComponentsBuilder::from_path("foo")
        .query_param("bar", &[])
        .fragment("baz")
        .build();
    assert_eq!(r.get_path().as_deref(), Some("foo"));
    assert_eq!(r.get_query().as_deref(), Some("bar"));
    assert_eq!(r.get_fragment(), Some("baz"));
    assert_eq!(r.to_uri_string(), "foo?bar#baz");
    let r = UriComponentsBuilder::from_path("/foo").build();
    assert_eq!(r.get_path().as_deref(), Some("/foo"));
    assert_eq!(r.to_uri().unwrap(), "/foo");
}

#[test]
fn uri_components_builder_tests__from_uri_string() {
    let r = from("https://www.ietf.org/rfc/rfc3986.txt").build();
    assert_eq!(r.get_scheme(), Some("https"));
    assert_eq!(r.get_user_info(), None);
    assert_eq!(r.get_host(), Some("www.ietf.org"));
    assert_eq!(r.get_port(), -1);
    assert_eq!(r.get_path().as_deref(), Some("/rfc/rfc3986.txt"));
    assert_eq!(r.get_path_segments(), ["rfc", "rfc3986.txt"]);
    assert_eq!(r.get_query(), None);
    assert_eq!(r.get_fragment(), None);
    let r = from("https://arjen:foobar@java.sun.com:80/javase/6/docs/api/java/util/BitSet.html?foo=bar#and(java.util.BitSet)").build();
    assert_eq!(r.get_user_info(), Some("arjen:foobar"));
    assert_eq!(r.get_host(), Some("java.sun.com"));
    assert_eq!(r.get_port(), 80);
    assert_eq!(
        r.get_path().as_deref(),
        Some("/javase/6/docs/api/java/util/BitSet.html")
    );
    assert_eq!(r.get_query().as_deref(), Some("foo=bar"));
    assert_eq!(r.get_query_params().get_first("foo"), Some("bar"));
    assert_eq!(r.get_fragment(), Some("and(java.util.BitSet)"));
    let r = from("mailto:java-net@java.sun.com#baz").build();
    assert_eq!(r.get_scheme(), Some("mailto"));
    assert_eq!(r.get_host(), None);
    assert_eq!(r.get_port(), -1);
    assert_eq!(
        r.get_scheme_specific_part().as_deref(),
        Some("java-net@java.sun.com")
    );
    assert_eq!(r.get_path(), None);
    assert_eq!(r.get_query(), None);
    assert_eq!(r.get_fragment(), Some("baz"));
    let r = from("mailto:user@example.com?subject=foo").build();
    assert_eq!(
        r.get_scheme_specific_part().as_deref(),
        Some("user@example.com?subject=foo")
    );
    assert_eq!(r.get_path(), None);
    assert_eq!(r.get_query(), None);
    let r = from("docs/guide/collections/designfaq.html#28").build();
    assert_eq!(r.get_scheme(), None);
    assert_eq!(r.get_host(), None);
    assert_eq!(
        r.get_path().as_deref(),
        Some("docs/guide/collections/designfaq.html")
    );
    assert_eq!(r.get_fragment(), Some("28"));
}

#[test]
fn uri_components_builder_tests__from_uri_string_query_param_with_reserved_char_in_value() {
    let r = from("https://www.google.com/ig/calculator?q=1USD=?EUR").build();
    assert_eq!(r.get_query().as_deref(), Some("q=1USD=?EUR"));
    assert_eq!(r.get_query_params().get_first("q"), Some("1USD=?EUR"));
}

#[test]
fn uri_components_builder_tests__from_uri_string_query_param_encoded_and_containing_plus() {
    let u = "http://localhost:8080/test/print?value=%EA%B0%80+%EB%82%98";
    assert_eq!(from(u).build_encoded(true).to_uri().unwrap(), u);
}

#[test]
fn uri_components_builder_tests__from_uri_string_i_pv6_host() {
    let r = from("http://[1abc:2abc:3abc::5ABC:6abc]:8080/resource")
        .build()
        .encode();
    assert_eq!(
        r.get_host().map(str::to_lowercase).as_deref(),
        Some("[1abc:2abc:3abc::5abc:6abc]")
    );
}

#[test]
fn uri_components_builder_tests__from_uri_string_invalid_i_pv6_host() {
    assert!(
        UriComponentsBuilder::from_uri_string("https://[1abc:2abc:3abc::5ABC:6abc:8080/resource")
            .is_err()
    );
    assert!(
        UriComponentsBuilder::from_uri_string("https://[1abc:2abc:3abc::5ABC:6abc]resource")
            .is_err()
    );
}

#[test]
fn uri_components_builder_tests__from_uri_string_relative_uri_with_fragment() {
    let r = from("path2#foo").build();
    assert_eq!(r.get_scheme(), None);
    assert_eq!(r.get_host(), None);
    assert_eq!(r.get_path().as_deref(), Some("path2"));
    assert_eq!(r.get_fragment(), Some("foo"));
    assert_eq!(r.to_uri_string(), "path2#foo");
}

#[test]
fn uri_components_builder_tests__from_uri_string_relative_uri_with_empty_fragment() {
    let r = from("path2#").build();
    assert_eq!(r.get_path().as_deref(), Some("path2"));
    assert_eq!(r.get_fragment(), None);
}

#[test]
fn uri_components_builder_tests__from_http_url_case_insensitive_scheme() {
    assert_eq!(
        from("HTTP://www.google.com").build().get_scheme(),
        Some("http")
    );
    assert_eq!(
        from("HTTPS://www.google.com").build().get_scheme(),
        Some("https")
    );
}

#[test]
fn uri_components_builder_tests__from_http_url_without_fragment() {
    let u = "http://localhost:8080/test/print";
    let r = from(u).build();
    assert_eq!(r.get_host(), Some("localhost"));
    assert_eq!(r.get_port(), 8080);
    assert_eq!(r.get_path().as_deref(), Some("/test/print"));
    assert_eq!(r.get_path_segments(), ["test", "print"]);
    assert_eq!(r.to_uri().unwrap(), u);
    let u = "http://user:test@localhost:8080/test/print?foo=bar";
    let r = from(u).build();
    assert_eq!(r.get_user_info(), Some("user:test"));
    assert_eq!(r.get_query().as_deref(), Some("foo=bar"));
    assert_eq!(r.to_uri().unwrap(), u);
    let u = "http://localhost:8080/test/print?foo=bar";
    assert_eq!(from(u).build().to_uri().unwrap(), u);
}

#[test]
fn uri_components_builder_tests__from_http_url_with_fragment() {
    let u = "https://example.com/#baz";
    let r = from(u).build();
    assert_eq!(r.get_path().as_deref(), Some("/"));
    assert!(r.get_path_segments().is_empty());
    assert_eq!(r.get_fragment(), Some("baz"));
    assert_eq!(r.to_uri().unwrap(), u);
    let u = "http://localhost:8080/test/print?foo=bar#baz";
    let r = from(u).build();
    assert_eq!(r.get_query().as_deref(), Some("foo=bar"));
    assert_eq!(r.get_fragment(), Some("baz"));
    assert_eq!(r.to_uri().unwrap(), u);
}

#[test]
fn uri_components_builder_tests__from_http_request_with_trailing_slash() {
    let before = UriComponentsBuilder::from_path("/foo/").build();
    let after = UriComponentsBuilder::new_instance()
        .uri_components(&before)
        .build();
    assert_eq!(after.get_path().as_deref(), Some("/foo/"));
}

#[test]
fn uri_components_builder_tests__path() {
    let r = UriComponentsBuilder::from_path("/foo/bar").build();
    assert_eq!(r.get_path().as_deref(), Some("/foo/bar"));
    assert_eq!(r.get_path_segments(), ["foo", "bar"]);
}

#[test]
fn uri_components_builder_tests__path_segments() {
    let r = UriComponentsBuilder::new_instance()
        .path_segment(&["foo"])
        .path_segment(&["bar"])
        .build();
    assert_eq!(r.get_path().as_deref(), Some("/foo/bar"));
    assert_eq!(r.get_path_segments(), ["foo", "bar"]);
}

#[test]
fn uri_components_builder_tests__path_then_path() {
    let r = UriComponentsBuilder::from_path("/foo/bar")
        .path("ba/z")
        .build()
        .encode();
    assert_eq!(r.get_path().as_deref(), Some("/foo/barba/z"));
    assert_eq!(r.get_path_segments(), ["foo", "barba", "z"]);
}

#[test]
fn uri_components_builder_tests__path_then_path_segments() {
    let r = UriComponentsBuilder::from_path("/foo/bar")
        .path_segment(&["ba/z"])
        .build()
        .encode();
    assert_eq!(r.get_path().as_deref(), Some("/foo/bar/ba%2Fz"));
    assert_eq!(r.get_path_segments(), ["foo", "bar", "ba%2Fz"]);
}

#[test]
fn uri_components_builder_tests__path_segments_then_path() {
    let r = UriComponentsBuilder::new_instance()
        .path_segment(&["foo"])
        .path("/")
        .build();
    assert_eq!(r.get_path().as_deref(), Some("/foo/"));
    assert_eq!(r.get_path_segments(), ["foo"]);
}

#[test]
fn uri_components_builder_tests__path_segments_some_empty() {
    let r = UriComponentsBuilder::new_instance()
        .path_segment(&["", "foo", "", "bar"])
        .build();
    assert_eq!(r.get_path().as_deref(), Some("/foo/bar"));
    assert_eq!(r.get_path_segments(), ["foo", "bar"]);
}

#[test]
fn uri_components_builder_tests__path_with_duplicate_slashes() {
    let r = UriComponentsBuilder::from_path("/foo/////////bar").build();
    assert_eq!(r.get_path().as_deref(), Some("/foo/bar"));
}

#[test]
fn uri_components_builder_tests__replace_path() {
    let r = from("https://www.ietf.org/rfc/rfc2396.txt")
        .replace_path(Some("/rfc/rfc3986.txt"))
        .build();
    assert_eq!(r.to_uri_string(), "https://www.ietf.org/rfc/rfc3986.txt");
    let r = from("https://www.ietf.org/rfc/rfc2396.txt")
        .replace_path(None)
        .build();
    assert_eq!(r.to_uri_string(), "https://www.ietf.org");
}

#[test]
fn uri_components_builder_tests__query() {
    let r = from("https://example.com/foo?foo=bar")
        .query(Some("baz=qux"))
        .build();
    assert_eq!(r.get_query_params().keys(), ["foo", "baz"]);
    assert_eq!(r.get_query_params().get_first("baz"), Some("qux"));
}

#[test]
fn uri_components_builder_tests__query_with_null() {
    let r = from("https://example.com/foo?foo=bar").query(None).build();
    assert_eq!(r.get_query_params().keys(), ["foo"]);
}

#[test]
fn uri_components_builder_tests__replace_query() {
    let r = from("https://example.com/foo?foo=bar&baz=qux")
        .replace_query(Some("baz=42"))
        .build();
    assert_eq!(r.to_uri_string(), "https://example.com/foo?baz=42");
    let r = from("https://example.com/foo?foo=bar&baz=qux")
        .replace_query(None)
        .build();
    assert_eq!(r.to_uri_string(), "https://example.com/foo");
}

#[test]
fn uri_components_builder_tests__query_param() {
    let r = UriComponentsBuilder::new_instance()
        .query_param("baz", &["qux", "42"])
        .build();
    assert_eq!(r.get_query().as_deref(), Some("baz=qux&baz=42"));
    assert_eq!(
        r.get_query_params().get("baz").unwrap(),
        &vec![Some("qux".to_string()), Some("42".to_string())]
    );
}

#[test]
fn uri_components_builder_tests__query_param_if_present() {
    let r = UriComponentsBuilder::new_instance()
        .query_param_if_present("baz", Some(&["qux"]))
        .query_param_if_present("foo", None)
        .build();
    assert_eq!(r.get_query().as_deref(), Some("baz=qux"));
    assert_eq!(r.get_query_params().keys(), ["baz"]);
}

#[test]
fn uri_components_builder_tests__empty_query_param() {
    let r = UriComponentsBuilder::new_instance()
        .query_param("baz", &[])
        .build();
    assert_eq!(r.get_query().as_deref(), Some("baz"));
    assert_eq!(r.get_query_params().get("baz").unwrap(), &vec![None]);
}

#[test]
fn uri_components_builder_tests__empty_query_params() {
    let r = UriComponentsBuilder::new_instance()
        .query_param("baz", &[])
        .query_param("foo", &[])
        .build();
    assert_eq!(r.get_query().as_deref(), Some("baz&foo"));
}

#[test]
fn uri_components_builder_tests__replace_query_param() {
    let r = UriComponentsBuilder::new_instance()
        .query_param("baz", &["qux", "42"])
        .replace_query_param("baz", &["xuq", "24"])
        .build();
    assert_eq!(r.get_query().as_deref(), Some("baz=xuq&baz=24"));
    let r = UriComponentsBuilder::new_instance()
        .query_param("baz", &["qux", "42"])
        .replace_query_param("baz", &[])
        .build();
    assert_eq!(r.get_query(), None);
}

#[test]
fn uri_components_builder_tests__build_and_expand_hierarchical() {
    let r = UriComponentsBuilder::from_path("/{foo}")
        .build_and_expand(&["fooValue"])
        .unwrap();
    assert_eq!(r.to_uri_string(), "/fooValue");
    let values: HashMap<&str, &str> = [("foo", "fooValue"), ("bar", "barValue")].into();
    let r = UriComponentsBuilder::from_path("/{foo}/{bar}")
        .build_and_expand_map(&values)
        .unwrap();
    assert_eq!(r.to_uri_string(), "/fooValue/barValue");
}

#[test]
fn uri_components_builder_tests__parse_build_and_expand_hierarchical() {
    let values: HashMap<&str, &str> = [
        ("scheme", "ws"),
        ("host", "example.org"),
        ("port", "7777"),
        ("segment", "path"),
        ("query", "q=1"),
        ("fragment", "foo"),
    ]
    .into();
    let uri = from("{scheme}://{host}:{port}/{segment}?{query}#{fragment}")
        .build_and_expand_map(&values)
        .unwrap()
        .to_uri()
        .unwrap();
    assert_eq!(uri, "ws://example.org:7777/path?q=1#foo");
}

#[test]
fn uri_components_builder_tests__build_and_expand_opaque() {
    let r = from("mailto:{user}@{domain}")
        .build_and_expand(&["foo", "example.com"])
        .unwrap();
    assert_eq!(r.to_uri_string(), "mailto:foo@example.com");
    let values: HashMap<&str, &str> = [("user", "foo"), ("domain", "example.com")].into();
    let r = from("mailto:{user}@{domain}")
        .build_and_expand_map(&values)
        .unwrap();
    assert_eq!(r.to_uri_string(), "mailto:foo@example.com");
}

#[test]
fn uri_components_builder_tests__query_param_with_value_with_equals() {
    let r = from("https://example.com/foo?bar=baz").build();
    assert_eq!(r.to_uri_string(), "https://example.com/foo?bar=baz");
    assert_eq!(
        r.get_query_params().get("bar").unwrap(),
        &vec![Some("baz".to_string())]
    );
}

#[test]
fn uri_components_builder_tests__query_param_without_value_with_equals() {
    let r = from("https://example.com/foo?bar=").build();
    assert_eq!(r.to_uri_string(), "https://example.com/foo?bar=");
    assert_eq!(r.get_query_params().get_first("bar"), Some(""));
}

#[test]
fn uri_components_builder_tests__query_param_without_value_without_equals() {
    let r = from("https://example.com/foo?bar").build();
    assert_eq!(r.to_uri_string(), "https://example.com/foo?bar");
    assert_eq!(r.get_query_params().get("bar").unwrap(), &vec![None]);
}

#[test]
fn uri_components_builder_tests__uri_components_with_merged_query_params() {
    let uri = from("http://localhost:8081")
        .uri_components(&from("/{path}?sort={sort}").build())
        .query_param("sort", &["another_value"])
        .build()
        .to_string();
    assert_eq!(
        uri,
        "http://localhost:8081/{path}?sort={sort}&sort=another_value"
    );
}

#[test]
fn uri_components_builder_tests__to_uri_string_with_curly_braces() {
    assert_eq!(
        from("/path?q={asa}asa").to_uri_string(),
        "/path?q=%7Basa%7Dasa"
    );
}

#[test]
fn uri_components_builder_tests__verify_double_slash_replaced_with_single_one() {
    let p = UriComponentsBuilder::from_path("/home/")
        .path("/path")
        .build();
    assert_eq!(p.get_path().as_deref(), Some("/home/path"));
}

#[test]
fn uri_components_builder_tests__valid_port() {
    let r = from("http://localhost:52567/path").build();
    assert_eq!(r.get_port(), 52567);
    assert_eq!(r.get_path().as_deref(), Some("/path"));
    let r = from("http://localhost:52567?trace=false").build();
    assert_eq!(r.get_port(), 52567);
    assert_eq!(r.get_query().as_deref(), Some("trace=false"));
    let r = from("http://localhost:52567#fragment").build();
    assert_eq!(r.get_port(), 52567);
    assert_eq!(r.get_fragment(), Some("fragment"));
}

#[test]
fn uri_components_builder_tests__verify_invalid_port() {
    assert!(from("http://localhost:XXX/path").build().to_uri().is_err());
}

#[test]
fn uri_components_builder_tests__verify_empty_port() {
    let r = from("http://localhost:/path").build();
    assert_eq!(r.get_host(), Some("localhost"));
    assert_eq!(r.get_port(), -1);
    assert_eq!(r.get_path().as_deref(), Some("/path"));
}
