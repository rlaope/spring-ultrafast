#![allow(non_snake_case)]
//! Ports of the remaining `WebClientIntegrationTests` methods (spring-webflux,
//! `org.springframework.web.reactive.function.client`), on a local `MockWebServer` stand-in
//! (the same pattern as `tests/web_client_tests.rs`).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpHeaders, HttpMethod, HttpStatus, HttpStatusCode, MediaType};
use ultrafast_webflux::{
    HandlerError, HandlerFunction, RouterFunction, ServerRequest, ServerResponse, WebClient,
    WebClientResponseException, to_http_handler,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Pojo {
    foo: String,
    bar: String,
}

#[derive(Debug)]
struct MyException(String);

impl std::fmt::Display for MyException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MyException {}

#[derive(Clone, Debug)]
struct Recorded {
    method: HttpMethod,
    target: String,
    headers: HttpHeaders,
    body: String,
}

#[derive(Clone)]
struct Prepared {
    code: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Prepared {
    fn ok() -> Self {
        Prepared {
            code: 200,
            headers: Vec::new(),
            body: String::new(),
        }
    }
    fn code(mut self, code: u16) -> Self {
        self.code = code;
        self
    }
    fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
    fn body(mut self, b: &str) -> Self {
        self.body = b.into();
        self
    }
}

/// Spring: `MockWebServer`: answers prepared responses in order and records the requests.
struct MockWebServer {
    _server: BoundServer,
    base: String,
    prepared: Arc<Mutex<Vec<Prepared>>>,
    recorded: Arc<Mutex<Vec<Recorded>>>,
}

impl MockWebServer {
    fn start() -> Self {
        let prepared: Arc<Mutex<Vec<Prepared>>> = Arc::default();
        let recorded: Arc<Mutex<Vec<Recorded>>> = Arc::default();
        let (p, r) = (prepared.clone(), recorded.clone());
        let router = RouterFunction::of(move |_| {
            let (p, r) = (p.clone(), r.clone());
            Some(HandlerFunction::new(move |req: ServerRequest| {
                let (p, r) = (p.clone(), r.clone());
                async move {
                    let ex = req.exchange().request().clone();
                    let target = match ex.query() {
                        Some(q) => format!("{}?{q}", ex.path()),
                        None => ex.path().to_string(),
                    };
                    let body = req.body_to_string().await.unwrap_or_default();
                    r.lock().unwrap().push(Recorded {
                        method: ex.method().clone(),
                        target,
                        headers: ex.headers().clone(),
                        body,
                    });
                    let next = {
                        let mut v = p.lock().unwrap();
                        if v.is_empty() {
                            Prepared::ok()
                        } else {
                            v.remove(0)
                        }
                    };
                    let mut b = ServerResponse::status(HttpStatusCode(next.code));
                    for (k, v) in &next.headers {
                        b = b.header(k, v);
                    }
                    Ok::<_, HandlerError>(b.body_bytes(Bytes::from(next.body)))
                }
            }))
        });
        let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let server =
            BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        MockWebServer {
            _server: server,
            base,
            prepared,
            recorded,
        }
    }
    fn prepare(&self, r: Prepared) {
        self.prepared.lock().unwrap().push(r);
    }
    fn client(&self) -> WebClient {
        WebClient::create_with(&self.base)
    }
    fn expect_request_count(&self, n: usize) {
        assert_eq!(self.recorded.lock().unwrap().len(), n);
    }
    fn take_request(&self) -> Recorded {
        self.recorded.lock().unwrap().remove(0)
    }
}

fn accept_of(r: &Recorded) -> Option<&str> {
    r.headers.get_first(HttpHeaders::ACCEPT)
}

const JSON: &str = "{\"bar\":\"barbar\",\"foo\":\"foofoo\"}";

#[tokio::test]
async fn web_client_integration_tests__retrieve_json_as_serialized_text() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(JSON),
    );
    let result = s
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(result.as_deref(), Some(JSON));
    s.expect_request_count(1);
    let r = s.take_request();
    assert_eq!(r.target, "/json");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test]
async fn web_client_integration_tests__retrieve500_as_bodiless_entity() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body("Internal Server error"),
    );
    let err = s
        .client()
        .get()
        .uri("/", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<WebClientResponseException>().is_some());
    s.expect_request_count(1);
    let r = s.take_request();
    assert_eq!(r.target, "/");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test]
async fn web_client_integration_tests__post_large_text_file() {
    let s = MockWebServer::start();
    s.prepare(Prepared::ok());
    // Spring reads `largeTextFile.txt` (about 60 KB) in 4096-byte buffers; the same size of
    // text is posted here.
    let line = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor.\n";
    let text: String = line.repeat(60_000 / line.len());
    let result = s
        .client()
        .post()
        .uri("/", &[])
        .body_value(&text)
        .retrieve()
        .body_to_mono::<()>()
        .await
        .unwrap();
    assert_eq!(result, None);
    let r = s.take_request();
    assert_eq!(r.method, HttpMethod::POST);
    assert_eq!(r.body, text);
}

#[tokio::test]
async fn web_client_integration_tests__status_handler_with_error_body_transformation() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "application/json")
            .body(JSON),
    );
    let err = s
        .client()
        .get()
        .uri("/json", &[])
        .retrieve()
        .on_status(
            |status| status.is_error(),
            |response| async move {
                match response.body_to_mono::<Pojo>().await {
                    Ok(Some(pojo)) => Some(Box::new(MyException(pojo.foo)) as HandlerError),
                    Ok(None) => None,
                    Err(e) => Some(e),
                }
            },
        )
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    let my = err.downcast_ref::<MyException>().expect("MyException");
    assert_eq!(my.to_string(), "foofoo");
}

#[tokio::test]
async fn web_client_integration_tests__status_handler_suppressed_error_signal_with_entity() {
    let s = MockWebServer::start();
    let content = "Internal Server error";
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body(content),
    );
    let entity = s
        .client()
        .get()
        .uri("/", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .on_status(|status| status.is_5xx_server_error(), |_| async { None })
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::INTERNAL_SERVER_ERROR);
    assert_eq!(entity.get_body().map(String::as_str), Some(content));
    s.expect_request_count(1);
    let r = s.take_request();
    assert_eq!(r.target, "/");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test]
async fn web_client_integration_tests__status_handler_suppressed_error_signal_with_flux() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body("Internal Server error"),
    );
    let items: Vec<String> = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .on_status(|status| status.is_5xx_server_error(), |_| async { None })
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(items, vec!["Internal Server error".to_string()]);
    s.expect_request_count(1);
    let r = s.take_request();
    assert_eq!(accept_of(&r), Some("*/*"));
    assert_eq!(r.target, "/greeting");
}

#[tokio::test]
async fn web_client_integration_tests__exchange_for_json_as_bodiless_entity() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(JSON),
    );
    let entity = s
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(
        entity.get_headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(entity.get_headers().get_content_length(), 31);
    assert!(entity.get_body().is_none());
    s.expect_request_count(1);
    let r = s.take_request();
    assert_eq!(r.target, "/json");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test]
async fn web_client_integration_tests__exchange_for_empty_body_as_void_entity() {
    let s = MockWebServer::start();
    s.prepare(Prepared::ok().header("Content-Length", "0"));
    let entity = s
        .client()
        .get()
        .uri("/noContent", &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert!(entity.get_status_code().is_2xx_successful());
}

#[tokio::test]
async fn web_client_integration_tests__retrieve_json_array_as_bodiless_entity_should_release_connection()
 {
    let s = MockWebServer::start();
    let client = s.client();
    let item = "{\"bar\":\"bar\",\"foo\":\"foo\"}";
    let json = format!("[{}]", vec![item; 101].join(","));
    for i in 1..=2 {
        s.prepare(
            Prepared::ok()
                .header("Content-Type", "application/json")
                .body(&json),
        );
        let entity = tokio::time::timeout(
            Duration::from_secs(3),
            client
                .get()
                .uri("/json", &[])
                .accept(&[MediaType::application_json()])
                .retrieve()
                .to_bodiless_entity(),
        )
        .await
        .expect("second request does not hang")
        .unwrap();
        assert_eq!(entity.get_status_code(), HttpStatus::OK);
        assert_eq!(
            entity.get_headers().get_content_type(),
            Some(MediaType::application_json())
        );
        assert_eq!(entity.get_headers().get_content_length(), 2627);
        assert!(entity.get_body().is_none());
        assert_eq!(s.recorded.lock().unwrap().len(), i);
    }
    let r = s.take_request();
    assert_eq!(r.target, "/json");
    assert_eq!(accept_of(&r), Some("application/json"));
}
