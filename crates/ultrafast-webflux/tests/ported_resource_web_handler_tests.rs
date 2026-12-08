#![allow(non_snake_case)]
//! Ports of Spring's `ResourceWebHandlerTests` (spring-webflux,
//! `org.springframework.web.reactive.resource`) against `RouterFunctions::resources`, the
//! static-resource support here. Spring's two locations (`test/`, `testalternatepath/`) are two
//! resource routers tried in order. The fixture files (same names and contents as Spring's
//! test resources) are written to a temporary directory once per test binary.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ultrafast_webflux::web::{HttpMethod, HttpStatus, MediaType};
use ultrafast_webflux::{
    Context, RequestPredicates, RouterFunction, RouterFunctions, ServerHttpRequest,
    ServerHttpResponse, ServerRequest, ServerWebExchange,
};

const CSS: &str = "h1 { color:red; }";
const JS: &str = "function foo() { console.log(\"hello world\"); }";

/// The fixture root holding `test/`, `testalternatepath/` and `testsecret/`.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "ufb-resource-web-handler-tests-{}",
            std::process::id()
        ));
        let files: [(&str, &str); 7] = [
            ("test/foo.css", CSS),
            ("test/foo with spaces.css", CSS),
            ("test/foo.html", "<html><body><h1>foo</h1></body></html>"),
            ("test/js/foo.js", JS),
            ("testalternatepath/baz.css", CSS),
            ("testalternatepath/js/baz.js", JS),
            ("testsecret/secret.txt", "big secret"),
        ];
        for (name, content) in files {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
        }
        root
    })
}

/// Spring: `handler.setLocations(List.of(testResource, testAlternatePathResource, ..))`.
fn handler() -> RouterFunction {
    RouterFunctions::resources("/**", root().join("test")).and(RouterFunctions::resources(
        "/**",
        root().join("testalternatepath"),
    ))
}

/// Runs `path` through the router; `None` when no resource matched (Spring: a
/// `ResponseStatusException` with 404).
async fn handle(router: &RouterFunction, request: ServerHttpRequest) -> Option<ServerHttpResponse> {
    let exchange = ServerWebExchange::from(request);
    let req = ServerRequest::new(exchange.clone(), Default::default());
    let handler = router.route(&req)?;
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    Some(exchange.response().clone())
}

fn get(path: &str) -> ServerHttpRequest {
    ServerHttpRequest::get(&format!("http://localhost/{path}")).build()
}

fn css() -> MediaType {
    MediaType::parse_media_type("text/css").unwrap()
}

fn status(res: &ServerHttpResponse) -> u16 {
    res.status_code().map_or(200, |s| s.value())
}

// ------------------------------------------------------------- ResourceHandlingTests

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__serves_resource() {
    let res = handle(&handler(), get("foo.css")).await.expect("served");
    assert_eq!(res.headers().get_content_type(), Some(css()));
    assert_eq!(res.headers().get_content_length(), 17);
    assert_eq!(res.body_as_string().await.unwrap(), CSS);
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__supports_head_requests() {
    let req = ServerHttpRequest::head("http://localhost/foo.css").build();
    let res = handle(&handler(), req).await.expect("served");
    assert_eq!(res.headers().get_content_type(), Some(css()));
    assert_eq!(res.headers().get_content_length(), 17);
    assert_eq!(res.body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__supports_options_requests() {
    let req = ServerHttpRequest::options("http://localhost/foo.css").build();
    let res = handle(&handler(), req).await.expect("served");
    assert_eq!(status(&res), 200);
    assert_eq!(res.headers().get_first("Allow"), Some("GET,HEAD,OPTIONS"));
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__serves_html_resources() {
    let res = handle(&handler(), get("foo.html")).await.expect("served");
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::text_html())
    );
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__get_resource_with_full_path_as_pattern()
 {
    // Spring: best matching pattern `/foo.css`, empty path within the mapping.
    let router = RouterFunctions::builder()
        .resource(
            RequestPredicates::GET("/foo.css"),
            root().join("test/foo.css"),
        )
        .build();
    let res = handle(&router, get("foo.css")).await.expect("served");
    assert_eq!(res.headers().get_content_type(), Some(css()));
    assert_eq!(res.headers().get_content_length(), 17);
    assert_eq!(res.body_as_string().await.unwrap(), CSS);
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__get_media_type_with_favor_path_extension_off()
 {
    let req = ServerHttpRequest::get("http://localhost/foo.html")
        .header("Accept", "application/json,text/plain,*/*")
        .build();
    let res = handle(&handler(), req).await.expect("served");
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::text_html())
    );
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__unsupported_http_method() {
    let req = ServerHttpRequest::post("http://localhost/foo.css").build();
    let res = handle(&handler(), req).await.expect("handled");
    assert_eq!(status(&res), HttpStatus::METHOD_NOT_ALLOWED.value());
}

#[tokio::test]
async fn resource_web_handler_tests__resource_handling_tests__resource_not_found() {
    for method in HttpMethod::values() {
        let req =
            ServerHttpRequest::builder(method.clone(), "http://localhost/not-there.css").build();
        assert!(handle(&handler(), req).await.is_none(), "{method}");
    }
}

// ------------------------------------------------------------------ HttpCachingTests

fn last_modified_millis(name: &str) -> u64 {
    std::fs::metadata(root().join(name))
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[tokio::test]
async fn resource_web_handler_tests__http_caching_tests__should_respond_with_not_modified_when_modified_since()
 {
    let req = ServerHttpRequest::get("http://localhost/foo.css")
        .if_modified_since(last_modified_millis("test/foo.css"))
        .build();
    let res = handle(&handler(), req).await.expect("served");
    assert_eq!(status(&res), HttpStatus::NOT_MODIFIED.value());
}

#[tokio::test]
async fn resource_web_handler_tests__http_caching_tests__should_respond_with_modified_resource() {
    let timestamp = last_modified_millis("test/foo.css") / 1000 * 1000 - 1;
    let req = ServerHttpRequest::get("http://localhost/foo.css")
        .if_modified_since(timestamp)
        .build();
    let res = handle(&handler(), req).await.expect("served");
    assert_eq!(status(&res), 200);
    assert_eq!(res.body_as_string().await.unwrap(), CSS);
}

// --------------------------------------------------------------- ResourceLocationTests

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__get_resource_from_alternate_path() {
    let res = handle(&handler(), get("baz.css")).await.expect("served");
    assert_eq!(res.headers().get_content_type(), Some(css()));
    assert_eq!(res.headers().get_content_length(), 17);
    assert_eq!(res.body_as_string().await.unwrap(), CSS);
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__get_resource_from_sub_directory() {
    let res = handle(&handler(), get("js/foo.js")).await.expect("served");
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::parse_media_type("text/javascript").unwrap())
    );
    assert_eq!(res.body_as_string().await.unwrap(), JS);
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__get_resource_from_sub_directory_of_alternate_path()
 {
    let res = handle(&handler(), get("js/baz.js")).await.expect("served");
    assert_eq!(
        res.headers().get_content_type(),
        Some(MediaType::parse_media_type("text/javascript").unwrap())
    );
    assert_eq!(res.body_as_string().await.unwrap(), JS);
}

fn traversal_paths() -> Vec<String> {
    let secret = root().join("testsecret/secret.txt");
    let secret = secret.to_str().unwrap().trim_start_matches('/').to_string();
    vec![
        "../testsecret/secret.txt".to_string(),
        "test/../../testsecret/secret.txt".to_string(),
        ":/../../testsecret/secret.txt".to_string(),
        format!("file:/{secret}"),
        format!("url:/{secret}"),
        format!("../../{secret}"),
        "%2E%2E/testsecret/secret.txt".to_string(),
    ]
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__should_reject_invalid_path() {
    let router = RouterFunctions::resources("/**", root().join("test"));
    for path in traversal_paths() {
        assert!(handle(&router, get(&path)).await.is_none(), "{path}");
    }
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__resolve_path_with_traversal() {
    let router = RouterFunctions::resources("/**", root().join("test"));
    for method in HttpMethod::values() {
        for path in traversal_paths() {
            let req =
                ServerHttpRequest::builder(method.clone(), &format!("http://localhost/{path}"))
                    .build();
            assert!(handle(&router, req).await.is_none(), "{method} {path}");
        }
    }
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__should_not_serve_directory() {
    assert!(handle(&handler(), get("js/")).await.is_none());
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__serves_resources_from_file_system() {
    let res = handle(&handler(), get("foo%20with%20spaces.css"))
        .await
        .expect("served");
    assert_eq!(res.headers().get_content_type(), Some(css()));
    assert_eq!(res.headers().get_content_length(), 17);
    assert_eq!(res.body_as_string().await.unwrap(), CSS);
}

#[tokio::test]
async fn resource_web_handler_tests__resource_location_tests__should_not_serve_missing_resource_path()
 {
    assert!(handle(&handler(), get("")).await.is_none());
}
