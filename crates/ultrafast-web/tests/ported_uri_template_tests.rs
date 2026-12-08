//! Ports of the expansion half of Spring's `org.springframework.web.util.UriTemplateTests` and of
//! `org.springframework.http.converter.json.ProblemDetailJacksonMixinTests`.
//!
//! ultrafast has no `UriTemplate` type. Spring's `UriTemplate` parses the template with
//! `UriComponentsBuilder.fromUriString(template).build()` and its `expand(..)` is
//! `uriComponents.expand(..).encode().toUri()`; `expand` below is that same composition over
//! ultrafast's `UriComponentsBuilder`. The matching half (`matches`/`match`/`getVariableNames`)
//! has no counterpart and is listed in `docs/compat/gaps-spring-web.md`.
//!
//! `ProblemDetail` serializes through serde with the field layout of Spring's Jackson mixin.
#![allow(non_snake_case)]

use std::collections::HashMap;

use serde_json::{Value, json};
use ultrafast_web::{HttpStatus, ProblemDetail, UriComponentsBuilder};

/// Spring: `new UriTemplate(template).expand(values...)`.
fn expand(template: &str, values: &[&str]) -> Result<String, String> {
    UriComponentsBuilder::from_uri_string(template)?
        .build()
        .expand(values)?
        .encode()
        .to_uri()
}

/// Spring: `new UriTemplate(template).expand(map)`.
fn expand_map(template: &str, values: &HashMap<&str, &str>) -> Result<String, String> {
    UriComponentsBuilder::from_uri_string(template)?
        .build()
        .expand_map(values)?
        .encode()
        .to_uri()
}

#[test]
fn uri_template_tests__empty_path_does_not_throw_exception() {
    assert!(UriComponentsBuilder::from_uri_string("").is_ok());
}

#[test]
fn uri_template_tests__expand_var_args() {
    let result = expand("/hotels/{hotel}/bookings/{booking}", &["1", "42"]).unwrap();
    assert_eq!(result, "/hotels/1/bookings/42");
}

#[test]
fn uri_template_tests__expand_var_args_from_empty() {
    assert_eq!(expand("", &[]).unwrap(), "");
    assert_eq!(expand("", &["1", "42"]).unwrap(), "");
}

#[test]
fn uri_template_tests__expand_var_args_not_enough_variables() {
    assert!(expand("/hotels/{hotel}/bookings/{booking}", &["1"]).is_err());
}

#[test]
fn uri_template_tests__expand_map() {
    let vars = HashMap::from([("booking", "42"), ("hotel", "1")]);
    let result = expand_map("/hotels/{hotel}/bookings/{booking}", &vars).unwrap();
    assert_eq!(result, "/hotels/1/bookings/42");
}

#[test]
fn uri_template_tests__expand_map_encoded() {
    let vars = HashMap::from([("hotel", "Z\u{00fc}rich")]);
    let result = expand_map("/hotel list/{hotel}", &vars).unwrap();
    assert_eq!(result, "/hotel%20list/Z%C3%BCrich");
}

#[test]
fn uri_template_tests__expand_map_unbound_variables() {
    let vars = HashMap::from([("booking", "42"), ("bar", "1")]);
    assert!(expand_map("/hotels/{hotel}/bookings/{booking}", &vars).is_err());
}

#[test]
fn uri_template_tests__expand_encoded() {
    let result = expand("/hotel list/{hotel}", &["Z\u{00fc}rich"]).unwrap();
    assert_eq!(result, "/hotel%20list/Z%C3%BCrich");
}

#[test]
fn uri_template_tests__expand_with_dollar() {
    assert_eq!(expand("/{a}", &["$replacement"]).unwrap(), "/$replacement");
}

#[test]
fn uri_template_tests__expand_with_at_sign() {
    assert_eq!(
        expand("http://localhost/query={query}", &["foo@bar"]).unwrap(),
        "http://localhost/query=foo@bar"
    );
}

/// Spring: `JSONAssert.assertEquals(expected, output, false)` (lenient: extra fields allowed).
fn assert_json_lenient(expected: &str, actual: &Value) {
    let expected: Value = serde_json::from_str(expected).unwrap();
    for (k, v) in expected.as_object().unwrap() {
        assert_eq!(actual.get(k), Some(v), "field {k} in {actual}");
    }
}

#[test]
fn problem_detail_jackson_mixin_tests__write_status_and_headers() {
    let detail = ProblemDetail::for_status_and_detail(HttpStatus::BAD_REQUEST, "Missing header");
    let output = serde_json::to_value(&detail).unwrap();
    assert_json_lenient(
        r#"{"title": "Bad Request", "status": 400, "detail": "Missing header"}"#,
        &output,
    );
}

#[test]
fn problem_detail_jackson_mixin_tests__write_custom_property() {
    let mut detail =
        ProblemDetail::for_status_and_detail(HttpStatus::BAD_REQUEST, "Missing header");
    detail.set_property("host", "abc.org");
    detail.set_property("user", Value::Null);
    let output = serde_json::to_value(&detail).unwrap();
    assert_json_lenient(
        r#"{"title": "Bad Request", "status": 400, "detail": "Missing header",
            "host": "abc.org", "user": null}"#,
        &output,
    );
}

#[test]
fn problem_detail_jackson_mixin_tests__read_custom_property() {
    let detail: ProblemDetail = serde_json::from_str(
        r#"{
            "type": "about:blank",
            "title": "Bad Request",
            "status": 400,
            "detail": "Missing header",
            "host": "abc.org",
            "user": null
        }"#,
    )
    .unwrap();
    assert_eq!(detail.get_type(), "about:blank");
    assert_eq!(detail.get_title(), Some("Bad Request"));
    assert_eq!(detail.get_status(), HttpStatus::BAD_REQUEST.value());
    assert_eq!(detail.get_detail(), Some("Missing header"));
    assert_eq!(detail.get_properties().get("host"), Some(&json!("abc.org")));
    assert_eq!(detail.get_properties().get("user"), Some(&Value::Null));
}
