//! Ports of Spring's argument-resolver / return-value tests through annotated controllers:
//! `RequestResponseBodyMethodProcessorMockTests`, `PathVariableMethodArgumentResolverTests`,
//! `ServletCookieValueMethodArgumentResolverTests` (`mvc.method.annotation`) and
//! `CorsRegistryTests` (`config.annotation`).
//!
//! Spring calls the resolver with a mocked `StringHttpMessageConverter`; ultrafast's string codec
//! (`text/plain`, `*/*`) plays that role, and the resolver output is the handler's echo.
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{CorsConfiguration, HttpHeaders, HttpMethod, PathPatternParser};
use ultrafast_webmvc::{
    Controller, Dispatcher, DispatcherBuilder, ExceptionHandlers, Request, Response,
    rest_controller,
};

fn builder<C: Controller + ExceptionHandlers + 'static>(c: C) -> DispatcherBuilder {
    let c = Arc::new(c);
    let local = c.clone().exception_handlers();
    Dispatcher::builder()
        .controller(c, local)
        .expect("controller registers")
}

fn call(d: &Dispatcher, method: &str, uri: &str, headers: &[(&str, &str)], body: &str) -> Response {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    let r = Request::new(
        HttpMethod::value_of(method),
        uri,
        h,
        Bytes::from(body.to_string()),
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(r))
}

// ------------------------------------------------------ RequestResponseBodyMethodProcessorMockTests

#[derive(Debug, serde::Deserialize, validator::Validate)]
pub struct SimpleBean {
    #[validate(length(min = 1))]
    name: String,
}

#[rest_controller]
pub struct BodyController;

#[rest_controller]
impl BodyController {
    /// `handle1(@RequestBody String, int)`.
    #[post_mapping("/handle1")]
    fn handle1(&self, #[request_body] body: String) -> String {
        format!("arg:{body}")
    }

    /// `handle2(@Valid @RequestBody SimpleBean)`.
    #[post_mapping("/handle2")]
    fn handle2(
        &self,
        #[valid]
        #[request_body]
        bean: SimpleBean,
    ) -> String {
        format!("bean:{}", bean.name)
    }

    /// `handle3(@RequestBody(required = false) String)`.
    #[request_mapping("/handle3")]
    fn handle3(&self, #[request_body(required = false)] body: Option<String>) -> String {
        format!("{body:?}")
    }

    /// `handle4(@RequestBody Optional<String>)`.
    #[post_mapping("/handle4")]
    fn handle4(&self, #[request_body] body: Option<String>) -> String {
        format!("{body:?}")
    }

    /// `@ResponseBody String handle6()` with `produces = "text/html"`.
    #[get_mapping(value = "/handle6", produces = "text/html")]
    fn handle6(&self) -> String {
        "Foo".to_string()
    }

    /// `@ResponseBody String handle1(..)` return value.
    #[get_mapping("/return")]
    fn ret(&self) -> String {
        "Foo".to_string()
    }
}

fn body_mvc() -> Dispatcher {
    builder(BodyController).build()
}

fn status(res: &Response) -> u16 {
    res.status().value()
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle1",
        &[("Content-Type", "text/plain")],
        "Foo",
    );
    assert_eq!(res.body_text(), "arg:Foo", "Invalid argument");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_not_valid() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle2",
        &[("Content-Type", "application/json")],
        r#"{"name":""}"#,
    );
    assert_eq!(status(&res), 400, "MethodArgumentNotValidException");
    assert!(res.body_text().contains("Invalid request content."));
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_valid() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle2",
        &[("Content-Type", "application/json")],
        r#"{"name":"name"}"#,
    );
    assert_eq!(res.body_text(), "bean:name");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_cannot_read() {
    // No codec reads `application/x-unknown` into a bean (Spring: canRead == false).
    let res = call(
        &body_mvc(),
        "POST",
        "/handle2",
        &[("Content-Type", "application/x-unknown")],
        "payload",
    );
    assert_eq!(status(&res), 415, "HttpMediaTypeNotSupportedException");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_no_content_type() {
    // Without a Content-Type the body is application/octet-stream, which no codec reads
    // into a bean.
    let res = call(&body_mvc(), "POST", "/handle2", &[], "payload");
    assert_eq!(status(&res), 415, "HttpMediaTypeNotSupportedException");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_invalid_content_type() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle1",
        &[("Content-Type", "bad")],
        "payload",
    );
    assert_eq!(status(&res), 415, "HttpMediaTypeNotSupportedException");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_required_no_content() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle1",
        &[("Content-Type", "text/plain")],
        "",
    );
    assert_eq!(status(&res), 400, "HttpMessageNotReadableException");
    assert!(res.body_text().contains("Failed to read request"));
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_not_get_requests() {
    let res = call(&body_mvc(), "GET", "/handle3", &[], "");
    assert_eq!(res.body_text(), "None");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_not_required_with_content() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle3",
        &[("Content-Type", "text/plain")],
        "body",
    );
    assert_eq!(res.body_text(), "Some(\"body\")");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_not_required_no_content() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle3",
        &[("Content-Type", "text/plain")],
        "",
    );
    assert_eq!(res.body_text(), "None");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_not_required_no_content_no_content_type()
 {
    let res = call(&body_mvc(), "POST", "/handle3", &[], "");
    assert_eq!(res.body_text(), "None");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_optional_with_content() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle4",
        &[("Content-Type", "text/plain")],
        "body",
    );
    assert_eq!(res.body_text(), "Some(\"body\")");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_optional_no_content() {
    let res = call(
        &body_mvc(),
        "POST",
        "/handle4",
        &[("Content-Type", "text/plain")],
        "",
    );
    assert_eq!(res.body_text(), "None");
}

#[test]
fn request_response_body_method_processor_mock_tests__resolve_argument_optional_no_content_no_content_type()
 {
    let res = call(&body_mvc(), "POST", "/handle4", &[], "");
    assert_eq!(res.body_text(), "None");
}

#[test]
fn request_response_body_method_processor_mock_tests__handle_return_value() {
    let res = call(
        &body_mvc(),
        "GET",
        "/return",
        &[("Accept", "text/plain")],
        "",
    );
    assert_eq!(status(&res), 200);
    assert!(
        res.headers()
            .get_first("Content-Type")
            .unwrap()
            .starts_with("text/plain")
    );
    assert_eq!(res.body_text(), "Foo");
}

#[test]
fn request_response_body_method_processor_mock_tests__handle_return_value_not_acceptable_produces()
{
    let res = call(
        &body_mvc(),
        "GET",
        "/handle6",
        &[("Accept", "text/plain")],
        "",
    );
    assert_eq!(status(&res), 406, "HttpMediaTypeNotAcceptableException");
}

// ----------------------------------------------------------- PathVariableMethodArgumentResolverTests

#[rest_controller]
pub struct PathVarController;

#[rest_controller]
impl PathVarController {
    /// `@PathVariable("name") String param1`.
    #[get_mapping("/named/{name}")]
    fn named(&self, #[path_variable("name")] param1: String) -> String {
        param1
    }

    /// `@PathVariable(name = "name", required = false) String param3` on a mapping without the
    /// variable.
    #[get_mapping("/not-required")]
    fn not_required(
        &self,
        #[path_variable(name = "name", required = false)] param3: Option<String>,
    ) -> String {
        format!("{param3:?}")
    }

    /// `@PathVariable(name = "name", required = false)` with the variable present.
    #[get_mapping("/not-required/{name}")]
    fn not_required_present(
        &self,
        #[path_variable(name = "name", required = false)] param3: Option<String>,
    ) -> String {
        format!("{param3:?}")
    }

    /// `@PathVariable("name") String` on a mapping without the variable (Spring: missing value).
    #[get_mapping("/missing")]
    fn missing(&self, #[path_variable("name")] param1: String) -> String {
        param1
    }
}

fn path_mvc() -> Dispatcher {
    builder(PathVarController).build()
}

#[test]
fn path_variable_method_argument_resolver_tests__resolve_argument() {
    let res = call(&path_mvc(), "GET", "/named/value", &[], "");
    assert_eq!(
        res.body_text(),
        "value",
        "PathVariable not resolved correctly"
    );
}

#[test]
fn path_variable_method_argument_resolver_tests__resolve_argument_not_required() {
    let res = call(&path_mvc(), "GET", "/not-required/value", &[], "");
    assert_eq!(
        res.body_text(),
        "Some(\"value\")",
        "PathVariable not resolved correctly"
    );
}

#[test]
fn path_variable_method_argument_resolver_tests__resolve_argument_wrapped_as_optional() {
    let res = call(&path_mvc(), "GET", "/not-required/value", &[], "");
    assert_eq!(res.body_text(), "Some(\"value\")");
}

#[test]
fn path_variable_method_argument_resolver_tests__handle_missing_value() {
    let res = call(&path_mvc(), "GET", "/missing", &[], "");
    assert_eq!(status(&res), 500, "MissingPathVariableException");
    assert!(
        res.body_text()
            .contains("Required path variable 'name' is not present.")
    );
}

#[test]
fn path_variable_method_argument_resolver_tests__null_if_not_required() {
    let res = call(&path_mvc(), "GET", "/not-required", &[], "");
    assert_eq!(res.body_text(), "None");
}

#[test]
fn path_variable_method_argument_resolver_tests__wrap_empty_with_optional() {
    let res = call(&path_mvc(), "GET", "/not-required", &[], "");
    assert_eq!(status(&res), 200);
    assert_eq!(res.body_text(), "None");
}

// ---------------------------------------------------- ServletCookieValueMethodArgumentResolverTests

#[rest_controller]
pub struct CookieController;

#[rest_controller]
impl CookieController {
    #[get_mapping("/cookie")]
    fn cookie(
        &self,
        #[cookie_value(name = "name", default_value = "bar")] cookie_string: String,
    ) -> String {
        cookie_string
    }
}

#[test]
fn servlet_cookie_value_method_argument_resolver_tests__resolve_cookie_string_argument() {
    let d = builder(CookieController).build();
    let res = call(&d, "GET", "/cookie", &[("Cookie", "name=foo")], "");
    assert_eq!(res.body_text(), "foo", "Invalid result");
    let res = call(&d, "GET", "/cookie", &[], "");
    assert_eq!(res.body_text(), "bar");
}

#[test]
fn servlet_cookie_value_method_argument_resolver_tests__resolve_cookie_with_encoding_turned_off() {
    let d = builder(CookieController).build();
    let value = "Tl=Q/0AUSOx[n)2z4(t]20FZv#?[Ge%H";
    let res = call(
        &d,
        "GET",
        "/cookie",
        &[("Cookie", &format!("name={value}"))],
        "",
    );
    assert_eq!(res.body_text(), value, "Invalid result");
}

// ------------------------------------------------------------------------------ CorsRegistryTests

#[rest_controller]
pub struct AnyController;

#[rest_controller]
impl AnyController {
    #[request_mapping("/**")]
    fn any(&self) -> &'static str {
        "ok"
    }
}

/// `CorsRegistry#addMapping(pattern)` + `getCorsConfigurations()` as the handler mapping uses
/// them: each (pattern, configuration) pair becomes a `DispatcherBuilder::cors` mapping, which
/// is what `build_dispatcher` does with a `WebMvcConfigurer`'s `CorsRegistry`.
fn cors_mvc(mappings: Vec<(&str, CorsConfiguration)>) -> Dispatcher {
    let mut b = builder(AnyController);
    for (p, c) in mappings {
        b = b.cors(PathPatternParser::new().parse(p).unwrap(), c);
    }
    b.build()
}

fn origin_get(d: &Dispatcher, path: &str, origin: &str) -> Response {
    call(d, "GET", path, &[("Origin", origin)], "")
}

fn preflight(d: &Dispatcher, path: &str, origin: &str, method: &str) -> Response {
    call(
        d,
        "OPTIONS",
        path,
        &[
            ("Origin", origin),
            (HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, method),
        ],
        "",
    )
}

#[test]
fn cors_registry_tests__no_mapping() {
    let d = cors_mvc(vec![]);
    let res = origin_get(&d, "/foo", "https://domain2.com");
    assert_eq!(res.status().value(), 200);
    assert!(
        res.headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}

#[test]
fn cors_registry_tests__multiple_mappings() {
    let d = cors_mvc(vec![
        (
            "/foo",
            CorsConfiguration::new().apply_permit_default_values(),
        ),
        (
            "/bar",
            CorsConfiguration::new().apply_permit_default_values(),
        ),
    ]);
    for p in ["/foo", "/bar"] {
        let res = origin_get(&d, p, "https://domain2.com");
        assert_eq!(
            res.headers()
                .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN),
            Some("*"),
            "{p}"
        );
    }
    let res = origin_get(&d, "/baz", "https://domain2.com");
    assert!(
        res.headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}

#[test]
fn cors_registry_tests__customized_mapping() {
    let d = cors_mvc(vec![("/foo", {
        let mut c = CorsConfiguration::new();
        c.set_allowed_origins(Some(vec!["https://domain2.com", "https://domain2.com"]));
        c.set_allowed_methods(Some(vec!["DELETE"]));
        c.set_allow_credentials(Some(true));
        c.set_allow_private_network(Some(true));
        c.set_allowed_headers(Some(vec!["header1", "header2"]));
        c.set_exposed_headers(Some(vec!["header3", "header4"]));
        c.set_max_age(Some(3600));
        c
    })]);
    let res = preflight(&d, "/foo", "https://domain2.com", "DELETE");
    let h = res.headers();
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some("https://domain2.com")
    );
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_METHODS),
        Some("DELETE")
    );
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_CREDENTIALS),
        Some("true")
    );
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_MAX_AGE),
        Some("3600")
    );
    let res = origin_get(&d, "/foo", "https://domain2.com");
    assert_eq!(
        res.headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_EXPOSE_HEADERS),
        Some("header3, header4")
    );
    let res = preflight(&d, "/foo", "https://domain2.com", "GET");
    assert_eq!(res.status().value(), 403);
}

#[test]
fn cors_registry_tests__allow_credentials() {
    let mut c = CorsConfiguration::new().apply_permit_default_values();
    c.set_allow_credentials(Some(true));
    assert_eq!(
        c.get_allowed_origins(),
        Some(&["*".to_string()][..]),
        "Globally origins=\"*\" and allowCredentials=true should be possible"
    );
}

#[test]
fn cors_registry_tests__combine() {
    let mut other = CorsConfiguration::new();
    other.add_allowed_origin("http://localhost:3000");
    other.add_allowed_method("*");
    let other = other.apply_permit_default_values();
    let d = cors_mvc(vec![(
        "/api/**",
        CorsConfiguration::new()
            .apply_permit_default_values()
            .combine(Some(&other)),
    )]);
    let res = preflight(&d, "/api/x", "http://localhost:3000", "PATCH");
    let h = res.headers();
    assert_eq!(res.status().value(), 200);
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some("http://localhost:3000")
    );
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_METHODS),
        Some("PATCH")
    );
    assert_eq!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_MAX_AGE),
        Some("1800")
    );
    assert!(
        h.get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .is_none()
    );
}
