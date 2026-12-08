//! Port of Spring's `org.springframework.http.CacheControlTests` and `HttpMethodTests`.
#![allow(non_snake_case)]

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use ultrafast_web::{CacheControl, HttpMethod};

const HOUR: Duration = Duration::from_secs(3600);

fn hours(n: u64) -> Duration {
    Duration::from_secs(n * 3600)
}

fn minutes(n: u64) -> Duration {
    Duration::from_secs(n * 60)
}

#[test]
fn cache_control_tests__empty_cache_control() {
    let cc = CacheControl::empty();
    assert_eq!(cc.get_header_value(), None);
}

#[test]
fn cache_control_tests__max_age() {
    let cc = CacheControl::max_age(hours(1));
    assert_eq!(cc.get_header_value().as_deref(), Some("max-age=3600"));
}

#[test]
fn cache_control_tests__max_age_duration() {
    let cc = CacheControl::max_age(HOUR);
    assert_eq!(cc.get_header_value().as_deref(), Some("max-age=3600"));
}

#[test]
fn cache_control_tests__max_age_and_directives() {
    let cc = CacheControl::max_age(Duration::from_secs(3600))
        .cache_public()
        .no_transform();
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, no-transform, public")
    );
}

#[test]
fn cache_control_tests__max_age_and_s_max_age() {
    let cc = CacheControl::max_age(hours(1)).s_max_age(minutes(30));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, s-maxage=1800")
    );
}

#[test]
fn cache_control_tests__max_age_and_s_max_age_duration() {
    let cc = CacheControl::max_age(HOUR).s_max_age(Duration::from_secs(30 * 60));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, s-maxage=1800")
    );
}

#[test]
fn cache_control_tests__no_cache_private() {
    let cc = CacheControl::no_cache().cache_private();
    assert_eq!(cc.get_header_value().as_deref(), Some("no-cache, private"));
}

#[test]
fn cache_control_tests__no_store() {
    let cc = CacheControl::no_store();
    assert_eq!(cc.get_header_value().as_deref(), Some("no-store"));
}

#[test]
fn cache_control_tests__stale_if_error() {
    let cc = CacheControl::max_age(hours(1)).stale_if_error(hours(2));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, stale-if-error=7200")
    );
}

#[test]
fn cache_control_tests__stale_if_error_duration() {
    let cc = CacheControl::max_age(HOUR).stale_if_error(hours(2));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, stale-if-error=7200")
    );
}

#[test]
fn cache_control_tests__stale_while_revalidate() {
    let cc = CacheControl::max_age(hours(1)).stale_while_revalidate(hours(2));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, stale-while-revalidate=7200")
    );
}

#[test]
fn cache_control_tests__stale_while_revalidate_duration() {
    let cc = CacheControl::max_age(HOUR).stale_while_revalidate(hours(2));
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, stale-while-revalidate=7200")
    );
}

#[test]
fn cache_control_tests__immutable() {
    let cc = CacheControl::max_age(HOUR).immutable();
    assert_eq!(
        cc.get_header_value().as_deref(),
        Some("max-age=3600, immutable")
    );
}

fn hash_of(m: &HttpMethod) -> u64 {
    let mut h = DefaultHasher::new();
    m.hash(&mut h);
    h.finish()
}

#[test]
fn http_method_tests__comparison() {
    let method1 = HttpMethod::value_of("FOO");
    let method2 = HttpMethod::value_of("FOO");
    let method3 = HttpMethod::value_of("BAR");
    assert_eq!(method1, method2);
    assert_ne!(method1, method3);
    assert_eq!(hash_of(&method1), hash_of(&method2));
    assert_eq!(method1.cmp(&method2), Ordering::Equal);
    assert_ne!(method1.cmp(&method3), Ordering::Equal);
}

#[test]
fn http_method_tests__values() {
    let expected = [
        HttpMethod::GET,
        HttpMethod::HEAD,
        HttpMethod::POST,
        HttpMethod::PUT,
        HttpMethod::PATCH,
        HttpMethod::DELETE,
        HttpMethod::OPTIONS,
        HttpMethod::TRACE,
    ];
    let mut values = HttpMethod::values();
    assert_eq!(values, expected);
    // defensive copy: mutating the returned array does not change later calls
    values[0] = HttpMethod::POST;
    assert_eq!(HttpMethod::values(), expected);
}

#[test]
fn http_method_tests__value_of() {
    let get = HttpMethod::value_of("GET");
    assert_eq!(get, HttpMethod::GET);
    let foo = HttpMethod::value_of("FOO");
    let other = HttpMethod::value_of("FOO");
    assert_eq!(foo, other);
}

#[test]
fn http_method_tests__name() {
    let method = HttpMethod::value_of("FOO");
    assert_eq!(method.name(), "FOO");
}
