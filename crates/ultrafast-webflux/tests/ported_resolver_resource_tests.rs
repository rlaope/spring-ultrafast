#![allow(non_snake_case)]
//! Ports of Spring's annotated-argument resolver tests (`RequestParamMethodArgumentResolverTests`,
//! `RequestHeaderMethodArgumentResolverTests`, `PathVariableMethodArgumentResolverTests`,
//! `RequestBodyMethodArgumentResolverTests`) against the resolver functions
//! `#[rest_controller]` expands to (`controller::request_param` & co.), plus
//! `DefaultEntityResponseBuilderTests`, `ResourceHandlerFunctionTests` and
//! `PathResourceLookupFunctionTests` (spring-webflux).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use ultrafast_webflux::controller::{
    path_variable, request_body, request_header, request_header_opt, request_param,
    request_param_opt,
};
use ultrafast_webflux::web::{CacheControl, HttpHeaders, HttpMethod, HttpStatus, MediaType};
use ultrafast_webflux::{
    Context, HandlerError, RequestPredicates, ResponseCookie, ResponseStatusException,
    ResponseStatusKind, RouterFunctions, ServerHttpRequest, ServerRequest, ServerResponse,
    ServerWebExchange, URI_TEMPLATE_VARIABLES_ATTRIBUTE,
};

fn get(uri: &str) -> ServerRequest {
    ServerRequest::from_mock(ServerHttpRequest::get(uri).build())
}

fn status_kind(err: &HandlerError) -> Option<ResponseStatusKind> {
    err.downcast_ref::<ResponseStatusException>()
        .map(|e| e.kind())
}

// ----------------------------------------------------- RequestParamMethodArgumentResolverTests
// Spring's `handle(@RequestParam(name = "name", defaultValue = "bar") String param1, ...)`.

#[test]
fn request_param_method_argument_resolver_tests__resolve_with_query_string() {
    let r = get("/path?name=foo");
    let v: String = request_param(&r, "name", Some("bar")).unwrap();
    assert_eq!(v, "foo");
}

#[test]
fn request_param_method_argument_resolver_tests__resolve_default_value() {
    let r = get("/");
    let v: String = request_param(&r, "name", Some("bar")).unwrap();
    assert_eq!(v, "bar");
}

#[test]
fn request_param_method_argument_resolver_tests__resolve_and_convert_null_value() {
    // `@RequestParam(required = false) Integer nullParam` with `?nullParam=`.
    let r = get("/?nullParam=");
    let v: Option<i32> = request_param_opt(&r, "nullParam", None).unwrap();
    assert_eq!(v, None);
}

#[test]
fn request_param_method_argument_resolver_tests__missing_request_param() {
    let r = get("/");
    let err = request_param::<String>(&r, "name", None).unwrap_err();
    assert_eq!(status_kind(&err), Some(ResponseStatusKind::ServerWebInput));
}

#[test]
fn request_param_method_argument_resolver_tests__resolve_empty_value_to_default() {
    let r = get("/path?name=");
    let v: String = request_param(&r, "name", Some("bar")).unwrap();
    assert_eq!(v, "bar");
}

#[test]
fn request_param_method_argument_resolver_tests__resolve_optional_param_value() {
    // `@RequestParam("name") Optional<Integer>`.
    let v: Option<i32> = request_param_opt(&get("/"), "name", None).unwrap();
    assert_eq!(v, None);
    let v: Option<i32> = request_param_opt(&get("/path?name=123"), "name", None).unwrap();
    assert_eq!(v, Some(123));
}

// --------------------------------------------------- RequestHeaderMethodArgumentResolverTests
// Spring's `params(@RequestHeader(name = "name", defaultValue = "bar") String param1, ...)`.

#[test]
fn request_header_method_argument_resolver_tests__resolve_string_argument() {
    let r = ServerRequest::from_mock(ServerHttpRequest::get("/").header("name", "foo").build());
    let v: String = request_header(&r, "name", Some("bar")).unwrap();
    assert_eq!(v, "foo");
}

#[test]
fn request_header_method_argument_resolver_tests__resolve_default_value() {
    let v: String = request_header(&get("/"), "name", Some("bar")).unwrap();
    assert_eq!(v, "bar");
}

#[test]
fn request_header_method_argument_resolver_tests__not_found() {
    let err = request_header::<String>(&get("/"), "name", None).unwrap_err();
    assert_eq!(status_kind(&err), Some(ResponseStatusKind::ServerWebInput));
    let v: Option<String> = request_header_opt(&get("/"), "name", None).unwrap();
    assert_eq!(v, None);
}

// ---------------------------------------------------- PathVariableMethodArgumentResolverTests

fn with_uri_vars(vars: &[(&str, &str)]) -> ServerRequest {
    let r = get("/");
    let map: HashMap<String, String> = vars
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    r.attributes().put(URI_TEMPLATE_VARIABLES_ATTRIBUTE, map);
    r
}

#[test]
fn path_variable_method_argument_resolver_tests__resolve_argument() {
    let r = with_uri_vars(&[("name", "value")]);
    let v: String = path_variable(&r, "name").unwrap();
    assert_eq!(v, "value");
}

// --------------------------------------------------- RequestBodyMethodArgumentResolverTests

#[derive(Debug, PartialEq, Deserialize)]
struct Body {
    name: String,
}

#[tokio::test]
async fn request_body_method_argument_resolver_tests__string_body() {
    let r = ServerRequest::from_mock(
        ServerHttpRequest::post("/path")
            .content_type(&MediaType::text_plain())
            .body("line1")
            .build(),
    );
    let v: String = request_body(&r).await.unwrap();
    assert_eq!(v, "line1");
}

#[tokio::test]
async fn request_body_method_argument_resolver_tests__empty_body_without_content_type() {
    // Spring: `@RequestBody(required = false) Map` with no body and no Content-Type is null;
    // `#[request_body] Option<T>` is the Rust form.
    let r = ServerRequest::from_mock(ServerHttpRequest::post("/path").build());
    let v: Option<Body> = request_body(&r).await.unwrap();
    assert_eq!(v, None);
}

// ------------------------------------------------------- DefaultEntityResponseBuilderTests

#[test]
fn default_entity_response_builder_tests__from_object() {
    let r = ServerResponse::ok().body_value("foo");
    assert_eq!(r.entity(), Some(&serde_json::json!("foo")));
}

#[test]
fn default_entity_response_builder_tests__etag() {
    let r = ServerResponse::ok().etag("foo").body_value("foo");
    assert_eq!(r.headers().get_etag(), Some("\"foo\""));
}

#[test]
fn default_entity_response_builder_tests__headers() {
    let headers = HttpHeaders::new();
    let r = ServerResponse::ok()
        .headers(|h| h.add_all(&headers))
        .body_value("foo");
    assert_eq!(r.headers(), &headers);
}

#[test]
fn default_entity_response_builder_tests__cookies() {
    let new_cookies = vec![ResponseCookie::from("name", "value").build()];
    let r = ServerResponse::ok()
        .cookies(|c| c.extend(new_cookies.clone()))
        .body_value("foo");
    assert_eq!(r.cookies(), new_cookies.as_slice());
}

#[test]
fn default_entity_response_builder_tests__cache_control_tag() {
    let r = ServerResponse::ok()
        .cache_control(CacheControl::no_cache())
        .body_value("foo");
    assert_eq!(r.headers().get_cache_control().as_deref(), Some("no-cache"));
}

#[tokio::test]
async fn default_entity_response_builder_tests__body_inserter() {
    let r = ServerResponse::ok().body_value("foo");
    assert_eq!(r.entity(), Some(&serde_json::json!("foo")));
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("http://localhost").build());
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "foo");
}

#[tokio::test]
async fn default_entity_response_builder_tests__not_modified_etag() {
    let etag = "\"foo\"";
    let r = ServerResponse::ok().etag(etag).body_value("bar");
    let exchange = ServerWebExchange::from(
        ServerHttpRequest::get("https://example.com")
            .if_none_match(etag)
            .build(),
    );
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(
        exchange.response().status_code(),
        Some(HttpStatus::NOT_MODIFIED.into())
    );
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn default_entity_response_builder_tests__not_modified_last_modified() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let r = ServerResponse::ok()
        .last_modified(now - 60_000)
        .body_value("bar");
    let exchange = ServerWebExchange::from(
        ServerHttpRequest::get("https://example.com")
            .if_modified_since(now)
            .build(),
    );
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(
        exchange.response().status_code(),
        Some(HttpStatus::NOT_MODIFIED.into())
    );
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "");
}

#[test]
fn default_entity_response_builder_tests__status() {
    let r = ServerResponse::status(HttpStatus::CREATED).body_value("foo");
    assert_eq!(r.status_code(), HttpStatus::CREATED);
}

#[test]
fn default_entity_response_builder_tests__allow() {
    let r = ServerResponse::ok()
        .allow(&[HttpMethod::GET])
        .body_value("foo");
    assert_eq!(r.headers().get_first("Allow"), Some("GET"));
}

#[test]
fn default_entity_response_builder_tests__content_length() {
    let r = ServerResponse::ok().content_length(42).body_value("foo");
    assert_eq!(r.headers().get_content_length(), 42);
}

#[test]
fn default_entity_response_builder_tests__content_type() {
    let r = ServerResponse::ok()
        .content_type(&MediaType::application_json())
        .body_value("foo");
    assert_eq!(
        r.headers().get_content_type(),
        Some(MediaType::application_json())
    );
}

#[test]
fn default_entity_response_builder_tests__last_modified() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let r = ServerResponse::ok().last_modified(now).body_value("foo");
    let header = r.headers().get_first("Last-Modified").unwrap();
    let parsed = httpdate::parse_http_date(header)
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(parsed, now / 1000);
}

#[test]
fn default_entity_response_builder_tests__vary_by() {
    let r = ServerResponse::ok().vary_by(&["foo"]).body_value("foo");
    assert_eq!(r.headers().get("Vary"), Some(&vec!["foo".to_string()]));
}

// ------------------------------------------------------------ ResourceHandlerFunctionTests

const RESOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/resources/response.txt");

async fn handle_resource(request: ServerHttpRequest) -> ServerWebExchange {
    let router = RouterFunctions::builder()
        .resource(RequestPredicates::all(), RESOURCE)
        .build();
    let exchange = ServerWebExchange::from(request);
    let req = ServerRequest::new(exchange.clone(), Default::default());
    let handler = router.route(&req).expect("routed");
    let res = handler.handle(req).await.unwrap();
    assert_eq!(res.status_code(), HttpStatus::OK);
    res.write_to(&exchange, &Context::default()).await.unwrap();
    exchange
}

#[tokio::test]
async fn resource_handler_function_tests__get() {
    let exchange = handle_resource(ServerHttpRequest::get("http://localhost").build()).await;
    let expected = std::fs::read(RESOURCE).unwrap();
    let res = exchange.response();
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(res.headers().get_content_length(), expected.len() as i64);
    let body = res.body_as_string().await.unwrap();
    assert_eq!(body.as_bytes(), expected.as_slice());
}

#[tokio::test]
async fn resource_handler_function_tests__head() {
    let exchange = handle_resource(ServerHttpRequest::head("http://localhost").build()).await;
    let expected = std::fs::read(RESOURCE).unwrap();
    let res = exchange.response();
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(res.headers().get_content_length(), expected.len() as i64);
    assert_eq!(res.body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn resource_handler_function_tests__options() {
    let exchange = handle_resource(ServerHttpRequest::options("http://localhost").build()).await;
    let res = exchange.response();
    assert_eq!(res.status_code(), Some(HttpStatus::OK.into()));
    let allow = res.headers().get_first("Allow").unwrap().to_string();
    let mut methods: Vec<&str> = allow.split(',').map(str::trim).collect();
    methods.sort_unstable();
    assert_eq!(methods, vec!["GET", "HEAD", "OPTIONS"]);
    assert_eq!(res.body_as_string().await.unwrap(), "");
}

// --------------------------------------------------------- PathResourceLookupFunctionTests

const LOCATION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/resources");

async fn lookup(uri: &str) -> Option<String> {
    let router = RouterFunctions::resources("/resources/**", LOCATION);
    let req = ServerRequest::from_mock(ServerHttpRequest::get(uri).build());
    let handler = router.route(&req)?;
    let exchange = req.exchange().clone();
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    Some(exchange.response().body_as_string().await.unwrap())
}

#[tokio::test]
async fn path_resource_lookup_function_tests__normal() {
    let body = lookup("https://localhost/resources/response.txt").await;
    assert_eq!(
        body.as_deref().map(str::as_bytes),
        Some(std::fs::read(RESOURCE).unwrap().as_slice())
    );
}

#[tokio::test]
async fn path_resource_lookup_function_tests__not_found() {
    assert_eq!(lookup("https://example.com").await, None);
    assert_eq!(
        lookup("https://localhost/resources/missing.txt").await,
        None
    );
}

#[tokio::test]
async fn path_resource_lookup_function_tests__compose_resource_lookup_function() {
    // Spring: `lookupFunction.andThen(mono -> mono.switchIfEmpty(Mono.just(defaultResource)))`:
    // here a fallback route after the resource router.
    let router = RouterFunctions::resources("/resources/**", LOCATION).and(
        RouterFunctions::builder()
            .resource(RequestPredicates::all(), RESOURCE)
            .build(),
    );
    let req =
        ServerRequest::from_mock(ServerHttpRequest::get("https://localhost/resources/foo").build());
    let exchange = req.exchange().clone();
    let handler = router.route(&req).expect("default resource");
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    let body = exchange.response().body_as_string().await.unwrap();
    assert_eq!(body.as_bytes(), std::fs::read(RESOURCE).unwrap().as_slice());
    assert!(matches!(exchange.request().method(), &HttpMethod::GET));
}
