#![allow(non_snake_case)]
//! Ports of Spring's `BodyExtractorsTests`, `BodyInsertersTests` (through the
//! `ServerRequest` body readers and `ServerResponse` body writers that implement them here),
//! `DispatcherHandlerIntegrationTests` and `RouterFunctionMappingTests` (spring-webflux).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpMessageCodecs, HttpStatus, MediaType, PathPattern};
use ultrafast_webflux::{
    Context, HandlerFunction, MATCHING_PATTERN_ATTRIBUTE, RequestPredicates,
    ResponseStatusException, ResponseStatusKind, RouterFunction, RouterFunctions,
    ServerHttpRequest, ServerRequest, ServerResponse, ServerSentEvent, ServerWebExchange,
    URI_TEMPLATE_VARIABLES_ATTRIBUTE, WebClient, collect_body, to_http_handler,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct User {
    username: String,
    password: String,
}

fn post(body: &'static str) -> ultrafast_webflux::MockServerHttpRequest {
    ServerHttpRequest::post("/").body(body)
}

// ------------------------------------------------------------------------ BodyExtractorsTests

#[tokio::test]
async fn body_extractors_tests__to_mono() {
    let r = ServerRequest::from_mock(post("foo").build());
    assert_eq!(r.body_to_mono::<String>().await.unwrap(), "foo");
}

#[tokio::test]
async fn body_extractors_tests__to_mono_with_empty_body_and_no_content_type() {
    let r = ServerRequest::from_mock(ServerHttpRequest::post("/").build());
    let v: Option<HashMap<String, String>> = r.body_to_mono().await.unwrap();
    assert_eq!(v, None);
}

#[tokio::test]
async fn body_extractors_tests__to_flux() {
    let r = ServerRequest::from_mock(post("foo").build());
    let items: Vec<String> = r
        .body_to_flux::<String>()
        .map(|i| i.unwrap())
        .collect()
        .await;
    assert_eq!(items, vec!["foo".to_string()]);
}

#[tokio::test]
async fn body_extractors_tests__to_flux_unacceptable() {
    // No message readers: reading `application/json` is an `UnsupportedMediaTypeException`.
    let exchange = ServerWebExchange::from(
        post("foo")
            .content_type(&MediaType::application_json())
            .build(),
    );
    let r = ServerRequest::new(exchange, Arc::new(HttpMessageCodecs::empty()));
    let err = r.body_to_mono::<User>().await.unwrap_err();
    let rse = err
        .downcast_ref::<ResponseStatusException>()
        .expect("unsupported media type");
    assert_eq!(rse.kind(), ResponseStatusKind::UnsupportedMediaType);
}

#[tokio::test]
async fn body_extractors_tests__to_form_data() {
    let r = ServerRequest::from_mock(
        post("name+1=value+1&name+2=value+2%2B1&name+2=value+2%2B2&name+3")
            .content_type(&MediaType::application_form_urlencoded())
            .build(),
    );
    let form = r.form_data().await.unwrap();
    assert_eq!(form.len(), 3);
    assert_eq!(form.get_first("name 1"), Some("value 1"));
    assert_eq!(
        form.get("name 2"),
        Some(&vec!["value 2+1".to_string(), "value 2+2".to_string()])
    );
    assert!(form.contains_key("name 3"));
    assert_eq!(form.get_first("name 3").filter(|v| !v.is_empty()), None);
}

#[tokio::test]
async fn body_extractors_tests__to_parts() {
    let boundary = "---------------------------9051914041544843365972754266";
    let body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"text\"\r\n\r\ntext default\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"file1\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nContent of a.txt.\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"file2\"; filename=\"a.html\"\r\nContent-Type: text/html\r\n\r\n<!DOCTYPE html><title>Content of a.html.</title>\r\n\
         --{b}--\r\n",
        b = boundary
    );
    let r = ServerRequest::from_mock(
        ServerHttpRequest::post("/")
            .header(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .build(),
    );
    let parts = r.multipart_data().await.unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].name, "text");
    assert_eq!(parts[0].value().as_deref(), Some("text default"));
    assert_eq!(parts[1].name, "file1");
    assert_eq!(parts[1].filename.as_deref(), Some("a.txt"));
    assert_eq!(&parts[1].content[..], b"Content of a.txt.");
    assert_eq!(parts[2].name, "file2");
    assert_eq!(parts[2].filename.as_deref(), Some("a.html"));
    assert_eq!(
        &parts[2].content[..],
        b"<!DOCTYPE html><title>Content of a.html.</title>"
    );
}

#[tokio::test]
async fn body_extractors_tests__to_data_buffers() {
    let r = ServerRequest::from_mock(post("foo").build());
    let bytes = collect_body(r.body_stream()).await.unwrap();
    assert_eq!(&bytes[..], b"foo");
}

// ------------------------------------------------------------------------ BodyInsertersTests

async fn written(response: ServerResponse) -> (ServerWebExchange, String) {
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("/").build());
    response
        .write_to(&exchange, &Context::default())
        .await
        .unwrap();
    let body = exchange.response().body_as_string().await.unwrap();
    (exchange, body)
}

#[tokio::test]
async fn body_inserters_tests__of_string() {
    let (_, body) = written(ServerResponse::ok().body_value("foo")).await;
    assert_eq!(body, "foo");
}

#[tokio::test]
async fn body_inserters_tests__of_object() {
    let user = User {
        username: "foo".into(),
        password: "bar".into(),
    };
    let (_, body) = written(ServerResponse::ok().body_value(user)).await;
    assert_eq!(body, "{\"username\":\"foo\",\"password\":\"bar\"}");
}

#[tokio::test]
async fn body_inserters_tests__of_publisher() {
    let (_, body) = written(
        ServerResponse::ok()
            .content_type(&MediaType::text_plain())
            .body_stream(stream::iter(vec!["foo".to_string()])),
    )
    .await;
    assert_eq!(body, "foo");
}

#[tokio::test]
async fn body_inserters_tests__of_producer_with_mono() {
    let user = User {
        username: "foo".into(),
        password: "bar".into(),
    };
    let (_, body) = written(ServerResponse::ok().body_future(async move { Ok(user) })).await;
    assert_eq!(body, "{\"username\":\"foo\",\"password\":\"bar\"}");
}

#[tokio::test]
async fn body_inserters_tests__of_server_sent_event_flux() {
    let event = ServerSentEvent::builder_data("foo".to_string()).build();
    let (exchange, body) = written(ServerResponse::ok().sse(stream::iter(vec![event]))).await;
    assert_eq!(
        exchange.response().headers().get_content_type(),
        Some(MediaType::new("text", "event-stream").unwrap())
    );
    assert_eq!(body, "data:foo\n\n");
}

#[tokio::test]
async fn body_inserters_tests__of_data_buffers() {
    let (_, body) = written(ServerResponse::ok().body_bytes("foo")).await;
    assert_eq!(body, "foo");
}

// ---------------------------------------------------------- DispatcherHandlerIntegrationTests

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Person {
    name: String,
}

fn person(name: &str) -> Person {
    Person { name: name.into() }
}

/// Spring's `TestConfiguration` router function beans, combined.
fn dispatcher_routes() -> RouterFunction {
    let mono = RouterFunctions::route(
        RequestPredicates::GET("/mono"),
        HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value(person("John")))),
    );
    let flux = RouterFunctions::route(
        RequestPredicates::GET("/flux"),
        HandlerFunction::sync(|_| {
            Ok(ServerResponse::ok()
                .content_type(&MediaType::application_json())
                .body_stream(stream::iter(vec![person("John"), person("Jane")])))
        }),
    );
    let attributes = RouterFunctions::nest(
        RequestPredicates::GET("/attributes"),
        RouterFunctions::route(
            RequestPredicates::GET("/{foo}"),
            HandlerFunction::sync(|req: ServerRequest| {
                let vars = req
                    .attribute::<HashMap<String, String>>(URI_TEMPLATE_VARIABLES_ATTRIBUTE)
                    .expect("URI variables attribute");
                assert_eq!(vars.len(), 1);
                assert_eq!(vars.get("foo").map(String::as_str), Some("bar"));
                let pattern = req
                    .attribute::<PathPattern>(MATCHING_PATTERN_ATTRIBUTE)
                    .expect("matching pattern attribute");
                assert_eq!(pattern.get_pattern_string(), "/attributes/{foo}");
                Ok(ServerResponse::ok().build())
            }),
        ),
    );
    let nested = RouterFunctions::builder()
        .path("/foo", |b| {
            b.nest(
                RequestPredicates::accept(&[MediaType::application_json()]),
                |b| {
                    b.get(
                        "/bar",
                        HandlerFunction::sync(|_| Ok(ServerResponse::ok().build())),
                    )
                },
            )
        })
        .build();
    mono.and(flux).and(attributes).and(nested)
}

fn serve(router: RouterFunction) -> (BoundServer, WebClient) {
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let client = WebClient::create_with(&format!("http://{}", server.local_addr().unwrap()));
    (server, client)
}

#[tokio::test]
async fn dispatcher_handler_integration_tests__mono() {
    let (_s, client) = serve(dispatcher_routes());
    let entity = client
        .get()
        .uri("/mono", &[])
        .retrieve()
        .to_entity::<Person>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(entity.get_body().map(|p| p.name.as_str()), Some("John"));
}

#[tokio::test]
async fn dispatcher_handler_integration_tests__flux() {
    let (_s, client) = serve(dispatcher_routes());
    let entity = client
        .get()
        .uri("/flux", &[])
        .retrieve()
        .to_entity::<Vec<Person>>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    let body = entity.get_body().unwrap();
    assert_eq!(body.len(), 2);
    assert_eq!(body[0].name, "John");
    assert_eq!(body[1].name, "Jane");
}

#[tokio::test]
async fn dispatcher_handler_integration_tests__attributes() {
    let (_s, client) = serve(dispatcher_routes());
    let entity = client
        .get()
        .uri("/attributes/bar", &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
}

#[tokio::test]
async fn dispatcher_handler_integration_tests__nested() {
    let (_s, client) = serve(dispatcher_routes());
    let entity = client
        .get()
        .uri("/foo/bar", &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
}

// ----------------------------------------------------------------- RouterFunctionMappingTests

fn request(uri: &str) -> ServerRequest {
    ServerRequest::from_mock(ServerHttpRequest::get(uri).build())
}

#[test]
fn router_function_mapping_tests__normal() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().build()));
    let h2 = handler.clone();
    let router = RouterFunction::of(move |_| Some(h2.clone()));
    assert_eq!(
        router.route(&request("https://example.com/match")),
        Some(handler)
    );
}

#[test]
fn router_function_mapping_tests__no_match() {
    let router = RouterFunction::of(|_| None);
    assert_eq!(router.route(&request("https://example.com/match")), None);
}

#[test]
fn router_function_mapping_tests__mapped_request_should_hold_attributes() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().build()));
    let router = RouterFunctions::builder()
        .get("/match", handler.clone())
        .build();
    let req = request("https://example.com/match");
    assert_eq!(router.route(&req), Some(handler));
    let pattern = req
        .attribute::<PathPattern>(MATCHING_PATTERN_ATTRIBUTE)
        .expect("matching pattern");
    assert_eq!(pattern.get_pattern_string(), "/match");
    assert!(
        req.attribute::<HashMap<String, String>>(URI_TEMPLATE_VARIABLES_ATTRIBUTE)
            .is_some()
    );
}
