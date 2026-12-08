//! Request builder ports from spring-test v7.0.11. See `../PORTS.md`.
#![allow(non_snake_case)]

use ultrafast_test::{RequestError, get, post, request};
use ultrafast_webmvc::{
    Request,
    web::{HttpHeaders, HttpMethod},
};

fn assert_query(req: &Request, raw: &str, key: &str, expected: &[&str]) {
    assert_eq!(req.query(), Some(raw));
    assert_eq!(req.param_values(key).unwrap(), expected);
}

fn assert_form(req: &Request, encoded: &str, fields: &[(&str, &str)]) {
    assert_eq!(
        req.header("Content-Type"),
        Some("application/x-www-form-urlencoded;charset=UTF-8")
    );
    assert_eq!(req.body().as_ref(), encoded.as_bytes());
    let decoded: Vec<_> = form_urlencoded::parse(req.body()).collect();
    let pairs: Vec<_> = decoded
        .iter()
        .map(|(k, v)| (k.as_ref(), v.as_ref()))
        .collect();
    assert_eq!(pairs, fields);
}

#[test]
fn mock_http_servlet_request_builder_tests__uri() {
    let request = get("https://java.sun.com:8080/javase/6/docs/api/java/util/BitSet.html?foo=bar#and(java.util.BitSet)").build().unwrap();
    assert_eq!(request.header("Host"), Some("java.sun.com:8080"));
    assert_eq!(request.path(), "/javase/6/docs/api/java/util/BitSet.html");
    assert_query(&request, "foo=bar", "foo", &["bar"]);
}

#[test]
fn mock_http_servlet_request_builder_tests__request_uri_with_encoding() {
    assert_eq!(get("/foo bar").build().unwrap().path(), "/foo%20bar");
}

#[test]
fn mock_http_servlet_request_builder_tests__request_uri_with_double_slashes() {
    assert_eq!(
        get("/test//currentlyValid/0").build().unwrap().path(),
        "/test//currentlyValid/0"
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__request_uri_without_scheme() {
    assert!(
        matches!(get("localhost:8080/path").build(), Err(RequestError::InvalidTarget(target)) if target == "localhost:8080/path")
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__empty_path() {
    assert_eq!(get("").build().unwrap().path(), "/");
}

#[test]
fn mock_http_servlet_request_builder_tests__request_uri_and_fragment() {
    assert_eq!(get("/foo#bar").build().unwrap().path(), "/foo");
}

#[test]
fn mock_http_servlet_request_builder_tests__request_parameter_from_query_string() {
    assert_query(
        &get("/?foo=bar&foo=baz").build().unwrap(),
        "foo=bar&foo=baz",
        "foo",
        &["bar", "baz"],
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__request_parameter_from_query_string_with_list_values() {
    let r = get("/?foo[0]=bar&foo[1]=baz").build().unwrap();
    assert_query(&r, "foo%5B0%5D=bar&foo%5B1%5D=baz", "foo[0]", &["bar"]);
    assert_eq!(r.param("foo[1]"), Some("baz"));
}

#[test]
fn mock_http_servlet_request_builder_tests__query_parameter() {
    assert_query(
        &get("/")
            .query_param("foo", "bar")
            .query_param("foo", "baz")
            .build()
            .unwrap(),
        "foo=bar&foo=baz",
        "foo",
        &["bar", "baz"],
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__query_parameter_map() {
    assert_query(
        &get("/")
            .query_params([("foo", "bar"), ("foo", "baz")])
            .build()
            .unwrap(),
        "foo=bar&foo=baz",
        "foo",
        &["bar", "baz"],
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__query_parameter_with_list_values() {
    let r = get("/")
        .query_param("foo[0]", "bar")
        .query_param("foo[1]", "baz")
        .build()
        .unwrap();
    assert_query(&r, "foo%5B0%5D=bar&foo%5B1%5D=baz", "foo[0]", &["bar"]);
    assert_eq!(r.param("foo[1]"), Some("baz"));
}

#[test]
fn mock_http_servlet_request_builder_tests__query_parameter_and_query_string() {
    assert_query(
        &get("/path?param1=value1")
            .query_param("param1", "value2")
            .build()
            .unwrap(),
        "param1=value1&param1=value2",
        "param1",
        &["value1", "value2"],
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__form_field() {
    assert_form(
        &post("/")
            .form_field("foo", "bar")
            .form_field("foo", "baz")
            .build()
            .unwrap(),
        "foo=bar&foo=baz",
        &[("foo", "bar"), ("foo", "baz")],
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__form_field_map() {
    let fields = [("foo", "bar"), ("foo", "baz")];
    assert_form(
        &post("/").form_fields(fields).build().unwrap(),
        "foo=bar&foo=baz",
        &fields,
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__form_fields_are_encoded() {
    let fields = [
        ("name 1", "value 1"),
        ("name 2", "value A"),
        ("name 2", "value B"),
    ];
    assert_form(
        &post("/").form_fields(fields).build().unwrap(),
        "name+1=value+1&name+2=value+A&name+2=value+B",
        &fields,
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__form_field_with_content() {
    assert!(matches!(
        post("/")
            .content("Should not have content")
            .form_field("foo", "bar")
            .build(),
        Err(RequestError::FormWithBody)
    ));
}

#[test]
fn mock_http_servlet_request_builder_tests__form_field_with_incompatible_media_type() {
    assert!(
        matches!(post("/").content_type("text/plain").form_field("foo", "bar").build(), Err(RequestError::FormMediaType(mt)) if mt == "text/plain")
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__accept_header() {
    let r = get("/foo/bar")
        .accept(&["text/html", "application/xml"])
        .build()
        .unwrap();
    assert_eq!(r.headers().get("Accept").unwrap().len(), 1);
    let types = r.headers().get_accept().unwrap();
    assert_eq!(
        types.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["text/html", "application/xml"]
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__accept_header_with_invalid_values() {
    assert_eq!(
        get("/foo/bar")
            .accept(&["any", "any2"])
            .build()
            .unwrap()
            .header("Accept"),
        Some("any, any2")
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__body() {
    let body: &[u8] = b"Hello World";
    let request = get("/foo/bar").content(body).build().unwrap();
    assert_eq!(request.body().len(), body.len());
    assert_eq!(request.body().as_ref(), body);
}

#[test]
fn mock_http_servlet_request_builder_tests__header() {
    assert_eq!(
        get("/foo/bar")
            .header("foo", "bar")
            .header("FOO", "baz")
            .build()
            .unwrap()
            .headers()
            .get("foo")
            .unwrap(),
        &["bar", "baz"]
    );
}

#[test]
fn mock_http_servlet_request_builder_tests__headers() {
    let mut h = HttpHeaders::new();
    h.set("Content-Type", "application/json");
    h.add("foo", "bar");
    h.add("foo", "baz");
    let r = get("/foo/bar").headers(&h).build().unwrap();
    assert_eq!(r.headers().get("foo").unwrap(), &["bar", "baz"]);
    assert_eq!(r.header("Content-Type"), Some("application/json"));
}

#[test]
fn mock_http_servlet_request_builder_tests__arbitrary_method() {
    let req = request(HttpMethod::value_of("REPort"), "/foo/42")
        .build()
        .unwrap();
    assert_eq!(req.method().name(), "REPort");
    assert_eq!(req.path(), "/foo/42");
}
