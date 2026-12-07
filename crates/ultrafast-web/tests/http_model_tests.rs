//! Ports of Spring's `MediaTypeTests`, `HttpStatusTests`, `ResponseEntityTests` and
//! `ProblemDetailTests`.
#![allow(non_snake_case)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use ultrafast_web::http::Series;
use ultrafast_web::{
    CacheControl, HttpHeaders, HttpMethod, HttpStatus, MediaType, ProblemDetail, ResponseEntity,
};

fn mt(s: &str) -> MediaType {
    MediaType::parse_media_type(s).unwrap()
}

// ------------------------------------------------------------------------ MediaTypeTests

#[test]
fn media_type_tests__to_string_output() {
    let m = MediaType::with_quality("text", "plain", 0.7).unwrap();
    assert_eq!(m.to_string(), "text/plain;q=0.7");
}

#[test]
fn media_type_tests__slash_in_type() {
    assert!(MediaType::new_type("text/plain").is_err());
}

#[test]
fn media_type_tests__slash_in_subtype() {
    assert!(MediaType::new("text", "/").is_err());
}

#[test]
fn media_type_tests__get_default_quality_value() {
    assert_eq!(
        MediaType::new("text", "plain").unwrap().get_quality_value(),
        1.0
    );
}

#[test]
fn media_type_tests__parse_media_type() {
    let m = mt("audio/*; q=0.2");
    assert_eq!(m.get_type(), "audio");
    assert_eq!(m.get_subtype(), "*");
    assert_eq!(m.get_quality_value(), 0.2);
}

#[test]
fn media_type_tests__parse_media_type_no_subtype() {
    assert!(MediaType::parse_media_type("audio").is_err());
}

#[test]
fn media_type_tests__parse_media_type_no_subtype_slash() {
    assert!(MediaType::parse_media_type("audio/").is_err());
}

#[test]
fn media_type_tests__parse_media_type_type_range() {
    assert!(MediaType::parse_media_type("*/json").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_type() {
    assert!(MediaType::parse_media_type("audio(/basic").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_subtype() {
    assert!(MediaType::parse_media_type("audio/basic)").is_err());
}

#[test]
fn media_type_tests__parse_media_type_empty_parameter_attribute() {
    assert!(MediaType::parse_media_type("audio/*;=value").is_err());
}

#[test]
fn media_type_tests__parse_media_type_empty_parameter_value() {
    assert!(MediaType::parse_media_type("audio/*;attr=").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_parameter_attribute() {
    assert!(MediaType::parse_media_type("audio/*;attr<=value").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_parameter_value() {
    assert!(MediaType::parse_media_type("audio/*;attr=v>alue").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_quality_factor() {
    assert!(MediaType::parse_media_type("audio/basic;q=1.1").is_err());
}

#[test]
fn media_type_tests__parse_media_type_illegal_charset() {
    assert!(MediaType::parse_media_type("text/html; charset=foo-bar").is_err());
}

#[test]
fn media_type_tests__parse_url_connection_media_type() {
    let m = mt("*; q=.2");
    assert_eq!(m.get_type(), "*");
    assert_eq!(m.get_subtype(), "*");
    assert_eq!(m.get_quality_value(), 0.2);
}

#[test]
fn media_type_tests__parse_media_types() {
    let l =
        MediaType::parse_media_types("text/plain; q=0.5, text/html, text/x-dvi; q=0.8, text/x-c")
            .unwrap();
    assert_eq!(l.len(), 4);
    assert!(MediaType::parse_media_types("").unwrap().is_empty());
}

#[test]
fn media_type_tests__parse_media_types_with_trailing_comma() {
    assert_eq!(
        MediaType::parse_media_types("text/plain, text/html, ")
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn media_type_tests__compare_to() {
    let audio_basic = MediaType::new("audio", "basic").unwrap();
    let audio = MediaType::new_type("audio").unwrap();
    let audio_wave = MediaType::new("audio", "wave").unwrap();
    let audio_basic_level = MediaType::with_params("audio", "basic", &[("level", "1")]).unwrap();
    let audio_basic07 = MediaType::with_quality("audio", "basic", 0.7).unwrap();
    assert_eq!(audio_basic.cmp(&audio_basic), std::cmp::Ordering::Equal);
    assert_eq!(audio.cmp(&audio), std::cmp::Ordering::Equal);
    assert_eq!(
        audio_basic_level.cmp(&audio_basic_level),
        std::cmp::Ordering::Equal
    );
    assert_eq!(audio_basic_level.cmp(&audio), std::cmp::Ordering::Greater);
    let expected = vec![
        audio,
        audio_basic,
        audio_basic_level,
        audio_basic07,
        audio_wave,
    ];
    for rot in 0..expected.len() {
        let mut v = expected.clone();
        v.rotate_left(rot);
        v.reverse();
        v.sort();
        assert_eq!(v, expected);
    }
}

#[test]
fn media_type_tests__compare_to_consistent_with_equals() {
    let m1 = mt("text/html; q=0.7; charset=iso-8859-1");
    let m2 = mt("text/html; charset=iso-8859-1; q=0.7");
    assert_eq!(m1, m2);
    assert_eq!(m1.cmp(&m2), std::cmp::Ordering::Equal);
    assert_eq!(m2.cmp(&m1), std::cmp::Ordering::Equal);
    let m2 = mt("text/html; Q=0.7; charset=iso-8859-1");
    assert_eq!(m1, m2);
    assert_eq!(m1.cmp(&m2), std::cmp::Ordering::Equal);
}

#[test]
fn media_type_tests__compare_to_case_sensitivity() {
    use std::cmp::Ordering::Equal;
    let m1 = MediaType::new("audio", "basic").unwrap();
    let m2 = MediaType::new("Audio", "Basic").unwrap();
    assert_eq!(m1.cmp(&m2), Equal);
    let m1 = MediaType::with_params("audio", "basic", &[("foo", "bar")]).unwrap();
    let m2 = MediaType::with_params("audio", "basic", &[("Foo", "bar")]).unwrap();
    assert_eq!(m1.cmp(&m2), Equal);
    let m2 = MediaType::with_params("audio", "basic", &[("foo", "Bar")]).unwrap();
    assert_ne!(m1.cmp(&m2), Equal);
    assert_ne!(m2.cmp(&m1), Equal);
}

#[test]
fn media_type_tests__is_more_specific() {
    let audio = MediaType::new_type("audio").unwrap();
    let audio_basic = MediaType::new("audio", "basic").unwrap();
    let a07 = MediaType::with_quality("audio", "basic", 0.7).unwrap();
    let a03 = MediaType::with_quality("audio", "basic", 0.3).unwrap();
    assert!(audio_basic.is_more_specific(&audio));
    assert!(!audio.is_more_specific(&audio_basic));
    assert!(audio.is_more_specific(&a07));
    assert!(!a07.is_more_specific(&audio));
    assert!(a07.is_more_specific(&a03));
    assert!(!a03.is_more_specific(&a07));
    assert!(!audio_basic.is_more_specific(&MediaType::text_html()));
}

#[test]
fn media_type_tests__is_less_specific() {
    let audio = MediaType::new_type("audio").unwrap();
    let audio_basic = MediaType::new("audio", "basic").unwrap();
    let a07 = MediaType::with_quality("audio", "basic", 0.7).unwrap();
    let a03 = MediaType::with_quality("audio", "basic", 0.3).unwrap();
    assert!(!audio_basic.is_less_specific(&audio));
    assert!(audio.is_less_specific(&audio_basic));
    assert!(!audio.is_less_specific(&a07));
    assert!(a07.is_less_specific(&audio));
    assert!(!a07.is_less_specific(&a03));
    assert!(a03.is_less_specific(&a07));
    assert!(!audio_basic.is_less_specific(&MediaType::text_html()));
}

#[test]
fn media_type_tests__with_conversion_service() {
    let m: MediaType = "application/xml".parse().unwrap();
    assert_eq!(m, mt("application/xml"));
}

#[test]
fn media_type_tests__is_concrete() {
    assert!(MediaType::text_plain().is_concrete());
    assert!(!MediaType::all().is_concrete());
    assert!(!MediaType::new("text", "*").unwrap().is_concrete());
}

#[test]
fn media_type_tests__sort_by_specificity() {
    let audio_basic = MediaType::new("audio", "basic").unwrap();
    let audio = MediaType::new_type("audio").unwrap();
    let audio03 = MediaType::with_quality("audio", "*", 0.3).unwrap();
    let audio07 = MediaType::with_quality("audio", "*", 0.7).unwrap();
    let level = MediaType::with_params("audio", "basic", &[("level", "1")]).unwrap();
    let expected = vec![
        level,
        audio_basic,
        audio,
        MediaType::all(),
        audio07,
        audio03,
    ];
    for rot in 0..expected.len() {
        let mut v = expected.clone();
        v.rotate_left(rot);
        v.reverse();
        MediaType::sort_by_specificity(&mut v);
        assert_eq!(v, expected);
    }
}

// ----------------------------------------------------------------------- HttpStatusTests

fn status_codes() -> Vec<(u16, Vec<&'static str>)> {
    let raw: &[(u16, &str)] = &[
        (100, "CONTINUE"),
        (101, "SWITCHING_PROTOCOLS"),
        (102, "PROCESSING"),
        (103, "EARLY_HINTS"),
        (200, "OK"),
        (201, "CREATED"),
        (202, "ACCEPTED"),
        (203, "NON_AUTHORITATIVE_INFORMATION"),
        (204, "NO_CONTENT"),
        (205, "RESET_CONTENT"),
        (206, "PARTIAL_CONTENT"),
        (207, "MULTI_STATUS"),
        (208, "ALREADY_REPORTED"),
        (226, "IM_USED"),
        (300, "MULTIPLE_CHOICES"),
        (301, "MOVED_PERMANENTLY"),
        (302, "FOUND"),
        (303, "SEE_OTHER"),
        (304, "NOT_MODIFIED"),
        (307, "TEMPORARY_REDIRECT"),
        (308, "PERMANENT_REDIRECT"),
        (400, "BAD_REQUEST"),
        (401, "UNAUTHORIZED"),
        (402, "PAYMENT_REQUIRED"),
        (403, "FORBIDDEN"),
        (404, "NOT_FOUND"),
        (405, "METHOD_NOT_ALLOWED"),
        (406, "NOT_ACCEPTABLE"),
        (407, "PROXY_AUTHENTICATION_REQUIRED"),
        (408, "REQUEST_TIMEOUT"),
        (409, "CONFLICT"),
        (410, "GONE"),
        (411, "LENGTH_REQUIRED"),
        (412, "PRECONDITION_FAILED"),
        (413, "PAYLOAD_TOO_LARGE"),
        (413, "CONTENT_TOO_LARGE"),
        (414, "URI_TOO_LONG"),
        (415, "UNSUPPORTED_MEDIA_TYPE"),
        (416, "REQUESTED_RANGE_NOT_SATISFIABLE"),
        (417, "EXPECTATION_FAILED"),
        (418, "I_AM_A_TEAPOT"),
        (421, "MISDIRECTED_REQUEST"),
        (422, "UNPROCESSABLE_CONTENT"),
        (422, "UNPROCESSABLE_ENTITY"),
        (423, "LOCKED"),
        (424, "FAILED_DEPENDENCY"),
        (425, "TOO_EARLY"),
        (426, "UPGRADE_REQUIRED"),
        (428, "PRECONDITION_REQUIRED"),
        (429, "TOO_MANY_REQUESTS"),
        (431, "REQUEST_HEADER_FIELDS_TOO_LARGE"),
        (451, "UNAVAILABLE_FOR_LEGAL_REASONS"),
        (500, "INTERNAL_SERVER_ERROR"),
        (501, "NOT_IMPLEMENTED"),
        (502, "BAD_GATEWAY"),
        (503, "SERVICE_UNAVAILABLE"),
        (504, "GATEWAY_TIMEOUT"),
        (505, "HTTP_VERSION_NOT_SUPPORTED"),
        (506, "VARIANT_ALSO_NEGOTIATES"),
        (507, "INSUFFICIENT_STORAGE"),
        (508, "LOOP_DETECTED"),
        (509, "BANDWIDTH_LIMIT_EXCEEDED"),
        (510, "NOT_EXTENDED"),
        (511, "NETWORK_AUTHENTICATION_REQUIRED"),
    ];
    let mut out: Vec<(u16, Vec<&str>)> = Vec::new();
    for (c, n) in raw {
        match out.iter_mut().find(|(k, _)| k == c) {
            Some((_, v)) => v.push(n),
            None => out.push((*c, vec![n])),
        }
    }
    out
}

#[test]
fn http_status_tests__from_map_to_enum() {
    for (code, names) in status_codes() {
        let s = HttpStatus::value_of(code).unwrap();
        assert_eq!(s.value(), code);
        assert!(names.contains(&s.name()), "name for {code}");
        if s.is_deprecated() {
            assert_eq!(
                names.len(),
                1,
                "should not resolve deprecated value for {code}"
            );
        }
    }
}

#[test]
fn http_status_tests__from_enum_to_map() {
    let codes = status_codes();
    for s in HttpStatus::VALUES {
        let names = &codes.iter().find(|(c, _)| *c == s.value()).expect("code").1;
        assert!(names.contains(&s.name()));
    }
}

#[test]
fn http_status_tests__all_status_series_should_match_expectations() {
    for s in HttpStatus::VALUES {
        assert_eq!(Some(s.series()), Series::resolve(s.value()));
    }
}

// -------------------------------------------------------------------- ResponseEntityTests

#[test]
fn response_entity_tests__normal() {
    let r = ResponseEntity::status(HttpStatus::OK)
        .header("My-Custom-Header", &["HeaderValue1", "HeaderValue2"])
        .body(42);
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert!(r.get_headers().contains_header("My-Custom-Header"));
    assert_eq!(
        r.get_headers().get("My-Custom-Header").unwrap(),
        &["HeaderValue1", "HeaderValue2"]
    );
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__ok_no_body() {
    let r: ResponseEntity<()> = ResponseEntity::ok().build();
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__ok_entity() {
    let r = ResponseEntity::ok_body(42);
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__of_optional() {
    let r = ResponseEntity::of(Some(42));
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__of_empty_optional() {
    let r: ResponseEntity<i32> = ResponseEntity::of(None);
    assert_eq!(r.get_status_code(), HttpStatus::NOT_FOUND);
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__of_nullable() {
    let r = ResponseEntity::of_nullable(Some(42));
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__of_null_nullable() {
    let r: ResponseEntity<i32> = ResponseEntity::of_nullable(None);
    assert_eq!(r.get_status_code(), HttpStatus::NOT_FOUND);
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__created_location() {
    let r: ResponseEntity<()> = ResponseEntity::created("location").build();
    assert_eq!(r.get_status_code(), HttpStatus::CREATED);
    assert!(r.get_headers().contains_header(HttpHeaders::LOCATION));
    assert_eq!(
        r.get_headers().get_first(HttpHeaders::LOCATION),
        Some("location")
    );
    assert!(r.get_body().is_none());
    let _ = ResponseEntity::created("location")
        .header("MyResponseHeader", &["MyValue"])
        .body("Hello World");
}

#[test]
fn response_entity_tests__accepted_no_body() {
    let r: ResponseEntity<()> = ResponseEntity::accepted().build();
    assert_eq!(r.get_status_code(), HttpStatus::ACCEPTED);
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__accepted_no_body_with_alternative_body_type() {
    let r: ResponseEntity<String> = ResponseEntity::accepted().build();
    assert_eq!(r.get_status_code(), HttpStatus::ACCEPTED);
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__no_content() {
    let r: ResponseEntity<()> = ResponseEntity::no_content().build();
    assert_eq!(r.get_status_code(), HttpStatus::NO_CONTENT);
}

#[test]
fn response_entity_tests__bad_request() {
    let r: ResponseEntity<()> = ResponseEntity::bad_request().build();
    assert_eq!(r.get_status_code(), HttpStatus::BAD_REQUEST);
}

#[test]
fn response_entity_tests__not_found() {
    let r: ResponseEntity<()> = ResponseEntity::not_found().build();
    assert_eq!(r.get_status_code(), HttpStatus::NOT_FOUND);
}

#[test]
fn response_entity_tests__unprocessable_content() {
    let r = ResponseEntity::unprocessable_content().body("error");
    assert_eq!(r.get_status_code(), HttpStatus::UNPROCESSABLE_CONTENT);
    assert_eq!(r.get_body(), Some(&"error"));
}

#[test]
fn response_entity_tests__unprocessable_entity() {
    let r = ResponseEntity::unprocessable_entity().body("error");
    assert_eq!(r.get_status_code(), HttpStatus::UNPROCESSABLE_ENTITY);
    assert_eq!(r.get_body(), Some(&"error"));
}

#[test]
fn response_entity_tests__internal_server_error() {
    let r = ResponseEntity::internal_server_error().body("error");
    assert_eq!(r.get_status_code(), HttpStatus::INTERNAL_SERVER_ERROR);
    assert_eq!(r.get_body(), Some(&"error"));
}

#[test]
fn response_entity_tests__headers() {
    let mut seen = 0;
    let r: ResponseEntity<()> = ResponseEntity::ok()
        .allow(&[HttpMethod::GET])
        .last_modified(12345)
        .location("location")
        .content_length(67890)
        .content_type(&MediaType::text_plain())
        .headers_with(|h| seen = h.size())
        .build();
    assert_eq!(seen, 5);
    let h = r.get_headers();
    assert_eq!(h.get_first(HttpHeaders::ALLOW), Some("GET"));
    assert_eq!(
        h.get_first(HttpHeaders::LAST_MODIFIED),
        Some("Thu, 01 Jan 1970 00:00:12 GMT")
    );
    assert_eq!(h.get_first(HttpHeaders::LOCATION), Some("location"));
    assert_eq!(h.get_first(HttpHeaders::CONTENT_LENGTH), Some("67890"));
    assert_eq!(h.get_first(HttpHeaders::CONTENT_TYPE), Some("text/plain"));
    assert!(r.get_body().is_none());
}

#[test]
fn response_entity_tests__etagheader() {
    let r: ResponseEntity<()> = ResponseEntity::ok().etag(Some("\"foo\"")).build();
    assert_eq!(r.get_headers().get_etag(), Some("\"foo\""));
    let r: ResponseEntity<()> = ResponseEntity::ok().etag(Some("foo")).build();
    assert_eq!(r.get_headers().get_etag(), Some("\"foo\""));
    let r: ResponseEntity<()> = ResponseEntity::ok().etag(Some("W/\"foo\"")).build();
    assert_eq!(r.get_headers().get_etag(), Some("W/\"foo\""));
    let r: ResponseEntity<()> = ResponseEntity::ok().etag(None).build();
    assert_eq!(r.get_headers().get_etag(), None);
}

#[test]
fn response_entity_tests__headers_copy() {
    let mut custom = HttpHeaders::new();
    custom.set("X-CustomHeader", "vale");
    let r: ResponseEntity<()> = ResponseEntity::ok().headers(Some(&custom)).build();
    assert_eq!(r.get_status_code(), HttpStatus::OK);
    assert_eq!(r.get_headers().size(), 1);
    assert_eq!(r.get_headers().get("X-CustomHeader").unwrap().len(), 1);
    assert_eq!(r.get_headers().get_first("X-CustomHeader"), Some("vale"));
}

#[test]
fn response_entity_tests__headers_copy_with_empty_and_null() {
    let empty: ResponseEntity<()> = ResponseEntity::ok()
        .headers(Some(&HttpHeaders::new()))
        .build();
    let null: ResponseEntity<()> = ResponseEntity::ok().headers(None).build();
    assert_eq!(empty.get_status_code(), HttpStatus::OK);
    assert!(empty.get_headers().is_empty());
    assert_eq!(format!("{null:?}"), format!("{empty:?}"));
}

#[test]
fn response_entity_tests__empty_cache_control() {
    let r = ResponseEntity::status(HttpStatus::OK)
        .cache_control(CacheControl::empty())
        .body(42);
    assert!(!r.get_headers().contains_header(HttpHeaders::CACHE_CONTROL));
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__cache_control() {
    let r = ResponseEntity::status(HttpStatus::OK)
        .cache_control(
            CacheControl::max_age(Duration::from_secs(3600))
                .cache_private()
                .must_revalidate()
                .proxy_revalidate()
                .s_max_age(Duration::from_secs(1800)),
        )
        .body(42);
    assert!(r.get_headers().contains_header(HttpHeaders::CACHE_CONTROL));
    assert_eq!(
        r.get_headers().get_cache_control().as_deref(),
        Some("max-age=3600, must-revalidate, private, proxy-revalidate, s-maxage=1800")
    );
}

#[test]
fn response_entity_tests__cache_control_no_cache() {
    let r = ResponseEntity::status(HttpStatus::OK)
        .cache_control(CacheControl::no_store())
        .body(42);
    assert_eq!(
        r.get_headers().get_cache_control().as_deref(),
        Some("no-store")
    );
}

#[test]
fn response_entity_tests__status_code_as_int() {
    let r = ResponseEntity::status(200).body(42);
    assert_eq!(r.get_status_code().value(), 200);
    assert_eq!(r.get_body(), Some(&42));
}

#[test]
fn response_entity_tests__custom_status_code() {
    let r = ResponseEntity::status(299).body(42);
    assert_eq!(r.get_status_code().value(), 299);
}

// ---------------------------------------------------------------------- ProblemDetailTests

fn hash(p: &ProblemDetail) -> u64 {
    let mut h = DefaultHasher::new();
    p.hash(&mut h);
    h.finish()
}

#[test]
fn problem_detail_tests__equals_and_hash_code() {
    let pd1 = ProblemDetail::for_status(500);
    let pd2 = ProblemDetail::for_status(HttpStatus::INTERNAL_SERVER_ERROR);
    let pd3 = ProblemDetail::for_status(HttpStatus::NOT_FOUND);
    let pd4 = ProblemDetail::for_status_and_detail(HttpStatus::NOT_FOUND, "some detail");
    assert_eq!(pd1, pd2);
    assert_eq!(hash(&pd1), hash(&pd2));
    assert_ne!(pd3, pd4);
    assert_ne!(hash(&pd3), hash(&pd4));
    assert_ne!(pd1, pd3);
    assert_ne!(pd1, pd4);
    assert_ne!(pd2, pd3);
    assert_ne!(hash(&pd1), hash(&pd3));
}

#[test]
fn problem_detail_tests__equals_and_hash_code_with_deserialization() {
    let original = ProblemDetail::for_status(500);
    let bytes = serde_json::to_vec(&original).unwrap();
    let de: ProblemDetail = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(original, de);
    assert_eq!(hash(&original), hash(&de));
}
