#![allow(non_snake_case)]
//! Ports of Spring's `RequestPredicatesTests` and `RequestPredicateTests`
//! (spring-webflux, `org.springframework.web.reactive.function.server`).

use ultrafast_webflux::web::{HttpHeaders, HttpMethod, MediaType, PathPatternParser};
use ultrafast_webflux::{RequestPredicate, RequestPredicates, ServerHttpRequest, ServerRequest};

fn req(b: ultrafast_webflux::MockServerHttpRequest) -> ServerRequest {
    ServerRequest::from_mock(b.build())
}

#[test]
fn request_predicates_tests__all() {
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert!(RequestPredicates::all().test(&request));
}

#[test]
fn request_predicates_tests__method() {
    let predicate = RequestPredicates::method(HttpMethod::GET);
    assert!(predicate.test(&req(ServerHttpRequest::get("https://example.com"))));
    assert!(!predicate.test(&req(ServerHttpRequest::post("https://example.com"))));
}

#[test]
fn request_predicates_tests__method_cors_pre_flight() {
    let predicate = RequestPredicates::method(HttpMethod::PUT);
    let request = req(ServerHttpRequest::options("https://example.com")
        .header("Origin", "https://example.com")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "PUT"));
    assert!(predicate.test(&request));
    let request = req(ServerHttpRequest::options("https://example.com")
        .header("Origin", "https://example.com")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "POST"));
    assert!(!predicate.test(&request));
}

#[test]
fn request_predicates_tests__methods() {
    let predicate = RequestPredicates::methods(&[HttpMethod::GET, HttpMethod::HEAD]);
    assert!(predicate.test(&req(ServerHttpRequest::get("https://example.com"))));
    assert!(predicate.test(&req(ServerHttpRequest::head("https://example.com"))));
    assert!(!predicate.test(&req(ServerHttpRequest::post("https://example.com"))));
}

#[test]
fn request_predicates_tests__all_methods() {
    let cases: Vec<(RequestPredicate, ultrafast_webflux::MockServerHttpRequest)> = vec![
        (
            RequestPredicates::GET("/p*"),
            ServerHttpRequest::get("https://example.com/path"),
        ),
        (
            RequestPredicates::HEAD("/p*"),
            ServerHttpRequest::head("https://example.com/path"),
        ),
        (
            RequestPredicates::POST("/p*"),
            ServerHttpRequest::post("https://example.com/path"),
        ),
        (
            RequestPredicates::PUT("/p*"),
            ServerHttpRequest::put("https://example.com/path"),
        ),
        (
            RequestPredicates::PATCH("/p*"),
            ServerHttpRequest::patch("https://example.com/path"),
        ),
        (
            RequestPredicates::DELETE("/p*"),
            ServerHttpRequest::delete("https://example.com/path"),
        ),
        (
            RequestPredicates::OPTIONS("/p*"),
            ServerHttpRequest::options("https://example.com/path"),
        ),
    ];
    for (p, r) in cases {
        assert!(p.test(&req(r)), "{p}");
    }
}

#[test]
fn request_predicates_tests__path() {
    let predicate = RequestPredicates::path("/p*");
    assert!(predicate.test(&req(ServerHttpRequest::get("https://localhost/path"))));
    assert!(!predicate.test(&req(ServerHttpRequest::head("https://example.com"))));
}

#[test]
fn request_predicates_tests__path_no_leading_slash() {
    let predicate = RequestPredicates::path("p*");
    assert!(predicate.test(&req(ServerHttpRequest::get("https://example.com/path"))));
}

#[test]
fn request_predicates_tests__path_encoded() {
    let predicate = RequestPredicates::path("/foo bar");
    assert!(predicate.test(&req(ServerHttpRequest::get("https://localhost/foo%20bar"))));
}

#[test]
fn request_predicates_tests__path_predicates() {
    let mut parser = PathPatternParser::new();
    parser.set_case_sensitive(false);
    let path_predicates = RequestPredicates::path_predicates(&parser);
    let predicate = path_predicates("/P*");
    assert!(predicate.test(&req(ServerHttpRequest::get("https://example.com/path"))));
}

#[test]
fn request_predicates_tests__path_with_context() {
    let predicate = RequestPredicates::path("/p*");
    let request =
        req(ServerHttpRequest::get("https://localhost/context/path").context_path("/context"));
    assert!(predicate.test(&request));
}

#[test]
fn request_predicates_tests__headers() {
    let predicate =
        RequestPredicates::headers(|h| h.header("MyHeader") == vec!["MyValue".to_string()]);
    let request = req(ServerHttpRequest::get("https://example.com").header("MyHeader", "MyValue"));
    assert!(predicate.test(&request));
    let request = req(ServerHttpRequest::get("https://example.com").header("MyHeader", "bar"));
    assert!(!predicate.test(&request));
}

#[test]
fn request_predicates_tests__headers_cors() {
    let predicate = RequestPredicates::headers(|_| false);
    let request = req(ServerHttpRequest::options("https://example.com")
        .header("Origin", "https://example.com")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "PUT"));
    assert!(predicate.test(&request));
}

#[test]
fn request_predicates_tests__single_content_type() {
    let predicate = RequestPredicates::content_type(&[MediaType::application_json()]);
    let ok = req(ServerHttpRequest::get("https://example.com")
        .header(HttpHeaders::CONTENT_TYPE, "application/json"));
    assert!(predicate.test(&ok));
    let bad =
        req(ServerHttpRequest::get("https://example.com")
            .header(HttpHeaders::CONTENT_TYPE, "foo/bar"));
    assert!(!predicate.test(&bad));
}

#[test]
fn request_predicates_tests__multiple_content_types() {
    let predicate =
        RequestPredicates::content_type(&[MediaType::application_json(), MediaType::text_plain()]);
    for (ct, expected) in [
        ("application/json", true),
        ("text/plain", true),
        ("foo/bar", false),
    ] {
        let r = req(
            ServerHttpRequest::get("https://example.com").header(HttpHeaders::CONTENT_TYPE, ct)
        );
        assert_eq!(predicate.test(&r), expected, "{ct}");
    }
}

#[test]
fn request_predicates_tests__single_accept() {
    let predicate =
        RequestPredicates::accept(&[MediaType::application_json(), MediaType::text_plain()]);
    let ok = req(ServerHttpRequest::get("https://example.com")
        .header(HttpHeaders::ACCEPT, "application/json"));
    assert!(predicate.test(&ok));
    let bad =
        req(ServerHttpRequest::get("https://example.com").header(HttpHeaders::ACCEPT, "foo/bar"));
    assert!(!predicate.test(&bad));
}

#[test]
fn request_predicates_tests__multiple_accepts() {
    let predicate =
        RequestPredicates::accept(&[MediaType::application_json(), MediaType::text_plain()]);
    for (accept, expected) in [
        ("application/json", true),
        ("text/plain", true),
        ("foo/bar", false),
    ] {
        let r =
            req(ServerHttpRequest::get("https://example.com").header(HttpHeaders::ACCEPT, accept));
        assert_eq!(predicate.test(&r), expected, "{accept}");
    }
}

#[test]
fn request_predicates_tests__path_extension() {
    let predicate = RequestPredicates::path_extension("txt");
    assert!(predicate.test(&req(ServerHttpRequest::get("https://localhost/file.txt"))));
    let upper = req(ServerHttpRequest::get("https://localhost/FILE.TXT"));
    assert!(predicate.test(&upper));
    let predicate = RequestPredicates::path_extension("bar");
    assert!(!predicate.test(&upper));
    assert!(!predicate.test(&req(ServerHttpRequest::get("https://localhost/file.foo"))));
}

#[test]
fn request_predicates_tests__path_extension_predicate() {
    let extensions = ["foo", "bar"];
    let predicate = RequestPredicates::path_extension_matching(move |e| extensions.contains(&e));
    assert!(predicate.test(&req(ServerHttpRequest::get("https://localhost/file.foo"))));
    assert!(predicate.test(&req(ServerHttpRequest::get("https://localhost/file.bar"))));
    assert!(!predicate.test(&req(ServerHttpRequest::get("https://localhost/file"))));
    assert!(!predicate.test(&req(ServerHttpRequest::get("https://localhost/file.baz"))));
}

#[test]
fn request_predicates_tests__query_param() {
    let request = req(ServerHttpRequest::get("https://example.com").query_param("foo", "bar"));
    assert!(RequestPredicates::query_param_matching("foo", |s| s == "bar").test(&request));
    assert!(!RequestPredicates::query_param_matching("foo", |s| s == "baz").test(&request));
}

#[test]
fn request_predicate_tests__and() {
    let p1 = RequestPredicate::of(|_| true);
    let p2 = RequestPredicate::of(|_| true);
    let p3 = RequestPredicate::of(|_| false);
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert!(p1.and(p2.clone()).test(&request));
    assert!(p2.and(p1.clone()).test(&request));
    assert!(!p1.and(p3).test(&request));
}

#[test]
fn request_predicate_tests__negate() {
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert!(RequestPredicate::of(|_| false).negate().test(&request));
    assert!(!RequestPredicate::of(|_| true).negate().test(&request));
}

#[test]
fn request_predicate_tests__or() {
    let p1 = RequestPredicate::of(|_| true);
    let p2 = RequestPredicate::of(|_| false);
    let p3 = RequestPredicate::of(|_| false);
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert!(p1.or(p2.clone()).test(&request));
    assert!(p2.or(p1).test(&request));
    assert!(!p2.or(p3).test(&request));
}
