#![allow(non_snake_case)]
//! Ports of Spring's annotated-controller and handler integration tests that run over HTTP
//! (spring-webflux): `SseIntegrationTests`, `ControllerInputIntegrationTests`,
//! `JacksonStreamingIntegrationTests`, `RequestMappingIntegrationTests`,
//! `InvalidHttpMethodIntegrationTests` and `FlushingIntegrationTests`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use ultrafast_webflux::controller::controller_router;
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpStatus, MediaType};
use ultrafast_webflux::{
    HandlerFunction, RequestPredicates, RouterFunction, RouterFunctions, ServerResponse,
    ServerSentEvent, WebClient, application_ndjson, rest_controller, text_event_stream,
    to_http_handler,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    name: String,
}

fn person(name: &str) -> Person {
    Person {
        name: name.to_string(),
    }
}

fn serve(router: RouterFunction) -> (BoundServer, String) {
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    (server, base)
}

/// Spring: `testInterval(Duration.ofMillis(1), n)`.
fn interval(n: u64) -> impl Stream<Item = u64> + Send {
    stream::iter(0..n).then(|l| async move {
        tokio::time::sleep(Duration::from_millis(1)).await;
        l
    })
}

// --------------------------------------------------------------------- SseIntegrationTests

#[rest_controller]
#[request_mapping("/sse")]
pub struct SseController;

#[rest_controller]
impl SseController {
    #[get_mapping("/string")]
    fn string(&self) -> impl Stream<Item = String> + Send + use<> {
        interval(50).map(|l| format!("foo {l}"))
    }

    #[get_mapping("/person")]
    fn person(&self) -> impl Stream<Item = Person> + Send + use<> {
        interval(50).map(|l| person(&format!("foo {l}")))
    }

    #[get_mapping("/event")]
    fn sse(&self) -> impl Stream<Item = ServerSentEvent<Person>> + Send + use<> {
        interval(2).map(|l| {
            ServerSentEvent::builder_data(person(&format!("foo {l}")))
                .id(l.to_string())
                .comment(format!("bar {l}"))
                .build()
        })
    }
}

fn sse_client() -> (BoundServer, WebClient) {
    let (server, base) = serve(controller_router(Arc::new(SseController)));
    (server, WebClient::create_with(&format!("{base}/sse")))
}

#[tokio::test]
async fn sse_integration_tests__sse_as_string() {
    let (_server, client) = sse_client();
    let first: Vec<String> = client
        .get()
        .uri("/string", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_flux::<String>()
        .take(2)
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(first, vec!["foo 0".to_string(), "foo 1".to_string()]);
}

#[tokio::test]
async fn sse_integration_tests__sse_as_person() {
    let (_server, client) = sse_client();
    let first: Vec<Person> = client
        .get()
        .uri("/person", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_flux::<Person>()
        .take(2)
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(first, vec![person("foo 0"), person("foo 1")]);
}

fn verify_person_events(events: &[ServerSentEvent<Person>]) {
    assert_eq!(events.len(), 2);
    for (i, event) in events.iter().enumerate() {
        assert_eq!(event.id(), Some(i.to_string().as_str()));
        assert_eq!(event.data(), Some(&person(&format!("foo {i}"))));
        assert_eq!(event.comment(), Some(format!("bar {i}").as_str()));
        assert_eq!(event.event(), None);
        assert_eq!(event.retry(), None);
    }
}

#[tokio::test]
async fn sse_integration_tests__sse_as_event() {
    let (_server, client) = sse_client();
    let events: Vec<ServerSentEvent<Person>> = client
        .get()
        .uri("/event", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_sse::<Person>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    verify_person_events(&events);
}

#[tokio::test]
async fn sse_integration_tests__sse_as_event_without_accept_header() {
    let (_server, client) = sse_client();
    let events: Vec<ServerSentEvent<Person>> = client
        .get()
        .uri("/event", &[])
        .retrieve()
        .body_to_sse::<Person>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    verify_person_events(&events);
}

// --------------------------------------------------------- ControllerInputIntegrationTests

#[rest_controller]
pub struct InputController;

#[rest_controller]
impl InputController {
    /// Spring: `Publisher<String> param(@RequestParam String name)` -> `"Hello ", name, "!"`.
    #[get_mapping("/param")]
    fn param(&self, #[request_param] name: String) -> impl Stream<Item = String> + Send + use<> {
        stream::iter(vec!["Hello ".to_string(), name, "!".to_string()])
    }
}

async fn get_text(base: &str, path: &str) -> String {
    let res = reqwest::get(format!("{base}{path}")).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    res.text().await.unwrap()
}

#[tokio::test]
async fn controller_input_integration_tests__handle_with_param() {
    let (_server, base) = serve(controller_router(Arc::new(InputController)));
    assert_eq!(get_text(&base, "/param?name=George").await, "Hello George!");
}

#[tokio::test]
async fn controller_input_integration_tests__handle_with_encoded_param() {
    let (_server, base) = serve(controller_router(Arc::new(InputController)));
    assert_eq!(
        get_text(&base, "/param?name=%20%2B+%C3%A0").await,
        "Hello  + \u{e0}!"
    );
}

// -------------------------------------------------------- JacksonStreamingIntegrationTests

#[rest_controller]
pub struct JacksonStreamingController;

#[rest_controller]
impl JacksonStreamingController {
    #[get_mapping(path = "/stream", produces = "application/x-ndjson")]
    fn person(&self) -> impl Stream<Item = Person> + Send + use<> {
        interval(50).map(|l| person(&format!("foo {l}")))
    }
}

#[tokio::test]
async fn jackson_streaming_integration_tests__json_streaming() {
    let (_server, base) = serve(controller_router(Arc::new(JacksonStreamingController)));
    let first: Vec<Person> = WebClient::create_with(&base)
        .get()
        .uri("/stream", &[])
        .accept(&[application_ndjson()])
        .retrieve()
        .body_to_flux::<Person>()
        .take(2)
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(first, vec![person("foo 0"), person("foo 1")]);
}

// ---------------------------------------------------------- RequestMappingIntegrationTests

#[rest_controller]
pub struct TestRestController;

#[rest_controller]
impl TestRestController {
    #[get_mapping]
    fn get(&self) -> String {
        "root".to_string()
    }

    #[get_mapping("/text")]
    fn text_get(&self) -> String {
        "Foo".to_string()
    }

    #[request_mapping(path = "/text", method = "HEAD")]
    fn text_head(&self) -> String {
        "Foo".to_string()
    }

    /// Spring: `Publisher<Long> stream()` = `testInterval(1ms, 5)`.
    #[get_mapping("/stream")]
    fn stream(&self) -> impl Stream<Item = u64> + Send + use<> {
        interval(5)
    }

    /// Spring: `Mono<String> postDelayedInput(@RequestBody String text)`.
    #[post_mapping("/post")]
    async fn post_delayed_input(&self, #[request_body] text: String) -> String {
        tokio::time::sleep(Duration::from_millis(1)).await;
        text
    }
}

fn rest() -> (BoundServer, String) {
    serve(controller_router(Arc::new(TestRestController)))
}

#[tokio::test]
async fn request_mapping_integration_tests__http_head() {
    let (_server, base) = rest();
    let res = reqwest::Client::new()
        .head(format!("{base}/text"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert!(res.headers().get("Content-Type").is_some());
}

#[tokio::test]
async fn request_mapping_integration_tests__stream() {
    let (_server, base) = rest();
    let res = reqwest::Client::new()
        .get(format!("{base}/stream"))
        .header("Accept", "application/json")
        .send()
        .await
        .unwrap();
    let values: Vec<u64> = serde_json::from_str(&res.text().await.unwrap()).unwrap();
    assert_eq!(values, vec![0, 1, 2, 3, 4]);
}

#[tokio::test]
async fn request_mapping_integration_tests__request_body_and_delayed_response() {
    let (_server, base) = rest();
    let res = reqwest::Client::new()
        .post(format!("{base}/post"))
        .header("Content-Type", "text/plain")
        .body("text")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert_eq!(res.text().await.unwrap(), "text");
}

// ------------------------------------------------------- InvalidHttpMethodIntegrationTests

#[tokio::test]
async fn invalid_http_method_integration_tests__invalid_http_method() {
    let router = RouterFunctions::route(
        RequestPredicates::GET("/"),
        HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("FOO"))),
    )
    .and_route(
        RequestPredicates::all(),
        HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("BAR"))),
    );
    let (_server, base) = serve(router);
    let res = reqwest::Client::new()
        .request(
            reqwest::Method::from_bytes(b"BAZ").unwrap(),
            format!("{base}/"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.text().await.unwrap(), "BAR");
}

// ---------------------------------------------------------------- FlushingIntegrationTests

/// Spring: `FlushingHandler#chunks1K`: 1 KiB lines of `0123456789...` ending in `\n`.
fn chunk_1k() -> String {
    let mut s: String = "0123456789".chars().cycle().take(1023).collect();
    s.push('\n');
    s
}

fn flushing_router() -> RouterFunction {
    RouterFunctions::builder()
        .get(
            "/write-and-flush",
            HandlerFunction::sync(|_| {
                let items = interval(2)
                    .map(|l| format!("data{l}\n"))
                    .chain(stream::pending());
                Ok(ServerResponse::ok()
                    .content_type(&MediaType::text_plain())
                    .body_stream(items))
            }),
        )
        .get(
            "/write-and-complete",
            HandlerFunction::sync(|_| {
                let items = stream::iter((0..64).map(|_| chunk_1k()));
                Ok(ServerResponse::ok()
                    .content_type(&MediaType::text_plain())
                    .body_stream(items))
            }),
        )
        .get(
            "/write-and-never-complete",
            HandlerFunction::sync(|_| {
                let items = stream::iter((0..64).map(|_| chunk_1k())).chain(stream::pending());
                Ok(ServerResponse::ok()
                    .content_type(&MediaType::text_plain())
                    .body_stream(items))
            }),
        )
        .build()
}

#[tokio::test]
async fn flushing_integration_tests__write_and_flush_with() {
    let (_server, base) = serve(flushing_router());
    let res = reqwest::get(format!("{base}/write-and-flush"))
        .await
        .unwrap();
    let mut body = res.bytes_stream();
    let mut seen = String::new();
    let read = async {
        while let Some(chunk) = body.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            if seen.trim_end().ends_with("data1") {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .expect("both items flushed before the stream completes");
    assert_eq!(seen.replace('\n', ""), "data0data1");
}

#[tokio::test]
async fn flushing_integration_tests__write_and_auto_flush_on_complete() {
    let (_server, base) = serve(flushing_router());
    let value = WebClient::create_with(&base)
        .get()
        .uri("/write-and-complete", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value.len(), 64 * 1024);
}

#[tokio::test]
async fn flushing_integration_tests__write_and_auto_flush_before_complete() {
    let (_server, base) = serve(flushing_router());
    let res = reqwest::get(format!("{base}/write-and-never-complete"))
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), HttpStatus::OK.value());
    let mut body = res.bytes_stream();
    let first = tokio::time::timeout(Duration::from_secs(10), body.next())
        .await
        .expect("data flushed before completion")
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&first).starts_with("0123456789"));
}
