//! Ports from Spring Security 7.2.0 PathPatternRequestMatcherTests.
use ultrafast_security::{Access, HttpSecurity, RequestMatcher, SecurityFilterChain};
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::Request;

fn matcher(pattern: &str, method: Option<HttpMethod>) -> SecurityFilterChain {
    let mut matcher = RequestMatcher::path(pattern).unwrap();
    if let Some(method) = method {
        matcher = matcher.method(method);
    }
    HttpSecurity::new()
        .security_matcher(matcher)
        .authorize_http_requests(|requests| requests.any_request(Access::PermitAll))
        .unwrap()
        .build()
        .unwrap()
}

fn request(method: HttpMethod, uri: &str) -> Request {
    Request::new(method, uri, HttpHeaders::new(), Default::default())
}

#[test]
fn matcher_when_pattern_matches_request_then_match_result() {
    assert!(matcher("/uri", None).matches(&request(HttpMethod::GET, "/uri")));
}

#[test]
fn matcher_when_only_path_info_matches_then_no_match() {
    // The Rust request path already contains both the servlet prefix and path info.
    assert!(!matcher("/uri", None).matches(&request(HttpMethod::GET, "/mvc/uri")));
}

#[test]
fn matcher_when_uri_contains_servlet_path_then_match() {
    assert!(matcher("/mvc/uri", None).matches(&request(HttpMethod::GET, "/mvc/uri")));
}

#[test]
fn matcher_when_same_method_then_match_result() {
    assert!(matcher("/uri", Some(HttpMethod::GET)).matches(&request(HttpMethod::GET, "/uri")));
}

#[test]
fn matcher_when_different_path_then_no_match() {
    assert!(!matcher("/uri", Some(HttpMethod::GET)).matches(&request(HttpMethod::GET, "/urj")));
}

#[test]
fn matcher_when_different_method_then_no_match() {
    let matcher = matcher("/uri", Some(HttpMethod::GET));
    assert!(!matcher.matches(&request(HttpMethod::POST, "/mvc/uri")));
    // Also isolate method matching from the differing path of the upstream input.
    assert!(!matcher.matches(&request(HttpMethod::POST, "/uri")));
}

#[test]
fn matcher_when_no_method_then_matches() {
    let matcher = matcher("/uri", None);
    assert!(matcher.matches(&request(HttpMethod::POST, "/uri")));
    assert!(matcher.matches(&request(HttpMethod::GET, "/uri")));
}
