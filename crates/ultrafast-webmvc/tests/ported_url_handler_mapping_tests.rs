//! Ports of Spring's URL handler mapping tests: `SimpleUrlHandlerMappingTests` and
//! `PathMatchingUrlHandlerMappingTests` (`servlet.handler`).
//!
//! Spring maps URL patterns to handler beans; ultrafast maps `PathPattern`s to handler methods.
//! Each Spring `urlMap` entry becomes a programmatic route whose handler answers with its bean
//! name and the path within the mapping (`PATH_WITHIN_HANDLER_MAPPING_ATTRIBUTE`).
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::{
    Dispatcher, HandlerFuture, HandlerMethod, Invocation, Reply, Request, RequestMappingInfo,
    Response,
};

/// A handler bean: answers `<name>|<path within mapping>|<uri variables>`.
fn bean(name: &str) -> HandlerMethod {
    let n = name.to_string();
    HandlerMethod {
        name: name.to_string(),
        mapping: RequestMappingInfo::paths(&[]).build().unwrap(),
        response_status: None,
        invoke: Arc::new(move |inv: Invocation| -> HandlerFuture {
            let n = n.clone();
            Box::pin(async move {
                let within = inv
                    .request
                    .path_within_handler_mapping()
                    .unwrap_or("")
                    .to_string();
                let mut vars: Vec<String> = inv
                    .request
                    .path_variables()
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                vars.sort();
                Ok(Reply::value(format!("{n}|{within}|{}", vars.join("&"))))
            })
        }),
    }
}

/// `SimpleUrlHandlerMapping#setUrlMap`: one route per (pattern, bean name).
fn url_map(entries: &[(&str, &str)]) -> Dispatcher {
    let mut b = Dispatcher::builder();
    for (pattern, name) in entries {
        b = b.route(
            RequestMappingInfo::paths(&[pattern]).build().unwrap(),
            bean(name),
        );
    }
    b.build()
}

fn get(d: &Dispatcher, uri: &str) -> Response {
    let r = Request::new(HttpMethod::GET, uri, HttpHeaders::new(), Bytes::new());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(r))
}

/// (handler bean name, path within mapping, uri variables).
fn handler(d: &Dispatcher, uri: &str) -> (String, String, String) {
    let res = get(d, uri);
    assert_eq!(
        res.status().value(),
        200,
        "No handler found for request: {uri}"
    );
    let body = res.body_text();
    let mut it = body.splitn(3, '|');
    (
        it.next().unwrap().to_string(),
        it.next().unwrap_or("").to_string(),
        it.next().unwrap_or("").to_string(),
    )
}

// --------------------------------------------------------------------- SimpleUrlHandlerMappingTests

#[test]
fn simple_url_handler_mapping_tests__newline_in_request_should_match() {
    let d = url_map(&[("/*/baz", "controller")]);
    assert_eq!(handler(&d, "/foo%0a%0dbar/baz").0, "controller");
}

#[test]
fn simple_url_handler_mapping_tests__resolve_pattern_from_map() {
    let d = url_map(&[("/welcome*", "mainController")]);
    let (h, within, _) = handler(&d, "/welcome.x");
    assert_eq!(h, "mainController");
    assert_eq!(within, "welcome.x");
}

#[test]
fn simple_url_handler_mapping_tests__resolve_path_with_param_from_map() {
    let d = url_map(&[("/welcome.x", "mainController")]);
    let (h, _, _) = handler(&d, "/welcome.x;jsessionid=123");
    assert_eq!(h, "mainController");
}

#[test]
fn simple_url_handler_mapping_tests__resolve_parameterized_controller_from_map() {
    let d = url_map(&[("/before/{variable}", "viewController")]);
    let (h, _, vars) = handler(&d, "/before/test");
    assert_eq!(h, "viewController");
    assert_eq!(vars, "variable=test");
}

// --------------------------------------------------------------- PathMatchingUrlHandlerMappingTests

/// Spring's `map3.properties` (`*` is the `starController` default handler).
fn map3() -> Dispatcher {
    const MAIN: &str = "mainController";
    url_map(&[
        ("welcome.html", MAIN),
        ("/path??matching.html", MAIN),
        ("/pathmatchingTest.html", MAIN),
        ("??path??matching.html", MAIN),
        ("/administrator/pathmatching.html", MAIN),
        ("/administrator/testlast*", MAIN),
        ("/administrator/testing/longer/{*foobar}", MAIN),
        ("/administrator/*/testlast*", MAIN),
        ("/administrator/*/pathmatching.html", MAIN),
        ("/pathmatching??.html", MAIN),
        ("/*.jsp", MAIN),
        ("/administrator/another/bla.xml", MAIN),
        ("/*test*.jpeg", MAIN),
        ("/*/test.jpeg", MAIN),
        ("/outofpattern*yeah", MAIN),
        ("/anotherTest*", MAIN),
        ("/stillAnotherTestYeah", MAIN),
        ("/shortpattern/testing", MAIN),
        ("/show123.html", MAIN),
        ("/sho*", MAIN),
        ("/bookseats.html", MAIN),
        ("/reservation.html", MAIN),
        ("/payment.html", MAIN),
        ("/confirmation.html", MAIN),
        ("/test%26t%20est/path%26m%20atching.html", MAIN),
        ("/**", "starController"),
    ])
}

#[test]
fn path_matching_url_handler_mapping_tests__requests_with_handlers() {
    let d = map3();
    for uri in ["/welcome.html", "/show.html", "/bookseats.html"] {
        assert_eq!(handler(&d, uri).0, "mainController", "{uri}");
    }
}

#[test]
fn path_matching_url_handler_mapping_tests__default_mapping() {
    let d = map3();
    assert_eq!(handler(&d, "/goggog.html").0, "starController");
}

#[test]
fn path_matching_url_handler_mapping_tests__mapping_exposed_in_request() {
    let d = map3();
    let (h, within, _) = handler(&d, "/show.html");
    assert_eq!(h, "mainController");
    assert_eq!(within, "show.html", "Mapping not exposed");
}
