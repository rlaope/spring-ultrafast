#![allow(non_snake_case)]
//! Ports of Spring's `RouterFunctionsTests`, `RouterFunctionTests` and
//! `RouterFunctionBuilderTests` (spring-webflux).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ultrafast_webflux::router::RouteAttributes;
use ultrafast_webflux::web::{CorsConfiguration, HttpHeaders, HttpMethod, HttpStatus, MediaType};
use ultrafast_webflux::{
    CorsWebFilter, HandlerError, HandlerFilterFunction, HandlerFunction, HandlerStrategies,
    RequestPredicate, RequestPredicates, ResponseStatusException, RouterFunction, RouterFunctions,
    RouterVisitor, ServerHttpRequest, ServerHttpResponse, ServerRequest, ServerResponse,
    ServerWebExchange, to_http_handler, to_http_handler_with, web_filter,
};

fn req(b: ultrafast_webflux::MockServerHttpRequest) -> ServerRequest {
    ServerRequest::from_mock(b.build())
}

fn ok_handler() -> HandlerFunction {
    HandlerFunction::sync(|_| Ok(ServerResponse::ok().build()))
}

async fn status_of(route: &RouterFunction, request: ServerRequest) -> Option<u16> {
    let h = route.route(&request)?;
    Some(
        h.handle(request)
            .await
            .expect("handler")
            .status_code()
            .value(),
    )
}

// ------------------------------------------------------------------ RouterFunctionsTests

#[test]
fn router_functions_tests__route_match() {
    let handler = ok_handler();
    let request = req(ServerHttpRequest::get("https://example.com"));
    let result = RouterFunctions::route(RequestPredicate::of(|_| true), handler.clone());
    assert_eq!(result.route(&request), Some(handler));
}

#[test]
fn router_functions_tests__route_no_match() {
    let request = req(ServerHttpRequest::get("https://example.com"));
    let result = RouterFunctions::route(RequestPredicate::of(|_| false), ok_handler());
    assert_eq!(result.route(&request), None);
}

#[test]
fn router_functions_tests__nest_match() {
    let handler = ok_handler();
    let h2 = handler.clone();
    let router = RouterFunction::of(move |_| Some(h2.clone()));
    let request = req(ServerHttpRequest::get("https://example.com"));
    // A predicate whose nest() returns the request.
    let result = RouterFunctions::nest(RequestPredicate::of(|_| true), router);
    assert_eq!(result.route(&request), Some(handler));
}

#[test]
fn router_functions_tests__nest_no_match() {
    let handler = ok_handler();
    let router = RouterFunction::of(move |_| Some(handler.clone()));
    let request = req(ServerHttpRequest::get("https://example.com"));
    let result = RouterFunctions::nest(RequestPredicate::of(|_| false), router);
    assert_eq!(result.route(&request), None);
}

async fn handle(
    handler: ultrafast_webflux::HttpHandler,
    r: ServerHttpRequest,
) -> ServerHttpResponse {
    let response = ServerHttpResponse::new();
    handler.handle(r, response.clone()).await;
    response
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_normal() {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(ServerResponse::accepted().build())),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::ACCEPTED.into()));
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_handler_throws_exception() {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| panic!("IllegalStateException")),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(
        res.status_code(),
        Some(HttpStatus::INTERNAL_SERVER_ERROR.into())
    );
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_handler_returns_exception() {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::new(|_| async {
            Err::<ServerResponse, HandlerError>("IllegalStateException".into())
        }),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(
        res.status_code(),
        Some(HttpStatus::INTERNAL_SERVER_ERROR.into())
    );
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_handler_response_status_exception() {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::new(|_| async {
            Err::<ServerResponse, _>(ResponseStatusException::new(
                HttpStatus::NOT_FOUND,
                Some("Not found"),
            ))
        }),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::NOT_FOUND.into()));
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_route_not_found_returns_response_status_exception()
{
    let router = RouterFunctions::route(
        RequestPredicates::GET("/path"),
        HandlerFunction::sync(|_| Ok(ServerResponse::accepted().build())),
    );
    let strategies = HandlerStrategies::empty()
        .exception_handler(|exchange: ServerWebExchange, _e| async move {
            exchange.response().set_status_code(HttpStatus::NOT_FOUND);
            exchange
                .response()
                .write_with(ultrafast_webflux::body_of("Custom response"));
            Ok(())
        })
        .build();
    let res = handle(
        to_http_handler_with(router, strategies),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::NOT_FOUND.into()));
    assert_eq!(res.body_as_string().await.unwrap(), "Custom response");
}

fn failing_writer(throw: bool) -> ServerResponse {
    ServerResponse::with_writer(
        HttpStatus::OK,
        Arc::new(move |_ex, _ctx| {
            if throw {
                std::panic::panic_any(ResponseStatusException::new(
                    HttpStatus::NOT_FOUND,
                    Some("Not found"),
                ));
            }
            Box::pin(async {
                Err(Box::new(ResponseStatusException::new(
                    HttpStatus::NOT_FOUND,
                    Some("Not found"),
                )) as HandlerError)
            })
        }),
    )
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_handler_return_response_status_exception_in_response_write_to()
 {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(failing_writer(false))),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::NOT_FOUND.into()));
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_handler_throw_response_status_exception_in_response_write_to()
 {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(failing_writer(true))),
    );
    let res = handle(
        to_http_handler(router),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::NOT_FOUND.into()));
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_pre_flight_request_default_handling() {
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(ServerResponse::accepted().build())),
    );
    let r = ServerHttpRequest::options("https://localhost")
        .header("Origin", "https://example.com")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "PUT")
        .build();
    let res = handle(to_http_handler(router), r).await;
    assert_eq!(res.status_code(), Some(HttpStatus::FORBIDDEN.into()));
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_pre_flight_request_handled() {
    let cors = CorsWebFilter::new(|ex: &ServerWebExchange| {
        if ex.request().path() == "/path" {
            let mut c = CorsConfiguration::new();
            c.add_allowed_origin("https://example.com");
            c.add_allowed_method("PUT");
            Some(c)
        } else {
            None
        }
    });
    let router = RouterFunctions::builder()
        .put("/path", HandlerFunction::sync(|_| panic!("Not expected")))
        .build();
    let strategies = HandlerStrategies::builder()
        .web_filter(Arc::new(cors))
        .build();
    let r = ServerHttpRequest::options("https://localhost/path")
        .header("Origin", "https://example.com")
        .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD, "PUT")
        .build();
    let res = handle(to_http_handler_with(router, strategies), r).await;
    assert_eq!(res.status_code(), None);
}

#[tokio::test]
async fn router_functions_tests__to_http_handler_web_filter() {
    let invoked = Arc::new(AtomicBool::new(false));
    let i2 = invoked.clone();
    let filter = web_filter(move |ex, chain: ultrafast_webflux::WebFilterChain| {
        i2.store(true, Ordering::SeqCst);
        chain.filter(ex)
    });
    let router = RouterFunctions::route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(ServerResponse::accepted().build())),
    );
    let strategies = HandlerStrategies::builder().web_filter(filter).build();
    let res = handle(
        to_http_handler_with(router, strategies),
        ServerHttpRequest::get("https://localhost").build(),
    )
    .await;
    assert_eq!(res.status_code(), Some(HttpStatus::ACCEPTED.into()));
    assert!(invoked.load(Ordering::SeqCst));
}

// -------------------------------------------------------------------- RouterFunctionTests

#[test]
fn router_function_tests__and() {
    let handler = ok_handler();
    let h2 = handler.clone();
    let r1 = RouterFunction::of(|_| None);
    let r2 = RouterFunction::of(move |_| Some(h2.clone()));
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert_eq!(r1.and(r2).route(&request), Some(handler));
}

#[tokio::test]
async fn router_function_tests__and_other() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("42")));
    let h2 = handler.clone();
    let r1 = RouterFunction::of(|_| None);
    let r2 = RouterFunction::of(move |_| Some(h2.clone()));
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert_eq!(r1.and_other(r2).route(&request), Some(handler));
}

#[test]
fn router_function_tests__and_route() {
    let r1 = RouterFunction::of(|_| None);
    let result = r1.and_route(
        RequestPredicate::of(|_| true),
        HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("42"))),
    );
    let request = req(ServerHttpRequest::get("https://example.com"));
    assert!(result.route(&request).is_some());
}

#[tokio::test]
async fn router_function_tests__filter() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("42")));
    let router = RouterFunction::of(move |_| Some(handler.clone()));
    // The filter maps the string entity to an integer one.
    let filter = HandlerFilterFunction::new(|request, next: HandlerFunction| async move {
        let response = next.handle(request).await?;
        let s: String = serde_json::from_value(response.entity().cloned().unwrap()).unwrap();
        let n: i32 = s.parse().unwrap();
        Ok(ServerResponse::ok().body_value(n))
    });
    let result = router.filter(filter);
    let request = req(ServerHttpRequest::get("https://example.com"));
    let response = result
        .route(&request)
        .unwrap()
        .handle(request)
        .await
        .unwrap();
    assert_eq!(response.entity(), Some(&serde_json::json!(42)));
}

#[derive(Default)]
struct AttributesTestVisitor {
    nested: Vec<Option<RouteAttributes>>,
    attributes: Option<RouteAttributes>,
    router_functions_attributes: Vec<Vec<RouteAttributes>>,
    visit_count: usize,
}

impl RouterVisitor for AttributesTestVisitor {
    fn start_nested(&mut self, _p: &RequestPredicate) {
        self.nested.insert(0, self.attributes.take());
    }
    fn end_nested(&mut self, _p: &RequestPredicate) {
        self.attributes = self.nested.remove(0);
    }
    fn route(&mut self, _p: &RequestPredicate, _h: &HandlerFunction) {
        let mut all: Vec<RouteAttributes> = self.attributes.take().into_iter().collect();
        all.extend(self.nested.iter().flatten().cloned());
        self.router_functions_attributes.push(all);
    }
    fn attributes(&mut self, a: &RouteAttributes) {
        self.attributes = Some(a.clone());
        self.visit_count += 1;
    }
}

fn map(pairs: &[(&str, &str)]) -> RouteAttributes {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect::<BTreeMap<_, _>>()
}

fn expected_attributes() -> Vec<Vec<RouteAttributes>> {
    vec![
        vec![map(&[("foo", "bar"), ("baz", "qux")])],
        vec![map(&[("foo", "bar"), ("baz", "qux")])],
        vec![map(&[("foo", "bar")]), map(&[("foo", "n1")])],
        vec![map(&[("baz", "qux")]), map(&[("foo", "n1")])],
        vec![
            map(&[("foo", "n3")]),
            map(&[("foo", "n2")]),
            map(&[("foo", "n1")]),
        ],
    ]
}

#[test]
fn router_function_tests__attributes() {
    let ok = ok_handler;
    let route = RouterFunctions::route(RequestPredicates::GET("/atts/1"), ok())
        .with_attribute("foo", "bar")
        .with_attribute("baz", "qux")
        .and(
            RouterFunctions::route(RequestPredicates::GET("/atts/2"), ok()).with_attributes(|a| {
                a.insert("foo".into(), "bar".into());
                a.insert("baz".into(), "qux".into());
            }),
        )
        .and(
            RouterFunctions::nest(
                RequestPredicates::path("/atts"),
                RouterFunctions::route(RequestPredicates::GET("/3"), ok())
                    .with_attribute("foo", "bar")
                    .and(
                        RouterFunctions::route(RequestPredicates::GET("/4"), ok())
                            .with_attribute("baz", "qux"),
                    )
                    .and(
                        RouterFunctions::nest(
                            RequestPredicates::path("/5"),
                            RouterFunctions::route(
                                RequestPredicates::method(HttpMethod::GET),
                                ok(),
                            )
                            .with_attribute("foo", "n3"),
                        )
                        .with_attribute("foo", "n2"),
                    ),
            )
            .with_attribute("foo", "n1"),
        );
    let mut visitor = AttributesTestVisitor::default();
    route.accept(&mut visitor);
    assert_eq!(visitor.router_functions_attributes, expected_attributes());
    assert_eq!(visitor.visit_count, 7);
}

// ------------------------------------------------------------- RouterFunctionBuilderTests

#[tokio::test]
async fn router_function_builder_tests__route() {
    let route = RouterFunctions::builder()
        .get("/foo", ok_handler())
        .post_with(
            "/",
            RequestPredicates::content_type(&[MediaType::text_plain()]),
            HandlerFunction::sync(|_| Ok(ServerResponse::no_content().build())),
        )
        .route(
            RequestPredicates::HEAD("/foo"),
            HandlerFunction::sync(|_| Ok(ServerResponse::accepted().build())),
        )
        .build();
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::get("https://example.com/foo"))
        )
        .await,
        Some(200)
    );
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::head("https://example.com/foo"))
        )
        .await,
        Some(202)
    );
    let text =
        ServerHttpRequest::post("https://example.com/").content_type(&MediaType::text_plain());
    assert_eq!(status_of(&route, req(text)).await, Some(204));
    assert_eq!(
        status_of(&route, req(ServerHttpRequest::post("https://example.com/"))).await,
        None
    );
}

fn resource_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/resources")
}

#[tokio::test]
async fn router_function_builder_tests__resource() {
    let file = resource_dir().join("response.txt");
    assert!(file.exists());
    let route = RouterFunctions::builder()
        .resource(RequestPredicates::path("/test"), file)
        .build();
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::get("https://localhost/test"))
        )
        .await,
        Some(200)
    );
}

#[tokio::test]
async fn router_function_builder_tests__resources() {
    let route = RouterFunctions::builder()
        .resources("/resources/**", resource_dir())
        .build();
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::get(
                "https://localhost/resources/response.txt"
            ))
        )
        .await,
        Some(200)
    );
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::post(
                "https://localhost/resources/foo.txt"
            ))
        )
        .await,
        None
    );
}

#[tokio::test]
async fn router_function_builder_tests__resources_caching() {
    let route = RouterFunctions::builder()
        .resources_with_headers("/resources/**", resource_dir(), |_, h| {
            h.set_cache_control("max-age=60");
        })
        .build();
    let request = req(ServerHttpRequest::get(
        "https://localhost/resources/response.txt",
    ));
    let res = route
        .route(&request)
        .unwrap()
        .handle(request)
        .await
        .unwrap();
    assert_eq!(
        res.headers().get_cache_control().as_deref(),
        Some("max-age=60")
    );
}

#[tokio::test]
async fn router_function_builder_tests__nest() {
    let route = RouterFunctions::builder()
        .path("/foo", |b| {
            b.path_router(
                "/bar",
                RouterFunctions::builder().get("/baz", ok_handler()).build(),
            )
        })
        .build();
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::get("https://localhost/foo/bar/baz"))
        )
        .await,
        Some(200)
    );
}

#[tokio::test]
async fn router_function_builder_tests__filters() {
    let count = Arc::new(AtomicUsize::new(0));
    let (c1, c2, c3) = (count.clone(), count.clone(), count.clone());
    let route = RouterFunctions::builder()
        .get("/foo", ok_handler())
        .get(
            "/bar",
            HandlerFunction::new(|_| async {
                Err::<ServerResponse, HandlerError>(Box::new(std::fmt::Error))
            }),
        )
        .before(move |r| {
            assert_eq!(c1.fetch_add(1, Ordering::SeqCst), 0);
            r
        })
        .after(move |_, res| {
            assert_eq!(c2.fetch_add(1, Ordering::SeqCst), 3);
            res
        })
        .filter(HandlerFilterFunction::new(
            move |r, next: HandlerFunction| {
                let c3 = c3.clone();
                async move {
                    assert_eq!(c3.fetch_add(1, Ordering::SeqCst), 1);
                    let fut = next.handle(r);
                    assert_eq!(c3.fetch_add(1, Ordering::SeqCst), 2);
                    fut.await
                }
            },
        ))
        .on_error::<std::fmt::Error, _, _>(|_, _| async {
            Ok(ServerResponse::status(HttpStatus::INTERNAL_SERVER_ERROR).build())
        })
        .build();
    assert_eq!(
        status_of(&route, req(ServerHttpRequest::get("https://localhost/foo"))).await,
        Some(200)
    );
    assert_eq!(count.load(Ordering::SeqCst), 4);
    count.store(0, Ordering::SeqCst);
    assert_eq!(
        status_of(&route, req(ServerHttpRequest::get("https://localhost/bar"))).await,
        Some(500)
    );
}

#[derive(Debug)]
struct IoError;
impl std::fmt::Display for IoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IOException")
    }
}
impl std::error::Error for IoError {}

#[tokio::test]
async fn router_function_builder_tests__multiple_on_errors() {
    let route = RouterFunctions::builder()
        .get(
            "/error",
            HandlerFunction::new(|_| async {
                Err::<ServerResponse, HandlerError>(Box::new(IoError))
            }),
        )
        .on_error::<IoError, _, _>(|_, _| async { Ok(ServerResponse::status(200).build()) })
        .on_any_error(|_, _| async { Ok(ServerResponse::status(201).build()) })
        .build();
    assert_eq!(
        status_of(
            &route,
            req(ServerHttpRequest::get("https://example.com/error"))
        )
        .await,
        Some(200)
    );
}

#[test]
fn router_function_builder_tests__attributes() {
    let ok = ok_handler;
    let route = RouterFunctions::builder()
        .get("/atts/1", ok())
        .with_attribute("foo", "bar")
        .with_attribute("baz", "qux")
        .get("/atts/2", ok())
        .with_attributes(|a| {
            a.insert("foo".into(), "bar".into());
            a.insert("baz".into(), "qux".into());
        })
        .path("/atts", |b1| {
            b1.get("/3", ok())
                .with_attribute("foo", "bar")
                .get("/4", ok())
                .with_attribute("baz", "qux")
                .path("/5", |b2| b2.get_any(ok()).with_attribute("foo", "n3"))
                .with_attribute("foo", "n2")
        })
        .with_attribute("foo", "n1")
        .build();
    let mut visitor = AttributesTestVisitor::default();
    route.accept(&mut visitor);
    assert_eq!(visitor.router_functions_attributes, expected_attributes());
    assert_eq!(visitor.visit_count, 7);
}
