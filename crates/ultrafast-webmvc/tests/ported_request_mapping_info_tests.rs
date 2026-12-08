//! Ports of Spring's `PathPatternsRequestConditionTests` and `RequestMappingInfoTests`
//! (`org.springframework.web.servlet.mvc.condition` / `mvc.method`).
#![allow(non_snake_case)]

use std::cmp::Ordering::{Equal, Greater, Less};

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod, PathContainer, PathPatternParser};
use ultrafast_webmvc::Request;
use ultrafast_webmvc::RequestMappingInfo;
use ultrafast_webmvc::condition::PathPatternsRequestCondition;

fn req(method: &str, uri: &str, headers: &[(&str, &str)]) -> Request {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    Request::new(HttpMethod::value_of(method), uri, h, Bytes::new())
}

fn cond(patterns: &[&str]) -> PathPatternsRequestCondition {
    PathPatternsRequestCondition::new(&PathPatternParser::new(), patterns).expect("patterns parse")
}

fn path(p: &str) -> PathContainer {
    PathContainer::parse_path(p)
}

fn info(paths: &[&str]) -> RequestMappingInfo {
    RequestMappingInfo::paths(paths).build().unwrap()
}

// ------------------------------------------------------------ PathPatternsRequestConditionTests

#[test]
fn path_patterns_request_condition_tests__prepend_slash() {
    assert_eq!(cond(&["foo"]).get_pattern_values(), vec!["/foo"]);
}

#[test]
fn path_patterns_request_condition_tests__prepend_non_empty_patterns_only() {
    let values = cond(&[""]).get_pattern_values();
    assert_eq!(values[0], "", "Do not prepend empty patterns (SPR-8255)");
}

#[test]
fn path_patterns_request_condition_tests__get_direct_urls() {
    let c = cond(&["/something", "/else/**"]);
    assert_eq!(c.get_direct_paths(), vec!["/something"]);
}

#[test]
fn path_patterns_request_condition_tests__combine_one_pattern_with_empty_set() {
    let c1 = cond(&["/type1", "/type2"]);
    let c2 = cond(&[]);
    assert_eq!(c1.combine(&c2).unwrap(), cond(&["/type1", "/type2"]));

    let c1 = cond(&[]);
    let c2 = cond(&["/method1", "/method2"]);
    assert_eq!(c1.combine(&c2).unwrap(), cond(&["/method1", "/method2"]));
}

#[test]
fn path_patterns_request_condition_tests__combine_multiple_patterns() {
    let c1 = cond(&["/t1", "/t2"]);
    let c2 = cond(&["/m1", "/m2"]);
    assert_eq!(
        c1.combine(&c2).unwrap(),
        cond(&["/t1/m1", "/t1/m2", "/t2/m1", "/t2/m2"])
    );
}

#[test]
fn path_patterns_request_condition_tests__match_direct_path() {
    assert!(
        cond(&["/foo"])
            .get_matching_condition(&path("/foo"))
            .is_some()
    );
}

#[test]
fn path_patterns_request_condition_tests__match_pattern() {
    assert!(
        cond(&["/foo/*"])
            .get_matching_condition(&path("/foo/bar"))
            .is_some()
    );
}

#[test]
fn path_patterns_request_condition_tests__match_sort_patterns() {
    let c = cond(&["/**", "/foo/bar", "/foo/*"]);
    let m = c.get_matching_condition(&path("/foo/bar")).expect("match");
    let expected = cond(&["/foo/bar", "/foo/*", "/**"]);
    assert_eq!(m, expected);
    assert_eq!(m.get_pattern_values(), vec!["/foo/bar", "/foo/*", "/**"]);
}

#[test]
fn path_patterns_request_condition_tests__match_pattern_contains_extension() {
    assert!(
        cond(&["/foo.jpg"])
            .get_matching_condition(&path("/foo.html"))
            .is_none()
    );
}

#[test]
fn path_patterns_request_condition_tests__match_with_empty_patterns() {
    let c = cond(&[]);
    assert!(c.get_matching_condition(&path("")).is_some());
    assert!(c.get_matching_condition(&path("/anything")).is_none());

    let c = c.combine(&cond(&[])).unwrap();
    assert!(c.get_matching_condition(&path("")).is_some());
    assert!(c.get_matching_condition(&path("/anything")).is_none());
}

#[test]
fn path_patterns_request_condition_tests__compare_equal_patterns() {
    let c1 = cond(&["/foo*"]);
    let c2 = cond(&["/foo*"]);
    assert_eq!(c1.compare_to(&c2), Equal);
}

#[test]
fn path_patterns_request_condition_tests__compare_pattern_specificity() {
    let c1 = cond(&["/fo*"]);
    let c2 = cond(&["/foo"]);
    assert_eq!(c1.compare_to(&c2), Greater);
}

#[test]
fn path_patterns_request_condition_tests__compare_number_of_matching_patterns() {
    let p = path("/foo");
    let m1 = cond(&["/foo", "/bar"]).get_matching_condition(&p).unwrap();
    let m2 = cond(&["/foo", "/f*"]).get_matching_condition(&p).unwrap();
    assert_eq!(m1.compare_to(&m2), Greater);
}

// ------------------------------------------------------------------------ RequestMappingInfoTests

#[test]
fn request_mapping_info_tests__match_patterns_condition() {
    let r = req("GET", "/foo", &[]);
    let p = path("/foo");

    let i = info(&["/foo*", "/bar"]);
    let expected = info(&["/foo*"]);
    assert_eq!(i.get_matching_condition(&r, &p), Some(expected));

    let i = info(&["/**", "/foo*", "/foo"]);
    let expected = info(&["/foo", "/foo*", "/**"]);
    assert_eq!(i.get_matching_condition(&r, &p), Some(expected));
}

#[test]
fn request_mapping_info_tests__match_params_condition() {
    let r = req("GET", "/foo?foo=bar", &[]);
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .params(&["foo=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .params(&["foo!=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_none());
}

#[test]
fn request_mapping_info_tests__match_headers_condition() {
    let r = req("GET", "/foo", &[("foo", "bar")]);
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .headers(&["foo=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .headers(&["foo!=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_none());
}

#[test]
fn request_mapping_info_tests__match_consumes_condition() {
    let r = req("GET", "/foo", &[("Content-Type", "text/plain")]);
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .consumes(&["text/plain"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .consumes(&["application/xml"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_none());
}

#[test]
fn request_mapping_info_tests__match_produces_condition() {
    let r = req("GET", "/foo", &[("Accept", "text/plain")]);
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .produces(&["text/plain"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .produces(&["application/xml"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_none());
}

#[test]
fn request_mapping_info_tests__match_custom_condition() {
    // Spring's test body only exercises the params condition (no custom condition is set).
    let r = req("GET", "/foo?foo=bar", &[]);
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .params(&["foo=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .params(&["foo!=bar", "foo!=bar"])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_none());
}

#[test]
fn request_mapping_info_tests__compare_to_with_implicit_vs_explicit_http_method_declaration() {
    let no_methods = RequestMappingInfo::paths(&[]).build().unwrap();
    let one_method = RequestMappingInfo::paths(&[])
        .methods(&[HttpMethod::GET])
        .build()
        .unwrap();
    let one_method_one_param = RequestMappingInfo::paths(&[])
        .methods(&[HttpMethod::GET])
        .params(&["foo"])
        .build()
        .unwrap();
    let r = req("GET", "/", &[]);
    // Every starting order sorts the same way (Spring shuffles once).
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let all = [&no_methods, &one_method, &one_method_one_param];
    for o in orders {
        let mut list: Vec<&RequestMappingInfo> = o.iter().map(|i| all[*i]).collect();
        list.sort_by(|a, b| a.compare_to(b, &r));
        assert_eq!(list, vec![&one_method_one_param, &one_method, &no_methods]);
    }
}

#[test]
fn request_mapping_info_tests__compare_to_with_http_head_mapping() {
    let r = req("HEAD", "/", &[("Accept", "application/json")]);
    let no_methods = RequestMappingInfo::paths(&[]).build().unwrap();
    let get_method = RequestMappingInfo::paths(&[])
        .methods(&[HttpMethod::GET])
        .produces(&["application/json"])
        .build()
        .unwrap();
    let head_method = RequestMappingInfo::paths(&[])
        .methods(&[HttpMethod::HEAD])
        .build()
        .unwrap();
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let all = [&no_methods, &get_method, &head_method];
    for o in orders {
        let mut list: Vec<&RequestMappingInfo> = o.iter().map(|i| all[*i]).collect();
        list.sort_by(|a, b| a.compare_to(b, &r));
        assert_eq!(list, vec![&head_method, &get_method, &no_methods]);
    }
    assert_eq!(head_method.compare_to(&get_method, &r), Less);
}

#[test]
fn request_mapping_info_tests__equals_method() {
    fn build(
        paths: &[&str],
        methods: &[HttpMethod],
        params: &[&str],
        headers: &[&str],
        consumes: &str,
        produces: &str,
    ) -> RequestMappingInfo {
        RequestMappingInfo::paths(paths)
            .methods(methods)
            .params(params)
            .headers(headers)
            .consumes(&[consumes])
            .produces(&[produces])
            .build()
            .unwrap()
    }
    let get = [HttpMethod::GET];
    let params = ["foo=bar", "customFoo=customBar"];
    let info1 = build(
        &["/foo"],
        &get,
        &params,
        &["foo=bar"],
        "text/plain",
        "text/plain",
    );
    let info2 = build(
        &["/foo"],
        &get,
        &params,
        &["foo=bar"],
        "text/plain",
        "text/plain",
    );
    assert_eq!(info2, info1);

    let variants = [
        build(
            &["/foo", "/NOOOOOO"],
            &get,
            &params,
            &["foo=bar"],
            "text/plain",
            "text/plain",
        ),
        build(
            &["/foo"],
            &[HttpMethod::GET, HttpMethod::POST],
            &params,
            &["foo=bar"],
            "text/plain",
            "text/plain",
        ),
        build(
            &["/foo"],
            &get,
            &["/NOOOOOO", "customFoo=customBar"],
            &["foo=bar"],
            "text/plain",
            "text/plain",
        ),
        build(
            &["/foo"],
            &get,
            &params,
            &["/NOOOOOO"],
            "text/plain",
            "text/plain",
        ),
        build(
            &["/foo"],
            &get,
            &params,
            &["foo=bar"],
            "text/NOOOOOO",
            "text/plain",
        ),
        build(
            &["/foo"],
            &get,
            &params,
            &["foo=bar"],
            "text/plain",
            "text/NOOOOOO",
        ),
        build(
            &["/foo"],
            &get,
            &["foo=bar", "customFoo=NOOOOOO"],
            &["foo=bar"],
            "text/plain",
            "text/plain",
        ),
    ];
    for v in &variants {
        assert_ne!(&info1, v);
    }
}

#[test]
fn request_mapping_info_tests__pre_flight_request() {
    let r = req(
        "OPTIONS",
        "/foo",
        &[
            ("Origin", "https://domain.com"),
            (HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "POST"),
        ],
    );
    let p = path("/foo");
    let i = RequestMappingInfo::paths(&["/foo"])
        .methods(&[HttpMethod::POST])
        .build()
        .unwrap();
    assert!(i.get_matching_condition(&r, &p).is_some());

    let i = RequestMappingInfo::paths(&["/foo"])
        .methods(&[HttpMethod::OPTIONS])
        .build()
        .unwrap();
    assert!(
        i.get_matching_condition(&r, &p).is_none(),
        "Pre-flight should match the ACCESS_CONTROL_REQUEST_METHOD"
    );
}
