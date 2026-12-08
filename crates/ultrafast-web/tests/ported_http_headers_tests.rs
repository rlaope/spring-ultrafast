//! Port of the portable part of Spring's `org.springframework.http.HttpHeadersTests`
//! (the rest is listed in `docs/compat/gaps-spring-web.md`).
#![allow(non_snake_case)]

use ultrafast_web::{HttpHeaders, MediaType};

fn mt(t: &str, s: &str) -> MediaType {
    MediaType::new(t, s).unwrap()
}

#[test]
fn http_headers_tests__accept_with_multiple_header_values() {
    let mut headers = HttpHeaders::new();
    headers.add("Accept", "text/html");
    headers.add("Accept", "text/plain");
    let expected = vec![mt("text", "html"), mt("text", "plain")];
    assert_eq!(headers.get_accept().unwrap(), expected);
}

#[test]
fn http_headers_tests__accept_with_multiple_comma_separated_header_values() {
    let mut headers = HttpHeaders::new();
    headers.add("Accept", "text/html,text/pdf");
    headers.add("Accept", "text/plain,text/csv");
    let expected = vec![
        mt("text", "html"),
        mt("text", "pdf"),
        mt("text", "plain"),
        mt("text", "csv"),
    ];
    assert_eq!(headers.get_accept().unwrap(), expected);
}

#[test]
fn http_headers_tests__content_length() {
    let mut headers = HttpHeaders::new();
    headers.set_content_length(42);
    assert_eq!(headers.get_content_length(), 42);
    assert_eq!(headers.get_first("Content-Length"), Some("42"));
}

#[test]
fn http_headers_tests__get_content_length_returns_minus_one_for_absent_header() {
    let headers = HttpHeaders::new();
    assert_eq!(headers.get_content_length(), -1);
}

#[test]
fn http_headers_tests__content_type() {
    let mut headers = HttpHeaders::new();
    let content_type = MediaType::with_charset("text", "html", "UTF-8").unwrap();
    headers.set_content_type(&content_type);
    assert_eq!(headers.get_content_type(), Some(content_type));
    assert_eq!(
        headers.get_first("Content-Type"),
        Some("text/html;charset=UTF-8")
    );
}

#[test]
fn http_headers_tests__location() {
    let mut headers = HttpHeaders::new();
    let location = "https://www.example.com/hotels";
    headers.set_location(location);
    assert_eq!(headers.get_location(), Some(location));
    assert_eq!(headers.get_first("Location"), Some(location));
}

#[test]
fn http_headers_tests__e_tag() {
    let mut headers = HttpHeaders::new();
    let etag = "\"v2.6\"";
    headers.set_etag(Some(etag));
    assert_eq!(headers.get_etag(), Some(etag));
    assert_eq!(headers.get_first("ETag"), Some("\"v2.6\""));
}

#[test]
fn http_headers_tests__e_tag_without_quotes() {
    let mut headers = HttpHeaders::new();
    headers.set_etag(Some("v2.6"));
    assert_eq!(headers.get_etag(), Some("\"v2.6\""));
}

#[test]
fn http_headers_tests__weak_e_tag_without_leading_quote() {
    let mut headers = HttpHeaders::new();
    headers.set_etag(Some("W/v2.6\""));
    assert_eq!(headers.get_etag(), Some("\"W/v2.6\"\""));
}

#[test]
fn http_headers_tests__cache_control() {
    let mut headers = HttpHeaders::new();
    headers.set_cache_control("no-cache");
    assert_eq!(headers.get_cache_control().as_deref(), Some("no-cache"));
    assert_eq!(headers.get_first("cache-control"), Some("no-cache"));
}

#[test]
fn http_headers_tests__cache_control_all_values() {
    let mut headers = HttpHeaders::new();
    headers.add(HttpHeaders::CACHE_CONTROL, "max-age=1000, public");
    headers.add(HttpHeaders::CACHE_CONTROL, "s-maxage=1000");
    assert_eq!(
        headers.get_cache_control().as_deref(),
        Some("max-age=1000, public, s-maxage=1000")
    );
}

#[test]
fn http_headers_tests__get_first() {
    let mut headers = HttpHeaders::new();
    headers.add(HttpHeaders::CACHE_CONTROL, "max-age=1000, public");
    headers.add(HttpHeaders::CACHE_CONTROL, "s-maxage=1000");
    assert_eq!(
        headers.get_first(HttpHeaders::CACHE_CONTROL),
        Some("max-age=1000, public")
    );
}
