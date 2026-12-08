//! Response matcher ports from spring-test v7.0.11. See `../PORTS.md`.
#![allow(non_snake_case)]

use ultrafast_test::{
    JsonCompareMode, ResultMatcher, content, eq, header, json_path, json_path_at, no_redirect,
    redirected_url, status,
};
use ultrafast_webmvc::{Response, web::HttpStatus};

const JSON: &str = r#"{"str":"foo","utf8Str":"Příliš","num":5,"bool":true,"arr":[42],"colorMap":{"red":"rojo"},"emptyString":"","emptyArray":[],"emptyMap":{}}"#;
const CONTENT: &str = r#"{"foo":"bar","foo array":["foo","bar"]}"#;

fn response(body: impl Into<bytes::Bytes>) -> Response {
    let mut r = Response::new();
    r.set_header("Content-Type", "application/json");
    r.set_body(body);
    r
}

fn passes(m: impl ResultMatcher, r: &Response) {
    m.check(r).unwrap();
}

fn fails(m: impl ResultMatcher, r: &Response, diagnostic: &str) {
    let result = m.check(r).unwrap_err().to_string();
    assert!(
        result.contains(diagnostic),
        "expected diagnostic {diagnostic:?}, got {result:?}"
    );
}

fn redirect(target: &str) -> Response {
    let mut r = Response::new();
    r.set_status(HttpStatus::FOUND);
    r.set_header("Location", target);
    r
}

#[test]
fn json_path_result_matchers_tests__value_with_value_mismatch() {
    fails(
        json_path("$.str", eq("bogus")),
        &response(JSON),
        r#"expected equal to "bogus", got "foo""#,
    );
}

#[test]
fn json_path_result_matchers_tests__value_with_direct_match() {
    passes(json_path("$.str", eq("foo")), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__utf8_value_with_direct_match() {
    passes(json_path("$.utf8Str", eq("Příliš")), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__value_with_matcher() {
    passes(
        json_path_at("$.str").value_matching("foo", |v| v.as_str() == Some("foo")),
        &response(JSON),
    );
}

#[test]
fn json_path_result_matchers_tests__value_with_matcher_and_mismatch() {
    fails(
        json_path_at("$.str").value_matching("bogus", |v| v.as_str() == Some("bogus")),
        &response(JSON),
        "expected bogus",
    );
}

#[test]
fn json_path_result_matchers_tests__value_with_json_prefix_not_configured() {
    fails(
        json_path("$.str", "foo"),
        &response(format!("prefix{JSON}")),
        "invalid response JSON",
    );
}

#[test]
fn json_path_result_matchers_tests__value_with_json_wrong_prefix() {
    fails(
        json_path_at("$.str").prefix("wrong").value("foo"),
        &response(format!("prefix{JSON}")),
        "JSON prefix",
    );
}

#[test]
fn json_path_result_matchers_tests__value_with_json_prefix() {
    passes(
        json_path_at("$.str").prefix("prefix").value("foo"),
        &response(format!("prefix{JSON}")),
    );
}

#[test]
fn json_path_result_matchers_tests__prefix_with_payload_not_long_enough() {
    fails(
        json_path_at("$.str").prefix("prefix").value("foo"),
        &response("test"),
        "JSON prefix",
    );
}

#[test]
fn json_path_result_matchers_tests__exists() {
    passes(json_path_at("$.str").exists(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__exists_for_an_empty_array() {
    passes(json_path_at("$.emptyArray").exists(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__exists_for_an_empty_map() {
    passes(json_path_at("$.emptyMap").exists(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__exists_no_match() {
    fails(
        json_path_at("$.bogus").exists(),
        &response(JSON),
        "exists and is not null",
    );
}

#[test]
fn json_path_result_matchers_tests__does_not_exist() {
    passes(json_path_at("$.bogus").does_not_exist(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__does_not_exist_no_match() {
    fails(
        json_path_at("$.str").does_not_exist(),
        &response(JSON),
        "is missing or null",
    );
}

#[test]
fn json_path_result_matchers_tests__does_not_exist_for_an_empty_array() {
    fails(
        json_path_at("$.emptyArray").does_not_exist(),
        &response(JSON),
        "is missing or null",
    );
}

#[test]
fn json_path_result_matchers_tests__does_not_exist_for_an_empty_map() {
    fails(
        json_path_at("$.emptyMap").does_not_exist(),
        &response(JSON),
        "is missing or null",
    );
}

#[test]
fn json_path_result_matchers_tests__is_empty_for_an_empty_string() {
    passes(json_path_at("$.emptyString").is_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_empty_for_an_empty_array() {
    passes(json_path_at("$.emptyArray").is_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_empty_for_an_empty_map() {
    passes(json_path_at("$.emptyMap").is_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_string() {
    passes(json_path_at("$.str").is_not_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_number() {
    passes(json_path_at("$.num").is_not_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_boolean() {
    passes(json_path_at("$.bool").is_not_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_array() {
    passes(json_path_at("$.arr").is_not_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_map() {
    passes(json_path_at("$.colorMap").is_not_empty(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_an_empty_string() {
    fails(
        json_path_at("$.emptyString").is_not_empty(),
        &response(JSON),
        "is not empty",
    );
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_an_empty_array() {
    fails(
        json_path_at("$.emptyArray").is_not_empty(),
        &response(JSON),
        "is not empty",
    );
}

#[test]
fn json_path_result_matchers_tests__is_not_empty_for_an_empty_map() {
    fails(
        json_path_at("$.emptyMap").is_not_empty(),
        &response(JSON),
        "is not empty",
    );
}

#[test]
fn json_path_result_matchers_tests__is_array() {
    passes(json_path_at("$.arr").is_array(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_array_for_an_empty_array() {
    passes(json_path_at("$.emptyArray").is_array(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_array_no_match() {
    fails(
        json_path_at("$.bar").is_array(),
        &response(JSON),
        "is an array",
    );
}

#[test]
fn json_path_result_matchers_tests__is_map() {
    passes(json_path_at("$.colorMap").is_map(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_map_for_an_empty_map() {
    passes(json_path_at("$.emptyMap").is_map(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_map_no_match() {
    fails(
        json_path_at("$.bar").is_map(),
        &response(JSON),
        "is an object",
    );
}

#[test]
fn json_path_result_matchers_tests__is_boolean() {
    passes(json_path_at("$.bool").is_boolean(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_boolean_no_match() {
    fails(
        json_path_at("$.str").is_boolean(),
        &response(JSON),
        "is a boolean",
    );
}

#[test]
fn json_path_result_matchers_tests__is_number() {
    passes(json_path_at("$.num").is_number(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_number_no_match() {
    fails(
        json_path_at("$.str").is_number(),
        &response(JSON),
        "is a number",
    );
}

#[test]
fn json_path_result_matchers_tests__is_string() {
    passes(json_path_at("$.str").is_string(), &response(JSON));
}

#[test]
fn json_path_result_matchers_tests__is_string_no_match() {
    fails(
        json_path_at("$.arr").is_string(),
        &response(JSON),
        "is a string",
    );
}

#[test]
fn content_result_matchers_tests__type_matches() {
    passes(
        content().content_type("application/json"),
        &response(CONTENT),
    );
}

#[test]
fn content_result_matchers_tests__type_no_match() {
    fails(
        content().content_type("text/plain"),
        &response(CONTENT),
        "Content-Type",
    );
}

#[test]
fn content_result_matchers_tests__string() {
    passes(content().string(CONTENT), &response(CONTENT));
}

#[test]
fn content_result_matchers_tests__string_matcher() {
    passes(
        content().string_matching("equal to fixture", |s| s == CONTENT),
        &response(CONTENT),
    );
}

#[test]
fn content_result_matchers_tests__string_matcher_no_match() {
    fails(
        content().string_matching("bogus", |s| s == "bogus"),
        &response(CONTENT),
        "bogus",
    );
}

#[test]
fn content_result_matchers_tests__bytes() {
    passes(content().bytes(CONTENT.as_bytes()), &response(CONTENT));
}

#[test]
fn content_result_matchers_tests__bytes_no_match() {
    fails(
        content().bytes(b"bogus".as_slice()),
        &response(CONTENT),
        "response bytes",
    );
}

#[test]
fn content_result_matchers_tests__json_lenient_match() {
    passes(
        content().json("{\n \"foo\" : \"bar\" \n}", JsonCompareMode::Lenient),
        &response(CONTENT),
    );
}

#[test]
fn content_result_matchers_tests__json_strict_match() {
    for expected in [
        r#"{ "foo": "bar", "foo array": ["foo", "bar"] }"#,
        r#"{"foo array":["foo","bar"], "foo":"bar"}"#,
    ] {
        passes(
            content().json(expected, JsonCompareMode::Strict),
            &response(CONTENT),
        );
    }
}

#[test]
fn content_result_matchers_tests__json_lenient_no_match() {
    fails(
        content().json(r#"{"fooo":"bar"}"#, JsonCompareMode::Lenient),
        &response(CONTENT),
        "fooo",
    );
}

#[test]
fn content_result_matchers_tests__json_strict_no_match() {
    fails(
        content().json(
            r#"{"foo":"bar", "foo array":["bar","foo"]}"#,
            JsonCompareMode::Strict,
        ),
        &response(CONTENT),
        "JSON (Strict)",
    );
}

#[test]
fn content_result_matchers_tests__json_utf8_match() {
    let doc = r#"{"name":"Jürgen"}"#;
    passes(
        content().json(doc, JsonCompareMode::Lenient),
        &response(doc),
    );
}

#[test]
fn mock_mvc_result_matchers_tests__redirect() {
    passes(redirected_url("/resource/1"), &redirect("/resource/1"));
}

#[test]
fn mock_mvc_result_matchers_tests__redirect_with_null_asserts_no_redirect_occurred() {
    passes(no_redirect(), &Response::new());
}

#[test]
fn mock_mvc_result_matchers_tests__redirect_non_matching() {
    fails(
        redirected_url("/resource/2"),
        &redirect("/resource/1"),
        r#"expected Some("/resource/2"), got Some("/resource/1")"#,
    );
}

#[test]
fn mock_mvc_result_matchers_tests__redirect_non_matching_because_not_redirect() {
    let mut r = Response::new();
    r.set_header("Location", "/resource/1");
    fails(redirected_url("/resource/1"), &r, "got None");
}

#[test]
fn mock_mvc_result_matchers_tests__redirect_with_null_non_matching_because_redirect_occurred() {
    fails(no_redirect(), &redirect("/resource/1"), "expected None");
}

#[test]
fn status_result_matchers_tests__http_status_code_result_matchers() {
    for &code in HttpStatus::VALUES {
        let mut r = Response::new();
        r.set_status(code);
        passes(status().is(code), &r);
        fails(status().is(code.value() + 1), &r, "HTTP status");
    }
}

#[test]
fn status_result_matchers_tests__status_ranges() {
    for &code in HttpStatus::VALUES {
        let mut r = Response::new();
        r.set_status(code);
        use ultrafast_webmvc::web::Series;
        let class = match code.series() {
            Series::INFORMATIONAL => 1,
            Series::SUCCESSFUL => 2,
            Series::REDIRECTION => 3,
            Series::CLIENT_ERROR => 4,
            Series::SERVER_ERROR => 5,
        };
        passes(status().is_class(class), &r);
        fails(status().is_class(class % 5 + 1), &r, "expected HTTP");
    }
}

#[test]
fn header_result_matchers_tests__match_date_formatted_with_http_headers() {
    let mut r = Response::new();
    let date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_538_697_600);
    let mut upstream = ultrafast_webmvc::web::HttpHeaders::new();
    upstream.set_date_header("myDate", date);
    r.set_header("d", upstream.get_first("myDate").unwrap());
    assert_eq!(
        r.headers().get_first("d"),
        Some("Fri, 05 Oct 2018 00:00:00 GMT")
    );
    passes(header().date("d", date), &r);
}

#[test]
fn lenient_arrays_require_a_complete_one_to_one_assignment() {
    let expected = r#"[{"a":1},{"a":1,"b":2}]"#;
    let actual = response(r#"[{"b":2,"a":1},{"a":1,"other":3}]"#);
    passes(content().json(expected, JsonCompareMode::Lenient), &actual);
    fails(
        content().json(expected, JsonCompareMode::Strict),
        &actual,
        "JSON (Strict)",
    );
    fails(
        content().json(r#"[1,1]"#, JsonCompareMode::Lenient),
        &response("[1,2]"),
        "JSON (Lenient)",
    );
}

#[test]
fn definite_paths_distinguish_null_missing_and_bad_syntax() {
    let r = response(r#"{"a.b":[null,{"c]d":42}]}"#);
    passes(json_path(r#"$["a.b"][1]["c]d"]"#, 42), &r);
    passes(json_path_at(r#"$["a.b"][0]"#).has_json_path(), &r);
    passes(json_path_at(r#"$["a.b"][0]"#).does_not_exist(), &r);
    passes(json_path_at(r#"$["a.b"][2]"#).does_not_have_json_path(), &r);
    fails(
        json_path_at(r#"$["a.b"][0]"#).does_not_have_json_path(),
        &r,
        "got null",
    );
    fails(
        json_path_at("$..x").does_not_exist(),
        &r,
        "invalid definite JSON path",
    );
}

#[test]
fn header_matchers_keep_order_and_distinguish_absence() {
    let mut r = Response::new();
    r.headers_mut().add("X-Tag", "a");
    r.headers_mut().add("x-tag", "b");
    passes(header().exists("X-TAG"), &r);
    passes(header().string("x-tag", "a"), &r);
    passes(header().values("x-tag", &["a", "b"]), &r);
    fails(header().values("x-tag", &["b", "a"]), &r, "header x-tag");
    passes(header().does_not_exist("Not-Here"), &r);
}
