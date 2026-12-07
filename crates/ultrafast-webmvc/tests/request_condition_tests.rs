//! Ports of Spring's `mvc.condition` tests: `RequestMethodsRequestConditionTests`,
//! `ParamsRequestConditionTests`, `HeadersRequestConditionTests`,
//! `ConsumesRequestConditionTests` and `ProducesRequestConditionTests`.
#![allow(non_snake_case)]

use std::cmp::Ordering::{Equal, Greater, Less};

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::Request;
use ultrafast_webmvc::condition::{
    ConsumesRequestCondition, HeadersRequestCondition, ParamsRequestCondition,
    ProducesRequestCondition, RequestMethodsRequestCondition,
};

fn req(method: &str, uri: &str, headers: &[(&str, &str)]) -> Request {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    Request::new(HttpMethod::value_of(method), uri, h, Bytes::new())
}

fn get(headers: &[(&str, &str)]) -> Request {
    req("GET", "/", headers)
}

// ------------------------------------------------------------------ RequestMethodsRequestCondition

fn methods(m: &[HttpMethod]) -> RequestMethodsRequestCondition {
    RequestMethodsRequestCondition::new(m)
}

fn test_match(c: &RequestMethodsRequestCondition, m: HttpMethod) {
    let actual = c
        .get_matching_condition(&req(m.name(), "", &[]))
        .expect("match");
    assert_eq!(actual.get_methods(), &[m]);
}

fn test_no_match(c: &RequestMethodsRequestCondition, m: HttpMethod) {
    assert!(c.get_matching_condition(&req(m.name(), "", &[])).is_none());
}

#[test]
fn request_methods_request_condition_tests__get_matching_condition() {
    use HttpMethod::*;
    test_match(&methods(&[GET]), GET);
    test_match(&methods(&[GET, POST]), GET);
    test_no_match(&methods(&[GET]), POST);
}

#[test]
fn request_methods_request_condition_tests__get_matching_condition_with_http_head() {
    use HttpMethod::*;
    test_match(&methods(&[HEAD]), HEAD);
    test_match(&methods(&[GET]), GET);
    test_no_match(&methods(&[POST]), HEAD);
}

#[test]
fn request_methods_request_condition_tests__get_matching_condition_with_empty_conditions() {
    let c = methods(&[]);
    for m in HttpMethod::values() {
        if m != HttpMethod::OPTIONS {
            assert!(c.get_matching_condition(&req(m.name(), "", &[])).is_some());
        }
    }
    test_no_match(&c, HttpMethod::OPTIONS);
}

#[test]
fn request_methods_request_condition_tests__get_matching_condition_with_custom_method() {
    let r = req("PROPFIND", "", &[]);
    assert!(methods(&[]).get_matching_condition(&r).is_some());
    assert!(
        methods(&[HttpMethod::GET, HttpMethod::POST])
            .get_matching_condition(&r)
            .is_none()
    );
}

#[test]
fn request_methods_request_condition_tests__get_matching_condition_with_cors_pre_flight() {
    let r = req(
        "OPTIONS",
        "",
        &[
            ("Origin", "https://example.com"),
            (HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "PUT"),
        ],
    );
    assert!(methods(&[]).get_matching_condition(&r).is_some());
    assert!(
        methods(&[HttpMethod::PUT])
            .get_matching_condition(&r)
            .is_some()
    );
    assert!(
        methods(&[HttpMethod::DELETE])
            .get_matching_condition(&r)
            .is_none()
    );
}

#[test]
fn request_methods_request_condition_tests__compare_to() {
    use HttpMethod::*;
    let c1 = methods(&[GET, HEAD]);
    let c2 = methods(&[POST]);
    let c3 = methods(&[]);
    let r = get(&[]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
    assert_eq!(c2.compare_to(&c3, &r), Less);
    assert_eq!(c1.compare_to(&c1, &r), Equal);
}

#[test]
fn request_methods_request_condition_tests__combine() {
    let r = methods(&[HttpMethod::GET]).combine(&methods(&[HttpMethod::POST]));
    assert_eq!(r.get_methods().len(), 2);
}

// ---------------------------------------------------------------------- ParamsRequestCondition

fn params(p: &[&str]) -> ParamsRequestCondition {
    ParamsRequestCondition::new(p)
}

#[test]
fn params_request_condition_tests__param_equals() {
    assert_eq!(params(&["foo"]), params(&["foo"]));
    assert_ne!(params(&["foo"]), params(&["bar"]));
    assert_ne!(params(&["foo"]), params(&["FOO"]));
    assert_eq!(params(&["foo=bar"]), params(&["foo=bar"]));
    assert_ne!(params(&["foo=bar"]), params(&["FOO=bar"]));
}

#[test]
fn params_request_condition_tests__param_present() {
    let r = req("GET", "/?foo=", &[]);
    assert!(params(&["foo"]).get_matching_condition(&r).is_some());
}

#[test]
fn params_request_condition_tests__param_present_null_value() {
    let r = req("GET", "/?foo", &[]);
    assert!(params(&["foo"]).get_matching_condition(&r).is_some());
}

#[test]
fn params_request_condition_tests__param_present_no_match() {
    let r = get(&[("bar", "")]);
    assert!(params(&["foo"]).get_matching_condition(&r).is_none());
}

#[test]
fn params_request_condition_tests__param_not_present() {
    assert!(
        params(&["!foo"])
            .get_matching_condition(&get(&[]))
            .is_some()
    );
}

#[test]
fn params_request_condition_tests__param_value_match() {
    let r = req("GET", "/?foo=bar", &[]);
    assert!(params(&["foo=bar"]).get_matching_condition(&r).is_some());
}

#[test]
fn params_request_condition_tests__param_value_no_match() {
    let r = req("GET", "/?foo=bazz", &[]);
    assert!(params(&["foo=bar"]).get_matching_condition(&r).is_none());
}

#[test]
fn params_request_condition_tests__compare_to() {
    let r = get(&[]);
    let c1 = params(&["foo", "bar", "baz"]);
    let c2 = params(&["foo=a", "bar"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn params_request_condition_tests__compare_to_with_more_specific_match_by_value() {
    let r = get(&[]);
    assert_eq!(
        params(&["response_type=code"]).compare_to(&params(&["response_type"]), &r),
        Less
    );
}

#[test]
fn params_request_condition_tests__compare_to_with_negated_match() {
    let r = get(&[]);
    assert_eq!(
        params(&["response_type!=code"]).compare_to(&params(&["response_type"]), &r),
        Equal
    );
}

#[test]
fn params_request_condition_tests__combine_with_other_empty() {
    let c1 = params(&["foo=bar"]);
    assert_eq!(c1.combine(&params(&[])), c1);
}

#[test]
fn params_request_condition_tests__combine_with_this_empty() {
    let c2 = params(&["foo=bar"]);
    assert_eq!(params(&[]).combine(&c2), c2);
}

#[test]
fn params_request_condition_tests__combine() {
    let r = params(&["foo=bar"]).combine(&params(&["foo=baz"]));
    assert_eq!(r.get_expressions().len(), 2);
}

// --------------------------------------------------------------------- HeadersRequestCondition

fn headers(h: &[&str]) -> HeadersRequestCondition {
    HeadersRequestCondition::new(h)
}

#[test]
fn headers_request_condition_tests__header_equals() {
    assert_eq!(headers(&["foo"]), headers(&["foo"]));
    assert_eq!(headers(&["FOO"]), headers(&["foo"]));
    assert_ne!(headers(&["bar"]), headers(&["foo"]));
    assert_eq!(headers(&["foo=bar"]), headers(&["foo=bar"]));
    assert_eq!(headers(&["FOO=bar"]), headers(&["foo=bar"]));
}

#[test]
fn headers_request_condition_tests__header_present() {
    // Spring keeps an `accept` name-only expression in the headers condition.
    let c = HeadersRequestCondition::new(&["accept"]);
    let r = get(&[("Accept", "")]);
    assert!(c.get_matching_condition(&r).is_some());
}

#[test]
fn headers_request_condition_tests__header_present_no_match() {
    assert!(
        headers(&["foo"])
            .get_matching_condition(&get(&[("bar", "")]))
            .is_none()
    );
}

#[test]
fn headers_request_condition_tests__header_not_present() {
    assert!(
        headers(&["!accept"])
            .get_matching_condition(&get(&[]))
            .is_some()
    );
}

#[test]
fn headers_request_condition_tests__header_value_match() {
    assert!(
        headers(&["foo=bar"])
            .get_matching_condition(&get(&[("foo", "bar")]))
            .is_some()
    );
}

#[test]
fn headers_request_condition_tests__header_value_no_match() {
    assert!(
        headers(&["foo=bar"])
            .get_matching_condition(&get(&[("foo", "bazz")]))
            .is_none()
    );
}

#[test]
fn headers_request_condition_tests__header_case_sensitive_value_match() {
    assert!(
        headers(&["foo=Bar"])
            .get_matching_condition(&get(&[("foo", "bar")]))
            .is_none()
    );
}

#[test]
fn headers_request_condition_tests__header_value_match_negated() {
    assert!(
        headers(&["foo!=bar"])
            .get_matching_condition(&get(&[("foo", "baz")]))
            .is_some()
    );
}

#[test]
fn headers_request_condition_tests__header_value_no_match_negated() {
    assert!(
        headers(&["foo!=bar"])
            .get_matching_condition(&get(&[("foo", "bar")]))
            .is_none()
    );
}

#[test]
fn headers_request_condition_tests__compare_to() {
    let r = get(&[]);
    let c1 = headers(&["foo", "bar", "baz"]);
    let c2 = headers(&["foo=a", "bar"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn headers_request_condition_tests__compare_to_with_more_specific_match_by_value() {
    let r = get(&[]);
    let c1 = headers(&["foo=a"]);
    let c2 = headers(&["foo"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn headers_request_condition_tests__compare_to_with_negated_match() {
    let r = get(&[]);
    assert_eq!(
        headers(&["foo!=a"]).compare_to(&headers(&["foo"]), &r),
        Equal
    );
}

#[test]
fn headers_request_condition_tests__combine() {
    let r = headers(&["foo=bar"]).combine(&headers(&["foo=baz"]));
    assert_eq!(r.get_expressions().len(), 2);
}

#[test]
fn headers_request_condition_tests__get_matching_condition() {
    let r = get(&[("foo", "bar")]);
    let c = headers(&["foo"]);
    assert_eq!(c.get_matching_condition(&r), Some(c.clone()));
    assert!(headers(&["bar"]).get_matching_condition(&r).is_none());
}

// --------------------------------------------------------------------- ConsumesRequestCondition

fn consumes(c: &[&str]) -> ConsumesRequestCondition {
    ConsumesRequestCondition::new(c, &[]).unwrap()
}

fn with_ct(ct: &str) -> Request {
    get(&[("Content-Type", ct)])
}

fn media_strings(exprs: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = exprs.collect();
    v.sort();
    v
}

fn sorted(v: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

#[test]
fn consumes_request_condition_tests__consumes_match() {
    assert!(
        consumes(&["text/plain"])
            .get_matching_condition(&with_ct("text/plain"))
            .is_some()
    );
}

#[test]
fn consumes_request_condition_tests__negated_consumes_match() {
    assert!(
        consumes(&["!text/plain"])
            .get_matching_condition(&with_ct("text/plain"))
            .is_none()
    );
}

#[test]
fn consumes_request_condition_tests__get_consumable_media_types_negated_expression() {
    assert!(
        consumes(&["!application/xml"])
            .get_consumable_media_types()
            .is_empty()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_wildcard_match() {
    assert!(
        consumes(&["text/*"])
            .get_matching_condition(&with_ct("text/plain"))
            .is_some()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_multiple_match() {
    assert!(
        consumes(&["text/plain", "application/xml"])
            .get_matching_condition(&with_ct("text/plain"))
            .is_some()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_single_no_match() {
    assert!(
        consumes(&["text/plain"])
            .get_matching_condition(&with_ct("application/xml"))
            .is_none()
    );
}

#[test]
fn consumes_request_condition_tests__match_with_parameters() {
    let base = "application/hal+json";
    let a = format!("{base};profile=\"a\"");
    let b = format!("{base};profile=\"b\"");
    let upper = format!("{base};profile=\"A\"");
    assert!(
        consumes(&[&a])
            .get_matching_condition(&with_ct(&a))
            .is_some()
    );
    assert!(
        consumes(&[&a])
            .get_matching_condition(&with_ct(&b))
            .is_none()
    );
    assert!(
        consumes(&[&a])
            .get_matching_condition(&with_ct(base))
            .is_some()
    );
    assert!(
        consumes(&[base])
            .get_matching_condition(&with_ct(&a))
            .is_some()
    );
    assert!(
        consumes(&[&a])
            .get_matching_condition(&with_ct(&upper))
            .is_some()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_parse_error() {
    assert!(
        consumes(&["text/plain"])
            .get_matching_condition(&with_ct("01"))
            .is_none()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_parse_error_with_negation() {
    assert!(
        consumes(&["!text/plain"])
            .get_matching_condition(&with_ct("01"))
            .is_none()
    );
}

#[test]
fn consumes_request_condition_tests__consumes_no_content() {
    let mut c = consumes(&["text/plain"]);
    c.set_body_required(false);
    assert!(c.get_matching_condition(&get(&[])).is_some());
    assert!(
        c.get_matching_condition(&get(&[("Content-Length", "0")]))
            .is_some()
    );
    assert!(
        c.get_matching_condition(&get(&[("Content-Length", "21")]))
            .is_none()
    );
    assert!(
        c.get_matching_condition(&get(&[("Transfer-Encoding", "chunked")]))
            .is_none()
    );
}

#[test]
fn consumes_request_condition_tests__compare_to_single() {
    let r = get(&[]);
    let c1 = consumes(&["text/plain"]);
    let c2 = consumes(&["text/*"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn consumes_request_condition_tests__compare_to_multiple() {
    let r = get(&[]);
    let c1 = consumes(&["*/*", "text/plain"]);
    let c2 = consumes(&["text/*", "text/plain;q=0.7"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn consumes_request_condition_tests__combine() {
    let c2 = consumes(&["application/xml"]);
    assert_eq!(consumes(&["text/plain"]).combine(&c2), c2);
}

#[test]
fn consumes_request_condition_tests__combine_with_default() {
    let c1 = consumes(&["text/plain"]);
    assert_eq!(c1.combine(&consumes(&[])), c1);
}

#[test]
fn consumes_request_condition_tests__parse_consumes_and_headers() {
    let c = ConsumesRequestCondition::new(
        &["text/plain"],
        &["foo=bar", "content-type=application/xml,application/pdf"],
    )
    .unwrap();
    assert_eq!(
        media_strings(
            c.get_expressions()
                .iter()
                .map(|e| e.get_media_type().to_string())
        ),
        sorted(&["text/plain", "application/xml", "application/pdf"])
    );
}

#[test]
fn consumes_request_condition_tests__get_matching_condition() {
    let r = with_ct("text/plain");
    let result = consumes(&["text/plain", "application/xml"])
        .get_matching_condition(&r)
        .unwrap();
    assert_eq!(
        media_strings(
            result
                .get_expressions()
                .iter()
                .map(|e| e.get_media_type().to_string())
        ),
        sorted(&["text/plain"])
    );
    assert!(
        consumes(&["application/xml"])
            .get_matching_condition(&r)
            .is_none()
    );
}

// --------------------------------------------------------------------- ProducesRequestCondition

fn produces(p: &[&str]) -> ProducesRequestCondition {
    ProducesRequestCondition::new(p, &[]).unwrap()
}

fn accept(values: &[&str]) -> Request {
    let h: Vec<(&str, &str)> = values.iter().map(|v| ("Accept", *v)).collect();
    get(&h)
}

#[test]
fn produces_request_condition_tests__match() {
    assert!(
        produces(&["text/plain"])
            .get_matching_condition(&accept(&["text/plain"]))
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__match_negated() {
    assert!(
        produces(&["!text/plain"])
            .get_matching_condition(&accept(&["text/plain"]))
            .is_none()
    );
}

#[test]
fn produces_request_condition_tests__match_negated_without_accept_header() {
    let c = produces(&["!text/plain"]);
    assert!(c.get_matching_condition(&get(&[])).is_some());
    assert!(c.get_producible_media_types().is_empty());
}

#[test]
fn produces_request_condition_tests__get_producible_media_types() {
    assert!(
        produces(&["!application/xml"])
            .get_producible_media_types()
            .is_empty()
    );
}

#[test]
fn produces_request_condition_tests__match_wildcard() {
    assert!(
        produces(&["text/*"])
            .get_matching_condition(&accept(&["text/plain"]))
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__match_multiple() {
    assert!(
        produces(&["text/plain", "application/xml"])
            .get_matching_condition(&accept(&["text/plain"]))
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__match_single() {
    assert!(
        produces(&["text/plain"])
            .get_matching_condition(&accept(&["application/xml"]))
            .is_none()
    );
}

#[test]
fn produces_request_condition_tests__match_with_parameters() {
    let base = "application/atom+xml";
    let feed = format!("{base};type=feed");
    let entry = format!("{base};type=entry");
    assert!(
        produces(&[&feed])
            .get_matching_condition(&accept(&[&entry]))
            .is_none()
    );
    assert!(
        produces(&[&feed])
            .get_matching_condition(&accept(&[&feed]))
            .is_some()
    );
    assert!(
        produces(&[&feed])
            .get_matching_condition(&accept(&[base]))
            .is_some()
    );
    assert!(
        produces(&[base])
            .get_matching_condition(&accept(&[&feed]))
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__match_parse_error() {
    assert!(
        produces(&["text/plain"])
            .get_matching_condition(&accept(&["bogus"]))
            .is_none()
    );
}

#[test]
fn produces_request_condition_tests__match_parse_error_with_negation() {
    assert!(
        produces(&["!text/plain"])
            .get_matching_condition(&accept(&["bogus"]))
            .is_none()
    );
}

#[test]
fn produces_request_condition_tests__match_by_request_parameter() {
    let c = ProducesRequestCondition::new(&["text/plain"], &[]).unwrap();
    assert!(
        c.get_matching_condition(&req("GET", "/foo.txt", &[]))
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__match_with_negation_and_media_type_all_with_quality_parameter()
{
    let r = accept(&[
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,image/apng,*/*;q=0.8",
    ]);
    assert!(
        produces(&["!application/json"])
            .get_matching_condition(&r)
            .is_some()
    );
}

#[test]
fn produces_request_condition_tests__compare_to() {
    let html = produces(&["text/html"]);
    let xml = produces(&["application/xml"]);
    let none = produces(&[]);
    let r = accept(&["application/xml, text/html"]);
    assert_eq!(html.compare_to(&xml, &r), Greater);
    assert_eq!(xml.compare_to(&html, &r), Less);
    assert_eq!(xml.compare_to(&none, &r), Less);
    assert_eq!(none.compare_to(&xml, &r), Greater);
    assert_eq!(html.compare_to(&none, &r), Less);
    assert_eq!(none.compare_to(&html, &r), Greater);
    let r = accept(&["application/xml, text/*"]);
    assert_eq!(html.compare_to(&xml, &r), Greater);
    assert_eq!(xml.compare_to(&html, &r), Less);
    let r = accept(&["application/pdf"]);
    assert_eq!(html.compare_to(&xml, &r), Equal);
    assert_eq!(xml.compare_to(&html, &r), Equal);
    let r = accept(&["text/html;q=0.9,application/xml"]);
    assert_eq!(html.compare_to(&xml, &r), Greater);
    assert_eq!(xml.compare_to(&html, &r), Less);
}

#[test]
fn produces_request_condition_tests__compare_to_with_single_expression() {
    let r = accept(&["text/plain"]);
    let c1 = produces(&["text/plain"]);
    let c2 = produces(&["text/*"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn produces_request_condition_tests__compare_to_multiple_expressions() {
    let c1 = produces(&["*/*", "text/plain"]);
    let c2 = produces(&["text/*", "text/plain;q=0.7"]);
    let r = accept(&["text/plain"]);
    assert_eq!(c1.compare_to(&c2, &r), Greater);
    assert_eq!(c2.compare_to(&c1, &r), Less);
}

#[test]
fn produces_request_condition_tests__compare_to_multiple_expressions_and_multiple_accept_header_values()
 {
    let c1 = produces(&["text/*", "text/plain"]);
    let c2 = produces(&["application/*", "application/xml"]);
    let r = accept(&["text/plain", "application/xml"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
    let r = accept(&["application/xml", "text/plain"]);
    assert_eq!(c1.compare_to(&c2, &r), Greater);
    assert_eq!(c2.compare_to(&c1, &r), Less);
}

#[test]
fn produces_request_condition_tests__compare_to_media_type_all() {
    let r = get(&[]);
    let c1 = produces(&[]);
    let c2 = produces(&["application/json"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
    let c1 = produces(&["*/*"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
    let r = accept(&["*/*"]);
    let c1 = produces(&[]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
    let c1 = produces(&["*/*"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn produces_request_condition_tests__compare_to_media_type_all_with_parameter() {
    let r = accept(&["*/*;q=0.9"]);
    let c1 = produces(&[]);
    let c2 = produces(&["application/json"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn produces_request_condition_tests__compare_to_equal_match() {
    let r = accept(&["text/*"]);
    let c1 = produces(&["text/plain"]);
    let c2 = produces(&["text/xhtml"]);
    assert_eq!(c1.compare_to(&c2, &r), Less);
    assert_eq!(c2.compare_to(&c1, &r), Greater);
}

#[test]
fn produces_request_condition_tests__compare_empty_invalid_accept() {
    let r = accept(&["foo"]);
    assert_eq!(produces(&[]).compare_to(&produces(&[]), &r), Equal);
}

#[test]
fn produces_request_condition_tests__combine() {
    let c2 = produces(&["application/xml"]);
    assert_eq!(produces(&["text/plain"]).combine(&c2), c2);
}

#[test]
fn produces_request_condition_tests__combine_with_default() {
    let c1 = produces(&["text/plain"]);
    assert_eq!(c1.combine(&produces(&[])), c1);
}

#[test]
fn produces_request_condition_tests__instantiate_with_produces_and_header_conditions() {
    let c = ProducesRequestCondition::new(
        &["text/plain"],
        &["foo=bar", "accept=application/xml,application/pdf"],
    )
    .unwrap();
    assert_eq!(
        media_strings(
            c.get_expressions()
                .iter()
                .map(|e| e.get_media_type().to_string())
        ),
        sorted(&["text/plain", "application/xml", "application/pdf"])
    );
}

#[test]
fn produces_request_condition_tests__get_matching_condition() {
    let r = accept(&["text/plain"]);
    let result = produces(&["text/plain", "application/xml"])
        .get_matching_condition(&r)
        .unwrap();
    assert_eq!(
        media_strings(
            result
                .get_expressions()
                .iter()
                .map(|e| e.get_media_type().to_string())
        ),
        sorted(&["text/plain"])
    );
    assert!(
        produces(&["application/xml"])
            .get_matching_condition(&r)
            .is_none()
    );
}
