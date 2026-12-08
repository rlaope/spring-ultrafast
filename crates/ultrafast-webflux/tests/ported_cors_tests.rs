#![allow(non_snake_case)]
//! Ports of Spring's `GlobalCorsConfigIntegrationTests` and `CorsUrlHandlerMappingTests`
//! (spring-webflux). Spring configures CORS per URL (`CorsRegistry#addMapping`,
//! `AbstractHandlerMapping#setCorsConfigurations`, a `CorsConfigurationSource` handler); here a
//! `CorsWebFilter` with a path-based configuration source does the same, and the exchange runs
//! through the `HttpHandler` in process.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_webflux::web::{CorsConfiguration, HttpHeaders, HttpMethod, HttpStatus, MediaType};
use ultrafast_webflux::{
    CorsWebFilter, HandlerFunction, HandlerStrategies, HttpHandler, RequestPredicates,
    RouterFunction, RouterFunctions, ServerHttpRequest, ServerHttpResponse, ServerResponse,
    ServerWebExchange, to_http_handler_with,
};

async fn run(handler: &HttpHandler, request: ServerHttpRequest) -> ServerHttpResponse {
    let response = ServerHttpResponse::new();
    handler.handle(request, response.clone()).await;
    response
}

fn with_cors(
    router: RouterFunction,
    source: impl Fn(&ServerWebExchange) -> Option<CorsConfiguration> + Send + Sync + 'static,
) -> HttpHandler {
    let strategies = HandlerStrategies::builder()
        .web_filter(Arc::new(CorsWebFilter::new(source)))
        .build();
    to_http_handler_with(router, strategies)
}

fn header(res: &ServerHttpResponse, name: &str) -> Option<String> {
    res.headers().get_first(name).map(str::to_string)
}

fn status(res: &ServerHttpResponse) -> u16 {
    res.status_code().map_or(200, |s| s.value())
}

fn text(body: &'static str) -> HandlerFunction {
    HandlerFunction::sync(move |_| Ok(ServerResponse::ok().body_value(body)))
}

// -------------------------------------------------------- GlobalCorsConfigIntegrationTests

/// Spring's `WebConfig#addCorsMappings` + `TestController`.
fn global_cors() -> HttpHandler {
    let router = RouterFunctions::builder()
        .get("/welcome", text("welcome"))
        .get("/cors", text("cors"))
        .get("/cors-restricted", text("corsRestricted"))
        .get_with(
            "/ambiguous",
            RequestPredicates::accept(&[MediaType::text_plain()]),
            text("ambiguous"),
        )
        .get_with(
            "/ambiguous",
            RequestPredicates::accept(&[MediaType::text_html()]),
            text("<p>ambiguous</p>"),
        )
        .build();
    with_cors(router, |ex: &ServerWebExchange| match ex.request().path() {
        "/cors-restricted" => {
            let mut c = CorsConfiguration::new();
            c.add_allowed_origin("https://foo");
            c.set_allowed_methods(Some(vec!["GET", "POST"]));
            Some(c.apply_permit_default_values())
        }
        "/cors" => Some(CorsConfiguration::new().apply_permit_default_values()),
        "/ambiguous" => {
            let mut c = CorsConfiguration::new();
            c.set_allowed_methods(Some(vec!["GET", "POST"]));
            Some(c.apply_permit_default_values())
        }
        _ => None,
    })
}

fn get(path: &str) -> ultrafast_webflux::MockServerHttpRequest {
    ServerHttpRequest::get(&format!("http://localhost{path}"))
        .header("Origin", "http://localhost:9000")
}

fn pre_flight(path: &str) -> ultrafast_webflux::MockServerHttpRequest {
    ServerHttpRequest::options(&format!("http://localhost{path}"))
        .header("Origin", "http://localhost:9000")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "GET")
}

#[tokio::test]
async fn global_cors_config_integration_tests__actual_request_with_cors_enabled() {
    let res = run(&global_cors(), get("/cors").build()).await;
    assert_eq!(status(&res), 200);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
    assert_eq!(res.body_as_string().await.unwrap(), "cors");
}

#[tokio::test]
async fn global_cors_config_integration_tests__actual_request_with_cors_rejected() {
    let res = run(&global_cors(), get("/cors-restricted").build()).await;
    assert_eq!(status(&res), HttpStatus::FORBIDDEN.value());
}

#[tokio::test]
async fn global_cors_config_integration_tests__actual_request_without_cors_enabled() {
    let res = run(&global_cors(), get("/welcome").build()).await;
    assert_eq!(status(&res), 200);
    assert_eq!(header(&res, "Access-Control-Allow-Origin"), None);
    assert_eq!(res.body_as_string().await.unwrap(), "welcome");
}

#[tokio::test]
async fn global_cors_config_integration_tests__actual_request_with_ambiguous_mapping() {
    let res = run(
        &global_cors(),
        get("/ambiguous").header("Accept", "text/html").build(),
    )
    .await;
    assert_eq!(status(&res), 200);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
}

#[tokio::test]
async fn global_cors_config_integration_tests__pre_flight_request_with_cors_enabled() {
    let res = run(&global_cors(), pre_flight("/cors").build()).await;
    assert_eq!(status(&res), 200);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
    assert_eq!(
        header(&res, "Access-Control-Allow-Methods").as_deref(),
        Some("GET,HEAD,POST")
    );
}

#[tokio::test]
async fn global_cors_config_integration_tests__pre_flight_request_with_cors_rejected() {
    let res = run(&global_cors(), pre_flight("/cors-restricted").build()).await;
    assert_eq!(status(&res), HttpStatus::FORBIDDEN.value());
}

#[tokio::test]
async fn global_cors_config_integration_tests__pre_flight_request_without_cors_enabled() {
    let res = run(&global_cors(), pre_flight("/welcome").build()).await;
    assert_eq!(status(&res), 200);
    assert_eq!(header(&res, "Access-Control-Allow-Origin"), None);
    assert_eq!(header(&res, "Access-Control-Allow-Methods"), None);
}

#[tokio::test]
async fn global_cors_config_integration_tests__pre_flight_request_with_cors_restricted() {
    let req = ServerHttpRequest::options("http://localhost/cors-restricted")
        .header("Origin", "https://foo")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .build();
    let res = run(&global_cors(), req).await;
    assert_eq!(status(&res), 200);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("https://foo")
    );
    assert_eq!(
        header(&res, "Access-Control-Allow-Methods").as_deref(),
        Some("GET,POST")
    );
}

#[tokio::test]
async fn global_cors_config_integration_tests__pre_flight_request_with_ambiguous_mapping() {
    let res = run(&global_cors(), pre_flight("/ambiguous").build()).await;
    assert_eq!(status(&res), 200);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
    assert_eq!(
        header(&res, "Access-Control-Allow-Methods").as_deref(),
        Some("GET,POST")
    );
    assert_eq!(header(&res, "Access-Control-Allow-Credentials"), None);
    assert_eq!(
        res.headers().get("Vary").cloned().unwrap_or_default(),
        vec![
            "Origin".to_string(),
            "Access-Control-Request-Method".to_string(),
            "Access-Control-Request-Headers".to_string()
        ]
    );
}

// ------------------------------------------------------------- CorsUrlHandlerMappingTests

/// Spring's `setup()`: `/welcome.html` -> `welcomeController`, `/cors.html` -> a
/// `CorsConfigurationSource` handler (`allowedOrigin("*")`). `invoked` counts handler calls
/// (Spring: whether `getHandler` returned the registered handler or the pre-flight handler).
fn url_mapping(
    global: Option<CorsConfiguration>,
    source: Option<CorsConfiguration>,
    invoked: Arc<AtomicUsize>,
) -> HttpHandler {
    let counted = move |body: &'static str| {
        let invoked = invoked.clone();
        HandlerFunction::sync(move |_| {
            invoked.fetch_add(1, Ordering::SeqCst);
            Ok(ServerResponse::ok().body_value(body))
        })
    };
    let router = RouterFunctions::builder()
        .route(RequestPredicates::path("/welcome.html"), counted("welcome"))
        .route(RequestPredicates::path("/cors.html"), counted("cors"))
        .build();
    with_cors(router, move |ex: &ServerWebExchange| {
        if let Some(s) = &source {
            return Some(s.clone());
        }
        match ex.request().path() {
            "/cors.html" => {
                let mut c = CorsConfiguration::new();
                c.add_allowed_origin("*");
                Some(c)
            }
            "/welcome.html" => global.clone(),
            _ => None,
        }
    })
}

/// Spring: `createExchange(method, path, origin)`.
fn exchange(method: HttpMethod, path: &str, origin: &str) -> ServerHttpRequest {
    ServerHttpRequest::builder(method, &format!("http://localhost{path}"))
        .header("Origin", origin)
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .build()
}

fn star() -> CorsConfiguration {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin("*");
    c
}

/// Spring: `CustomCorsConfigurationSource`.
fn custom_source() -> CorsConfiguration {
    let mut c = CorsConfiguration::new();
    c.add_allowed_origin_pattern("*");
    c.set_allow_credentials(Some(true));
    c
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__actual_request_without_cors_configuration_provider() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::GET, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(res.body_as_string().await.unwrap(), "welcome");
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__preflight_request_without_cors_configuration_provider() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::OPTIONS, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    assert_eq!(status(&res), 200);
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__actual_request_with_cors_aware_handler() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::GET, "/cors.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__pre_flight_with_cors_aware_handler() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::OPTIONS, "/cors.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__actual_request_with_global_cors_config() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(Some(star()), None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::GET, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__actual_request_with_global_pattern_cors_config() {
    let mut pattern = CorsConfiguration::new();
    pattern.add_allowed_origin_pattern("https://*.domain2.com");
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(Some(pattern), None, invoked.clone());
    let res = run(
        &h,
        exchange(
            HttpMethod::GET,
            "/welcome.html",
            "https://example.domain2.com",
        ),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("https://example.domain2.com")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__pre_flight_request_with_global_cors_config() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(Some(star()), None, invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::OPTIONS, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("*")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__actual_request_with_cors_configuration_source() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, Some(custom_source()), invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::GET, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("https://domain2.com")
    );
    assert_eq!(
        header(&res, "Access-Control-Allow-Credentials").as_deref(),
        Some("true")
    );
}

#[tokio::test]
async fn cors_url_handler_mapping_tests__pre_flight_request_with_cors_configuration_source() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let h = url_mapping(None, Some(custom_source()), invoked.clone());
    let res = run(
        &h,
        exchange(HttpMethod::OPTIONS, "/welcome.html", "https://domain2.com"),
    )
    .await;
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    assert_eq!(
        header(&res, "Access-Control-Allow-Origin").as_deref(),
        Some("https://domain2.com")
    );
    assert_eq!(
        header(&res, "Access-Control-Allow-Credentials").as_deref(),
        Some("true")
    );
}
