#![allow(non_snake_case)]
//! R1 ports (spring-webflux): remaining methods of `PathResourceLookupFunctionTests`,
//! `RequestMappingInfoHandlerMappingTests` and `RequestBodyMethodArgumentResolverTests` where
//! ultrafast has the behaviour. Request-mapping lookup is a `#[rest_controller]` router,
//! `@RequestBody` resolution is `controller::request_body` (what `#[request_body]` expands to).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ultrafast_webflux::controller::{controller_router, request_body};
use ultrafast_webflux::{
    Context, HandlerError, ResponseStatusException, ResponseStatusKind, RouterFunctions,
    ServerHttpRequest, ServerRequest, ServerWebExchange, rest_controller,
};

fn status_kind(err: &HandlerError) -> Option<ResponseStatusKind> {
    err.downcast_ref::<ResponseStatusException>()
        .map(|e| e.kind())
}

// ------------------------------------------------------------ PathResourceLookupFunctionTests

#[tokio::test]
async fn path_resource_lookup_function_tests__sub_path() {
    // Spring's location is a classpath directory holding `child/response.txt`; here a fresh
    // directory with the same layout.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    let location =
        std::env::temp_dir().join(format!("uf_r1_sub_path_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(location.join("child")).unwrap();
    std::fs::write(location.join("child/response.txt"), "child response").unwrap();
    std::fs::write(location.join("response.txt"), "top response").unwrap();

    let router = RouterFunctions::resources("/resources/**", location.clone());
    let req = ServerRequest::from_mock(
        ServerHttpRequest::get("https://localhost/resources/child/response.txt").build(),
    );
    let exchange = req.exchange().clone();
    let handler = router
        .route(&req)
        .expect("resource under a sub path is found");
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    let body = exchange.response().body_as_string().await.unwrap();
    std::fs::remove_dir_all(&location).unwrap();
    assert_eq!(body, "child response");
}

// ------------------------------------------------------- RequestMappingInfoHandlerMappingTests

#[rest_controller]
pub struct R1Controller;

#[rest_controller]
impl R1Controller {
    #[get_mapping("/foo")]
    fn foo(&self) -> String {
        "foo".into()
    }

    #[request_mapping(path = "/ba*", method = ["GET", "HEAD"])]
    fn bar(&self) -> String {
        "bar".into()
    }

    #[request_mapping("")]
    fn empty(&self) -> String {
        "empty".into()
    }
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__handle_no_match_without_partial_matches() {
    // Spring: `handleNoMatch` with no partial matches returns null (no handler, no
    // 405/406/415 error); here the router has no route for the request.
    let router = controller_router(Arc::new(R1Controller));
    let exchange = ServerWebExchange::from(ServerHttpRequest::post("/non-existent").build());
    let req = ServerRequest::new(exchange, Default::default());
    assert!(router.route(&req).is_none());
}

// ---------------------------------------------------- PathVariableMethodArgumentResolverTests

#[rest_controller]
pub struct PathVarController;

#[rest_controller]
impl PathVarController {
    /// Spring: `@PathVariable(name = "name", required = false) String param3`.
    #[get_mapping("/{name}")]
    fn not_required(
        &self,
        #[path_variable(name = "name", required = false)] name: String,
    ) -> String {
        name
    }
}

#[tokio::test]
async fn path_variable_method_argument_resolver_tests__resolve_argument_not_required() {
    let router = controller_router(Arc::new(PathVarController));
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("/value").build());
    let req = ServerRequest::new(exchange.clone(), Default::default());
    let handler = router.route(&req).expect("matched");
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "value");
}

// ------------------------------------------------------- RequestBodyMethodArgumentResolverTests

#[tokio::test]
async fn request_body_method_argument_resolver_tests__empty_body_with_string_not_required() {
    // `@RequestBody(required = false) String` is `#[request_body] Option<String>`.
    let r = ServerRequest::from_mock(ServerHttpRequest::post("/path").build());
    let v: Option<String> = request_body(&r).await.unwrap();
    assert_eq!(v, None);
}

#[tokio::test]
async fn request_body_method_argument_resolver_tests__invalid_content_type() {
    let r = ServerRequest::from_mock(
        ServerHttpRequest::post("/path")
            .header("Content-Type", "invalid")
            .build(),
    );
    let err = request_body::<String>(&r).await.unwrap_err();
    assert_eq!(
        status_kind(&err),
        Some(ResponseStatusKind::UnsupportedMediaType),
        "{err}"
    );
}

// Matrix variables: Spring's `handleMatch` stores them per URI variable in
// `MATRIX_VARIABLES_ATTRIBUTE`; ultrafast extracts them into the `PathMatchInfo` of the request
// path (the same `PathPattern::match_and_extract` the router predicate runs).

fn match_info(uri: &str, pattern: &str) -> ultrafast_webflux::web::pattern::PathMatchInfo {
    let req = ServerRequest::from_mock(ServerHttpRequest::get(uri).build());
    ultrafast_webflux::web::pattern::PathPatternParser::new()
        .parse(pattern)
        .unwrap()
        .match_and_extract(&req.path_container())
        .expect("pattern matches")
}

#[test]
fn request_mapping_info_handler_mapping_tests__handle_match_matrix_variables() {
    let info = match_info("/cars;colors=red,blue,green;year=2012", "/{cars}");
    let matrix = info
        .get_matrix_variables()
        .get("cars")
        .expect("matrix vars");
    assert_eq!(
        matrix.get("colors").cloned(),
        Some(vec!["red".to_string(), "blue".into(), "green".into()])
    );
    assert_eq!(matrix.get_first("year"), Some("2012"));
    assert_eq!(
        info.get_uri_variables().get("cars").map(String::as_str),
        Some("cars")
    );

    // SPR-11897
    let info = match_info("/a=42;b=c", "/{foo}");
    let matrix = info.get_matrix_variables().get("foo").expect("matrix vars");
    assert_eq!(matrix.get_first("b"), Some("c"));
    assert_eq!(matrix.get("b").map(Vec::len), Some(1));
    assert_eq!(
        info.get_uri_variables().get("foo").map(String::as_str),
        Some("a=42")
    );
}

#[test]
fn request_mapping_info_handler_mapping_tests__handle_match_matrix_variables_decoding() {
    let info = match_info("/cars;mvar=a%2Fb", "/{cars}");
    let matrix = info
        .get_matrix_variables()
        .get("cars")
        .expect("matrix vars");
    assert_eq!(matrix.get("mvar").cloned(), Some(vec!["a/b".to_string()]));
    assert_eq!(
        info.get_uri_variables().get("cars").map(String::as_str),
        Some("cars")
    );
}
