//! Ports of Spring's handler-mapping tests through the in-process dispatcher:
//! `RequestMappingInfoHandlerMappingTests`, `HandlerMethodMappingTests` (`mvc.method`,
//! `handler`), `MappedInterceptorTests` and `InterceptorRegistryTests`.
//!
//! Spring's `getHandler(request)` is observed through `Dispatcher::dispatch`: the handler that
//! ran is the response body, and the exceptions `handleNoMatch` raises are the status, headers
//! and (through a test advice) the message of the error response.
#![allow(non_snake_case)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use ultrafast_web::{CorsConfiguration, HttpHeaders, HttpMethod, PathContainer, PathPatternParser};
use ultrafast_webmvc::handler::ExceptionHandlerMethod;
use ultrafast_webmvc::{
    Controller, Dispatcher, DispatcherBuilder, ExceptionHandlers, HandlerError, HandlerFuture,
    HandlerInterceptor, HandlerMethod, Invocation, MappedInterceptor, MvcError, Reply, Request,
    RequestMappingInfo, Response,
};

fn req(method: &str, uri: &str, headers: &[(&str, &str)]) -> Request {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    Request::new(HttpMethod::value_of(method), uri, h, Bytes::new())
}

fn dispatch(d: &Dispatcher, method: &str, uri: &str, headers: &[(&str, &str)]) -> Response {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(req(method, uri, headers)))
}

/// A handler whose response body is its name.
fn named(name: &str, info: RequestMappingInfo) -> HandlerMethod {
    let n = name.to_string();
    HandlerMethod {
        name: name.to_string(),
        mapping: info,
        response_status: None,
        invoke: Arc::new(move |_inv: Invocation| -> HandlerFuture {
            let n = n.clone();
            Box::pin(async move { Ok(Reply::value(n)) })
        }),
    }
}

/// A handler that echoes the URI template variables, sorted.
fn vars_handler(info: RequestMappingInfo) -> HandlerMethod {
    HandlerMethod {
        name: "vars".to_string(),
        mapping: info,
        response_status: None,
        invoke: Arc::new(move |inv: Invocation| -> HandlerFuture {
            Box::pin(async move {
                let mut v: Vec<String> = inv
                    .request
                    .path_variables()
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                v.sort();
                Ok(Reply::value(v.join("&")))
            })
        }),
    }
}

fn paths(p: &[&str]) -> ultrafast_webmvc::condition::RequestMappingInfoBuilder {
    RequestMappingInfo::paths(p)
}

/// Writes the `Display` of an `MvcError` as the body, keeping its status and headers.
struct EchoAdvice;

impl ExceptionHandlers for EchoAdvice {
    fn exception_handlers(self: Arc<Self>) -> Vec<ExceptionHandlerMethod> {
        vec![ExceptionHandlerMethod {
            name: "EchoAdvice::echo".to_string(),
            response_status: None,
            handle: Arc::new(|e: &HandlerError, _r: &Request| {
                e.downcast_ref::<MvcError>().map(|m| {
                    let mut reply = Reply::value(m.to_string()).with_status(m.status());
                    for (k, vs) in m.headers().iter() {
                        for v in vs {
                            reply = reply.with_header(k, v.clone());
                        }
                    }
                    Ok(reply)
                })
            }),
        }]
    }
}

/// Spring's `RequestMappingInfoHandlerMappingTests.TestController`.
fn test_controller() -> DispatcherBuilder {
    use HttpMethod::*;
    let b = |p: ultrafast_webmvc::condition::RequestMappingInfoBuilder| p.build().unwrap();
    let mut something = named("fooOptions", b(paths(&["/something"]).methods(&[OPTIONS])));
    something.invoke = Arc::new(|_inv: Invocation| -> HandlerFuture {
        Box::pin(async { Ok(Reply::empty().with_header("Allow", "PUT,POST")) })
    });
    Dispatcher::builder()
        .route(
            b(paths(&["/foo"]).methods(&[GET])),
            named("foo", b(paths(&["/foo"]).methods(&[GET]))),
        )
        .route(
            b(paths(&["/foo"]).methods(&[GET]).params(&["p"])),
            named("fooParam", b(paths(&["/foo"]))),
        )
        .route(
            b(paths(&["/ba*"]).methods(&[GET, HEAD])),
            named("bar", b(paths(&[]))),
        )
        .route(b(paths(&[""])), named("empty", b(paths(&[]))))
        .route(
            b(paths(&["/person/{id}"])
                .methods(&[PUT])
                .consumes(&["application/xml"])),
            named("consumes", b(paths(&[]))),
        )
        .route(
            b(paths(&["/persons"]).produces(&["application/xml"])),
            named("produces", b(paths(&[]))),
        )
        .route(
            b(paths(&["/params"]).params(&["foo=bar"])),
            named("param", b(paths(&[]))),
        )
        .route(
            b(paths(&["/params"]).params(&["bar=baz"])),
            named("param2", b(paths(&[]))),
        )
        .route(
            b(paths(&["/content"]).produces(&["application/xml"])),
            named("xmlContent", b(paths(&[]))),
        )
        .route(
            b(paths(&["/content"]).produces(&["!application/xml"])),
            named("nonXmlContent", b(paths(&[]))),
        )
        .route(b(paths(&["/something"]).methods(&[OPTIONS])), something)
        .route(
            b(paths(&["/qux"])
                .methods(&[GET])
                .produces(&["application/xml"])),
            named("getBaz", b(paths(&[]))),
        )
        .route(
            b(paths(&["/qux"]).methods(&[PATCH]).consumes(&["foo/bar"])),
            named("patchBaz", b(paths(&[]))),
        )
        .advice(Arc::new(EchoAdvice))
}

fn allow_set(res: &Response) -> BTreeSet<String> {
    res.headers()
        .get_first("Allow")
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ------------------------------------------------------- RequestMappingInfoHandlerMappingTests

#[test]
fn request_mapping_info_handler_mapping_tests__get_direct_paths() {
    let info = paths(&["/foo/*", "/foo", "/bar/*", "/bar"])
        .build()
        .unwrap();
    let mut actual = info.patterns.get_direct_paths();
    actual.sort();
    assert_eq!(actual, vec!["/bar", "/foo"]);
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_direct_match() {
    let d = test_controller().build();
    assert_eq!(dispatch(&d, "GET", "/foo", &[]).body_text(), "foo");
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_glob_match() {
    let d = test_controller().build();
    assert_eq!(dispatch(&d, "GET", "/bar", &[]).body_text(), "bar");
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_empty_path_match() {
    let d = test_controller().build();
    assert_eq!(dispatch(&d, "GET", "", &[]).body_text(), "empty");
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_best_match() {
    let d = test_controller().build();
    assert_eq!(
        dispatch(&d, "GET", "/foo?p=anything", &[]).body_text(),
        "fooParam"
    );
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_request_method_not_allowed() {
    let d = test_controller().build();
    let res = dispatch(&d, "POST", "/bar", &[]);
    assert_eq!(res.status().value(), 405);
    assert_eq!(res.body_text(), "Request method 'POST' is not supported");
    assert_eq!(res.headers().get_first("Allow"), Some("GET,HEAD"));
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_request_method_match_false_positive() {
    use HttpMethod::*;
    let d = test_controller()
        .route(
            paths(&["/users"])
                .methods(&[GET])
                .produces(&["application/json"])
                .build()
                .unwrap(),
            named("getUser", paths(&[]).build().unwrap()),
        )
        .route(
            paths(&["/users"]).methods(&[PUT]).build().unwrap(),
            named("saveUser", paths(&[]).build().unwrap()),
        )
        .build();
    let res = dispatch(&d, "GET", "/users", &[("Accept", "application/xml")]);
    assert_eq!(res.status().value(), 406);
    assert_eq!(res.body_text(), "No acceptable representation");
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_media_type_not_supported() {
    let d = test_controller().build();
    for url in ["/person/1", "/person/1.json"] {
        let res = dispatch(&d, "PUT", url, &[("Content-Type", "application/json")]);
        assert_eq!(res.status().value(), 415, "{url}");
        assert_eq!(res.headers().get_first("Accept"), Some("application/xml"));
    }
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_media_type_not_supported_with_parse_error()
 {
    let d = test_controller().build();
    let res = dispatch(&d, "PUT", "/person/1", &[("Content-Type", "This string")]);
    assert_eq!(res.status().value(), 415);
    assert_eq!(res.headers().get_first("Accept"), Some("application/xml"));
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_http_options() {
    let d = test_controller().build();
    let cases: [(&str, &[&str]); 4] = [
        ("/foo", &["GET", "HEAD", "OPTIONS"]),
        ("/person/1", &["PUT", "OPTIONS"]),
        (
            "/persons",
            &["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"],
        ),
        ("/something", &["PUT", "POST"]),
    ];
    for (uri, allow) in cases {
        let res = dispatch(&d, "OPTIONS", uri, &[]);
        assert_eq!(res.status().value(), 200, "{uri}");
        assert_eq!(allow_set(&res), set(allow), "{uri}");
    }
    let res = dispatch(&d, "OPTIONS", "/qux", &[]);
    assert_eq!(allow_set(&res), set(&["PATCH", "GET", "HEAD", "OPTIONS"]));
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_media_type_not_accepted() {
    let d = test_controller().build();
    let res = dispatch(&d, "GET", "/persons", &[("Accept", "application/json")]);
    assert_eq!(res.status().value(), 406);
    assert_eq!(res.headers().get_first("Accept"), Some("application/xml"));
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_unsatisfied_servlet_request_parameter_exception()
 {
    let d = test_controller().build();
    let res = dispatch(&d, "GET", "/params", &[]);
    assert_eq!(res.status().value(), 400);
    let msg = res.body_text();
    assert!(msg.starts_with("Parameter conditions "), "{msg}");
    assert!(msg.contains("\"foo=bar\""), "{msg}");
    assert!(msg.contains("\"bar=baz\""), "{msg}");
}

#[derive(Default)]
struct Recorder {
    name: &'static str,
    log: Arc<Mutex<Vec<String>>>,
}

impl HandlerInterceptor for Recorder {
    fn pre_handle(
        &self,
        _r: &Request,
        _s: &mut Response,
        h: &HandlerMethod,
    ) -> Result<bool, HandlerError> {
        self.log
            .lock()
            .unwrap()
            .push(format!("{} pre {}", self.name, h.name));
        Ok(true)
    }
    fn post_handle(
        &self,
        _r: &Request,
        _s: &mut Response,
        h: &HandlerMethod,
    ) -> Result<(), HandlerError> {
        self.log
            .lock()
            .unwrap()
            .push(format!("{} post {}", self.name, h.name));
        Ok(())
    }
    fn after_completion(
        &self,
        _r: &Request,
        _s: &Response,
        h: &HandlerMethod,
        _e: Option<&HandlerError>,
    ) {
        self.log
            .lock()
            .unwrap()
            .push(format!("{} after {}", self.name, h.name));
    }
}

fn recorder(name: &'static str, log: &Arc<Mutex<Vec<String>>>) -> Arc<Recorder> {
    Arc::new(Recorder {
        name,
        log: log.clone(),
    })
}

#[test]
fn request_mapping_info_handler_mapping_tests__get_handler_mapped_interceptors() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let d = test_controller()
        .interceptor(MappedInterceptor::new(recorder("i", &log)).add_path_patterns(&["/foo"]))
        .build();
    let res = dispatch(&d, "GET", "/foo", &[]);
    assert_eq!(res.body_text(), "foo");
    assert_eq!(
        log.lock().unwrap().first().map(String::as_str),
        Some("i pre foo")
    );

    log.lock().unwrap().clear();
    let res = dispatch(&d, "GET", "/invalid", &[]);
    assert_eq!(res.status().value(), 404);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn request_mapping_info_handler_mapping_tests__handle_match_uri_template_variables() {
    let d = Dispatcher::builder()
        .route(
            paths(&["/{path1}/{path2}"]).build().unwrap(),
            vars_handler(paths(&[]).build().unwrap()),
        )
        .build();
    assert_eq!(
        dispatch(&d, "GET", "/1/2", &[]).body_text(),
        "path1=1&path2=2"
    );
}

#[test]
fn request_mapping_info_handler_mapping_tests__handle_match_uri_template_variables_decode() {
    let d = Dispatcher::builder()
        .route(
            paths(&["/{group}/{identifier}"]).build().unwrap(),
            vars_handler(paths(&[]).build().unwrap()),
        )
        .build();
    assert_eq!(
        dispatch(&d, "GET", "/group/a%2Fb", &[]).body_text(),
        "group=group&identifier=a/b"
    );
}

#[test]
fn request_mapping_info_handler_mapping_tests__handle_no_match_without_partial_matches() {
    let d = test_controller().build();
    let res = dispatch(&d, "GET", "/non-existent", &[]);
    assert_eq!(res.status().value(), 404);
    assert!(res.body_text().starts_with("No static resource"));
}

// ------------------------------------------------------------------- HandlerMethodMappingTests

struct TwoMethods(&'static str, &'static str);

impl Controller for TwoMethods {
    fn handler_methods(self: Arc<Self>) -> Vec<HandlerMethod> {
        vec![
            named("handlerMethod1", paths(&[self.0]).build().unwrap()),
            named("handlerMethod2", paths(&[self.1]).build().unwrap()),
        ]
    }
}

fn two(p1: &'static str, p2: &'static str) -> Dispatcher {
    Dispatcher::builder()
        .controller(Arc::new(TwoMethods(p1, p2)), Vec::new())
        .expect("mappings register")
        .build()
}

#[test]
fn handler_method_mapping_tests__register_duplicates() {
    let Err(err) = Dispatcher::builder().controller(Arc::new(TwoMethods("foo", "foo")), Vec::new())
    else {
        panic!("duplicate mapping is rejected");
    };
    assert!(err.starts_with("Ambiguous mapping."), "{err}");
}

#[test]
fn handler_method_mapping_tests__direct_match() {
    let d = two("/foo", "/fo*");
    assert_eq!(
        dispatch(&d, "GET", "/foo", &[]).body_text(),
        "handlerMethod1"
    );
}

#[test]
fn handler_method_mapping_tests__pattern_match() {
    let d = two("/fo*", "/f*");
    assert_eq!(
        dispatch(&d, "GET", "/foo", &[]).body_text(),
        "handlerMethod1"
    );
}

#[test]
fn handler_method_mapping_tests__abort_interceptor_in_pre_flight_request_with_cors_config() {
    let mut cors = CorsConfiguration::new();
    cors.set_allowed_origins(Some(vec!["https://domain.com"]));
    let d = Dispatcher::builder()
        .route(
            paths(&["/foo"]).build().unwrap(),
            named("corsHandlerMethod1", paths(&[]).build().unwrap()),
        )
        .cors(PathPatternParser::new().parse("/foo").unwrap(), cors)
        .build();
    let res = dispatch(
        &d,
        "OPTIONS",
        "/foo?abort=true",
        &[
            ("Origin", "https://domain.com"),
            (HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "GET"),
        ],
    );
    assert_eq!(res.status().value(), 200);
    assert_eq!(
        res.headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some("https://domain.com")
    );
    assert_eq!(
        res.headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_METHODS),
        Some("GET,HEAD")
    );
    // The pre-flight is answered by the CORS processing, not by the handler.
    assert_eq!(res.body_text(), "");
}

// ----------------------------------------------------------------------- MappedInterceptorTests

fn noop() -> Arc<dyn HandlerInterceptor> {
    struct Noop;
    impl HandlerInterceptor for Noop {}
    Arc::new(Noop)
}

fn path(p: &str) -> PathContainer {
    PathContainer::parse_path(p)
}

#[test]
fn mapped_interceptor_tests__no_patterns() {
    let i = MappedInterceptor::new(noop());
    assert!(i.matches(&path("/foo")));
}

#[test]
fn mapped_interceptor_tests__include_pattern() {
    let i = MappedInterceptor::new(noop()).add_path_patterns(&["/foo/*"]);
    assert!(i.matches(&path("/foo/bar")));
    assert!(!i.matches(&path("/bar/foo")));
}

#[test]
fn mapped_interceptor_tests__include_pattern_with_matrix_variables() {
    let i = MappedInterceptor::new(noop()).add_path_patterns(&["/foo*/*"]);
    assert!(i.matches(&path("/foo;q=1/bar;s=2")));
}

#[test]
fn mapped_interceptor_tests__exclude_pattern() {
    let i = MappedInterceptor::new(noop()).exclude_path_patterns(&["/admin/**"]);
    assert!(i.matches(&path("/foo")));
    assert!(!i.matches(&path("/admin/foo")));
}

#[test]
fn mapped_interceptor_tests__include_and_exclude_patterns() {
    let i = MappedInterceptor::new(noop())
        .add_path_patterns(&["/**"])
        .exclude_path_patterns(&["/admin/**"]);
    assert!(i.matches(&path("/foo")));
    assert!(!i.matches(&path("/admin/foo")));
}

fn one_route() -> DispatcherBuilder {
    Dispatcher::builder().route(
        paths(&["/**"]).build().unwrap(),
        named("handler", paths(&[]).build().unwrap()),
    )
}

#[test]
fn mapped_interceptor_tests__pre_handle() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let d = one_route()
        .interceptor(MappedInterceptor::new(recorder("delegate", &log)))
        .build();
    dispatch(&d, "GET", "/x", &[]);
    assert!(
        log.lock()
            .unwrap()
            .contains(&"delegate pre handler".to_string())
    );
}

#[test]
fn mapped_interceptor_tests__post_handle() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let d = one_route()
        .interceptor(MappedInterceptor::new(recorder("delegate", &log)))
        .build();
    dispatch(&d, "GET", "/x", &[]);
    assert!(
        log.lock()
            .unwrap()
            .contains(&"delegate post handler".to_string())
    );
}

#[test]
fn mapped_interceptor_tests__after_completion() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let d = one_route()
        .interceptor(MappedInterceptor::new(recorder("delegate", &log)))
        .build();
    dispatch(&d, "GET", "/x", &[]);
    assert!(
        log.lock()
            .unwrap()
            .contains(&"delegate after handler".to_string())
    );
}

// --------------------------------------------------------------------- InterceptorRegistryTests

/// The names of the interceptors whose `preHandle` ran for `path`, in order.
fn interceptors_for_path(
    builder: DispatcherBuilder,
    log: &Arc<Mutex<Vec<String>>>,
    p: &str,
) -> Vec<String> {
    let d = builder.build();
    log.lock().unwrap().clear();
    dispatch(&d, "GET", p, &[]);
    log.lock()
        .unwrap()
        .iter()
        .filter(|e| e.contains(" pre "))
        .map(|e| e.split(' ').next().unwrap().to_string())
        .collect()
}

#[test]
fn interceptor_registry_tests__add_interceptor() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = one_route().interceptor(MappedInterceptor::new(recorder("i1", &log)));
    assert_eq!(interceptors_for_path(b, &log, "/x"), vec!["i1"]);
}

#[test]
fn interceptor_registry_tests__add_two_interceptors() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = one_route()
        .interceptor(MappedInterceptor::new(recorder("i1", &log)))
        .interceptor(MappedInterceptor::new(recorder("i2", &log)));
    assert_eq!(interceptors_for_path(b, &log, "/x"), vec!["i1", "i2"]);
}

#[test]
fn interceptor_registry_tests__add_interceptors_with_url_patterns() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = || {
        one_route()
            .interceptor(
                MappedInterceptor::new(recorder("i1", &log))
                    .add_path_patterns(&["/path1/**"])
                    .exclude_path_patterns(&["/path1/secret"]),
            )
            .interceptor(
                MappedInterceptor::new(recorder("i2", &log)).add_path_patterns(&["/path2"]),
            )
    };
    assert_eq!(interceptors_for_path(b(), &log, "/path1/test"), vec!["i1"]);
    assert_eq!(interceptors_for_path(b(), &log, "/path2"), vec!["i2"]);
    assert!(interceptors_for_path(b(), &log, "/path1/secret").is_empty());
}

#[test]
fn interceptor_registry_tests__add_interceptor_with_exclude_path_pattern_only() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = || {
        one_route()
            .interceptor(
                MappedInterceptor::new(recorder("i1", &log))
                    .exclude_path_patterns(&["/path1/secret"]),
            )
            .interceptor(
                MappedInterceptor::new(recorder("i2", &log)).add_path_patterns(&["/path2"]),
            )
    };
    assert_eq!(interceptors_for_path(b(), &log, "/path1"), vec!["i1"]);
    assert_eq!(interceptors_for_path(b(), &log, "/path2"), vec!["i1", "i2"]);
    assert!(interceptors_for_path(b(), &log, "/path1/secret").is_empty());
}

#[test]
fn interceptor_registry_tests__ordered_interceptors() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = one_route()
        .interceptor(MappedInterceptor::new(recorder("i1", &log)).order(i32::MAX))
        .interceptor(MappedInterceptor::new(recorder("i2", &log)).order(i32::MIN));
    assert_eq!(interceptors_for_path(b, &log, "/x"), vec!["i2", "i1"]);
}

#[test]
fn interceptor_registry_tests__non_ordered_interceptors() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let b = one_route()
        .interceptor(MappedInterceptor::new(recorder("i1", &log)).order(0))
        .interceptor(MappedInterceptor::new(recorder("i2", &log)).order(0));
    assert_eq!(interceptors_for_path(b, &log, "/x"), vec!["i1", "i2"]);
}
