#![allow(non_snake_case)]
//! Ports of Spring's map-style argument resolver tests (`PathVariableMapMethodArgumentResolverTests`,
//! `RequestParamMapMethodArgumentResolverTests`, `RequestHeaderMapMethodArgumentResolverTests`),
//! `ServerWebExchangeMethodArgumentResolverTests` (through `FromServerRequest` and the
//! `ServerRequest` accessors these map to), `SimpleUrlHandlerMappingTests` and
//! `MultipartRouterFunctionIntegrationTests` (spring-webflux).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpHeaders, HttpMethod, HttpStatus};
use ultrafast_webflux::{
    FromServerRequest, HandlerError, HandlerFunction, RouterFunctions, ServerHttpRequest,
    ServerRequest, ServerResponse, ServerWebExchange, URI_TEMPLATE_VARIABLES_ATTRIBUTE,
    to_http_handler,
};

fn get(uri: &str) -> ServerRequest {
    ServerRequest::from_mock(ServerHttpRequest::get(uri).build())
}

// -------------------------------------------------- PathVariableMapMethodArgumentResolverTests

#[test]
fn path_variable_map_method_argument_resolver_tests__resolve_argument() {
    let r = get("/");
    let vars: HashMap<String, String> = [("name1", "value1"), ("name2", "value2")]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    r.attributes()
        .put(URI_TEMPLATE_VARIABLES_ATTRIBUTE, vars.clone());
    assert_eq!(r.path_variables(), vars);
}

#[test]
fn path_variable_map_method_argument_resolver_tests__resolve_argument_no_uri_vars() {
    assert!(get("/").path_variables().is_empty());
}

// --------------------------------------------------- RequestParamMapMethodArgumentResolverTests

#[test]
fn request_param_map_method_argument_resolver_tests__resolve_map_argument_with_query_string() {
    let r = get("/path?foo=bar");
    let params = r.query_params();
    assert_eq!(params.len(), 1);
    assert_eq!(params.get_first("foo"), Some("bar"));
}

#[test]
fn request_param_map_method_argument_resolver_tests__resolve_multi_value_map_argument() {
    let r = get("/path?foo=bar&foo=baz");
    let params = r.query_params();
    assert_eq!(params.len(), 1);
    assert_eq!(
        params.get("foo"),
        Some(&vec!["bar".to_string(), "baz".to_string()])
    );
}

// -------------------------------------------------- RequestHeaderMapMethodArgumentResolverTests

#[test]
fn request_header_map_method_argument_resolver_tests__resolve_map_argument() {
    let r = ServerRequest::from_mock(ServerHttpRequest::get("/").header("foo", "bar").build());
    let headers = r.headers().as_http_headers().clone();
    let mut expected = HttpHeaders::new();
    expected.add("foo", "bar");
    assert_eq!(headers, expected);
}

#[test]
fn request_header_map_method_argument_resolver_tests__resolve_multi_value_map_argument() {
    let r = ServerRequest::from_mock(
        ServerHttpRequest::get("/")
            .header("foo", "bar")
            .header("foo", "baz")
            .build(),
    );
    assert_eq!(
        r.headers().header("foo"),
        vec!["bar".to_string(), "baz".to_string()]
    );
}

#[test]
fn request_header_map_method_argument_resolver_tests__resolve_http_headers_argument() {
    let r = ServerRequest::from_mock(
        ServerHttpRequest::get("/")
            .header("foo", "bar")
            .header("foo", "baz")
            .build(),
    );
    let mut expected = HttpHeaders::new();
    expected.add("foo", "bar");
    expected.add("foo", "baz");
    assert_eq!(r.headers().as_http_headers(), &expected);
}

// ---------------------------------------------- ServerWebExchangeMethodArgumentResolverTests

#[test]
fn server_web_exchange_method_argument_resolver_tests__resolve_argument() {
    let r = get("https://example.org:9999/path?q=foo");
    let exchange = ServerWebExchange::from_request(&r).unwrap();
    assert_eq!(exchange.request().uri(), r.exchange().request().uri());
    assert!(std::sync::Arc::ptr_eq(
        exchange.request(),
        r.exchange().request()
    ));
    let request = ServerRequest::from_request(&r).unwrap();
    assert_eq!(request.method(), &HttpMethod::GET);
}

#[test]
fn server_web_exchange_method_argument_resolver_tests__resolve_uri_components_builder() {
    let r = get("https://example.org:9999/path?q=foo");
    let uri = r
        .uri_builder()
        .replace_path(Some(""))
        .path("/next")
        .replace_query(None)
        .build()
        .to_uri_string();
    assert_eq!(uri, "https://example.org:9999/next");
}

#[test]
fn server_web_exchange_method_argument_resolver_tests__resolve_uri_components_builder_with_context_path()
 {
    let r = ServerRequest::from_mock(
        ServerHttpRequest::get("https://example.org:9999/app/path?q=foo")
            .context_path("/app")
            .build(),
    );
    assert_eq!(r.context_path(), "/app");
    let uri = r
        .uri_builder()
        .replace_path(Some(r.context_path()))
        .path("/next")
        .replace_query(None)
        .build()
        .to_uri_string();
    assert_eq!(uri, "https://example.org:9999/app/next");
}

// ------------------------------------------------------------------ SimpleUrlHandlerMappingTests

#[test]
fn simple_url_handler_mapping_tests__uri_template_variables() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().build()));
    let router = RouterFunctions::builder()
        .get("/foo/{bar}/baz", handler.clone())
        .build();
    let r = get("/foo/123/baz");
    assert_eq!(router.route(&r), Some(handler));
    let vars = r.path_variables();
    assert_eq!(vars.get("bar").map(String::as_str), Some("123"));
}

// ------------------------------------------------------- MultipartRouterFunctionIntegrationTests

const BOUNDARY: &str = "ufbBoundary1234";
const FOO_TXT: &str = "Lorem Ipsum.";

/// Spring's `generateBody()`: a `foo.txt` file part `fooPart` and a form field `barPart=bar`.
fn multipart_body() -> String {
    format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"fooPart\"; filename=\"foo.txt\"\r\nContent-Type: text/plain\r\n\r\n{FOO_TXT}\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"barPart\"\r\n\r\nbar\r\n--{b}--\r\n",
        b = BOUNDARY
    )
}

/// Spring's `MultipartHandler#multipartData` / `#parts`: the parts must be `fooPart`
/// (file `foo.txt`) and `barPart` (`bar`), else 500.
fn check_parts() -> HandlerFunction {
    HandlerFunction::new(|req: ServerRequest| async move {
        let parts = req.multipart_data().await?;
        let ok = parts.len() == 2
            && parts[0].name == "fooPart"
            && parts[0].filename.as_deref() == Some("foo.txt")
            && &parts[0].content[..] == FOO_TXT.as_bytes()
            && parts[1].name == "barPart"
            && parts[1].value().as_deref() == Some("bar");
        let status = if ok {
            HttpStatus::OK
        } else {
            HttpStatus::INTERNAL_SERVER_ERROR
        };
        Ok::<_, HandlerError>(ServerResponse::status(status).build())
    })
}

async fn post_multipart(path: &str) -> u16 {
    let router = RouterFunctions::builder()
        .post("/multipartData", check_parts())
        .post("/parts", check_parts())
        .build();
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    reqwest::Client::new()
        .post(format!("{base}{path}"))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(multipart_body())
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn multipart_router_function_integration_tests__multipart_data() {
    assert_eq!(post_multipart("/multipartData").await, 200);
}

#[tokio::test]
async fn multipart_router_function_integration_tests__parts() {
    assert_eq!(post_multipart("/parts").await, 200);
}
