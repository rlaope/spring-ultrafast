//! Port of Spring's `org.springframework.http.HttpEntityTests`. ultrafast has no separate
//! `HttpEntity`/`RequestEntity`; `ResponseEntity` carries headers and an optional body (plus a
//! status), so the `HttpEntity` behaviour — body/headers access and value equality — is tested
//! on it. The cross-type inequality checks (`HttpEntity` vs `ResponseEntity`/`RequestEntity`)
//! are listed in `docs/compat/gaps-spring-web.md`.
#![allow(non_snake_case)]

use ultrafast_web::{HttpHeaders, HttpStatus, MediaType, ResponseEntity};

fn entity<T>(body: Option<T>, headers: HttpHeaders) -> ResponseEntity<T> {
    ResponseEntity::new(body, headers, HttpStatus::OK)
}

#[test]
fn http_entity_tests__no_headers() {
    let body = "foo";
    let e = entity(Some(body), HttpHeaders::new());
    assert_eq!(e.get_body(), Some(&body));
    assert!(e.get_headers().is_empty(), "isEmpty");
}

#[test]
fn http_entity_tests__http_headers() {
    let mut headers = HttpHeaders::new();
    headers.set_content_type(&MediaType::text_plain());
    let body = "foo";
    let e = entity(Some(body), headers);
    assert_eq!(e.get_body(), Some(&body));
    assert_eq!(
        e.get_headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(
        e.get_headers().get_first("Content-Type"),
        Some("text/plain")
    );
}

#[test]
fn http_entity_tests__multi_value_map() {
    let mut headers = HttpHeaders::new();
    headers.set("Content-Type", "text/plain");
    let body = "foo";
    let e = entity(Some(body), headers);
    assert_eq!(e.get_body(), Some(&body));
    assert_eq!(
        e.get_headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(
        e.get_headers().get_first("Content-Type"),
        Some("text/plain")
    );
}

#[test]
fn http_entity_tests__equals() {
    let mut headers1 = HttpHeaders::new();
    headers1.set("Content-Type", "text/plain");
    let mut headers2 = HttpHeaders::new();
    headers2.set("Content-Type", "application/json");
    let empty = || entity::<&str>(None, HttpHeaders::new());

    assert_eq!(empty(), empty());
    assert_ne!(entity::<&str>(None, headers1.clone()), empty());
    assert_ne!(empty(), entity::<&str>(None, headers2.clone()));
    assert_eq!(
        entity::<&str>(None, headers1.clone()),
        entity::<&str>(None, headers1.clone())
    );
    assert_ne!(
        entity::<&str>(None, headers1.clone()),
        entity::<&str>(None, headers2.clone())
    );
    assert_ne!(entity(Some("foo"), HttpHeaders::new()), empty());
    assert_ne!(empty(), entity(Some("bar"), HttpHeaders::new()));
    assert_eq!(
        entity(Some("foo"), headers1.clone()),
        entity(Some("foo"), headers1.clone())
    );
    assert_ne!(
        entity(Some("foo"), headers1.clone()),
        entity(Some("bar"), headers1)
    );
}

#[test]
fn http_entity_tests__header_are_mutable() {
    let mut headers = HttpHeaders::new();
    headers.set_content_type(&MediaType::text_plain());
    let mut e = entity(Some("foo"), headers);
    e.headers_mut()
        .set_content_type(&MediaType::application_json());
    assert_eq!(
        e.get_headers().get_content_type(),
        Some(MediaType::application_json())
    );
}
