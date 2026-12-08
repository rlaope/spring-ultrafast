//! Port of Spring's `org.springframework.web.client.RestTemplateIntegrationTests` scenarios that
//! ultrafast's `RestClient` (its only HTTP client; there is no `RestTemplate`) can express. The
//! `AbstractMockWebServerTests` dispatcher is reproduced by a tokio server that answers by
//! request target and records what it saw. Spring runs each test once per request factory;
//! ultrafast has one transport.
#![allow(non_snake_case)]

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use ultrafast_web::{HttpStatus, MediaType, RestClient, RestClientError};

const HELLO_WORLD: &str = "H\u{00e9}llo W\u{00f6}rld";

#[derive(Debug, Clone)]
struct Recorded {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Recorded {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Spring: `AbstractMockWebServerTests.TestDispatcher`.
fn dispatch(req: &Recorded, base_url: &str) -> (u16, Vec<(String, String)>, String) {
    let text = "text/plain;charset=UTF-8".to_string();
    let h = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<Vec<_>>()
    };
    match req.target.as_str() {
        "/get" => (200, h(&[("Content-Type", &text)]), HELLO_WORLD.into()),
        "/get/nothing" => (200, h(&[("Content-Type", &text)]), String::new()),
        "/post" => {
            assert!(req.header("Content-Type").is_some(), "No content-type");
            assert_eq!(req.body, HELLO_WORLD, "Invalid request body");
            let location = format!("{base_url}/post/1");
            (
                201,
                h(&[("Location", &location), ("Content-Type", &text)]),
                HELLO_WORLD.into(),
            )
        }
        "/jsonpost" => {
            let location = format!("{base_url}/jsonpost/1");
            (
                201,
                h(&[
                    ("Location", &location),
                    ("Content-Type", "application/json; charset=utf-8"),
                ]),
                req.body.clone(),
            )
        }
        "/status/nocontent" => (204, vec![], String::new()),
        "/status/notmodified" => (304, vec![], String::new()),
        "/status/notfound" => (404, vec![], String::new()),
        "/status/badrequest" => (400, vec![], String::new()),
        "/status/server" => (500, vec![], String::new()),
        "/delete" => (200, vec![], String::new()),
        "/patch" => {
            assert_eq!(req.method, "PATCH");
            assert!(req.header("Content-Type").is_some(), "No content-type");
            assert_eq!(req.body, HELLO_WORLD, "Invalid request body");
            (201, h(&[("Content-Type", &text)]), HELLO_WORLD.into())
        }
        "/put" => {
            assert!(req.header("Content-Type").is_some(), "No content-type");
            assert_eq!(req.body, HELLO_WORLD, "Invalid request body");
            (202, vec![], String::new())
        }
        t if t.contains("/uri/") => (200, h(&[("Content-Type", "text/plain")]), t.to_string()),
        _ => (404, vec![], String::new()),
    }
}

struct MockWebServer {
    base_url: String,
    port: u16,
    requests: Arc<Mutex<Vec<Recorded>>>,
}

impl MockWebServer {
    async fn start() -> MockWebServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base_url = format!("http://localhost:{port}");
        let requests: Arc<Mutex<Vec<Recorded>>> = Arc::default();
        let (recorded, base) = (requests.clone(), base_url.clone());
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                let (recorded, base) = (recorded.clone(), base.clone());
                tokio::spawn(async move {
                    let req = read_request(&mut sock).await;
                    let (status, headers, body) = dispatch(&req, &base);
                    recorded.lock().unwrap().push(req);
                    let mut resp = format!("HTTP/1.1 {status} X\r\n");
                    for (k, v) in headers {
                        resp.push_str(&format!("{k}: {v}\r\n"));
                    }
                    if status != 204 && status != 304 {
                        resp.push_str(&format!("Content-Length: {}\r\n", body.len()));
                    }
                    resp.push_str("Connection: close\r\n\r\n");
                    resp.push_str(&body);
                    sock.write_all(resp.as_bytes()).await.unwrap();
                    sock.shutdown().await.ok();
                });
            }
        });
        MockWebServer {
            base_url,
            port,
            requests,
        }
    }

    fn client(&self) -> RestClient {
        RestClient::create()
    }

    fn last_request(&self) -> Recorded {
        self.requests.lock().unwrap().last().cloned().unwrap()
    }
}

async fn read_request(sock: &mut tokio::net::TcpStream) -> Recorded {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = sock.read(&mut chunk).await.unwrap();
        assert!(n > 0, "connection closed before the request head");
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8(buf[..head_end].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap().split(' ');
    let method = first.next().unwrap().to_string();
    let target = first.next().unwrap().to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .map(|(_, v)| v.parse().unwrap())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = sock.read(&mut chunk).await.unwrap();
        body.extend_from_slice(&chunk[..n]);
    }
    Recorded {
        method,
        target,
        headers,
        body: String::from_utf8(body).unwrap(),
    }
}

fn text_content_type() -> MediaType {
    MediaType::with_charset("text", "plain", "UTF-8").unwrap()
}

#[tokio::test]
async fn rest_template_integration_tests__get_string() {
    let server = MockWebServer::start().await;
    let s: String = server
        .client()
        .get()
        .uri(&format!("{}/{{method}}", server.base_url), &["get"])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(s, HELLO_WORLD, "Invalid content");
}

#[tokio::test]
async fn rest_template_integration_tests__get_entity() {
    let server = MockWebServer::start().await;
    let entity = server
        .client()
        .get()
        .uri(&format!("{}/{{method}}", server.base_url), &["get"])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(entity.get_body().map(String::as_str), Some(HELLO_WORLD));
    assert!(!entity.get_headers().is_empty(), "No headers");
    assert_eq!(
        entity.get_headers().get_content_type(),
        Some(text_content_type())
    );
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
}

#[tokio::test]
async fn rest_template_integration_tests__get_no_content() {
    let server = MockWebServer::start().await;
    let entity = server
        .client()
        .get()
        .uri(&format!("{}/status/nocontent", server.base_url), &[])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::NO_CONTENT);
    assert!(entity.get_body().is_none(), "Invalid content");
}

#[tokio::test]
async fn rest_template_integration_tests__get_not_modified() {
    let server = MockWebServer::start().await;
    let entity = server
        .client()
        .get()
        .uri(&format!("{}/status/notmodified", server.base_url), &[])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::NOT_MODIFIED);
    assert!(entity.get_body().is_none(), "Invalid content");
}

async fn expect_error(path: &str, status: u16) {
    let server = MockWebServer::start().await;
    let err = server
        .client()
        .get()
        .uri(&format!("{}{path}", server.base_url), &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap_err();
    match err {
        RestClientError::Response {
            status: s, body, ..
        } => {
            assert_eq!(s, status);
            assert!(body.is_empty());
        }
        other => panic!("expected a response error, got {other:?}"),
    }
}

#[tokio::test]
async fn rest_template_integration_tests__not_found() {
    expect_error("/status/notfound", 404).await;
}

#[tokio::test]
async fn rest_template_integration_tests__bad_request() {
    expect_error("/status/badrequest", 400).await;
}

#[tokio::test]
async fn rest_template_integration_tests__server_error() {
    expect_error("/status/server", 500).await;
}

#[tokio::test]
async fn rest_template_integration_tests__uri() {
    let server = MockWebServer::start().await;
    let get = |template: &'static str, value: &'static str| {
        let client = server.client();
        let url = format!("{}{template}", server.base_url);
        async move {
            client
                .get()
                .uri(&url, &[value])
                .retrieve()
                .body::<String>()
                .await
                .unwrap()
        }
    };
    assert_eq!(
        get("/uri/{query}", "Z\u{00fc}rich").await,
        "/uri/Z%C3%BCrich"
    );
    assert_eq!(
        get("/uri/query={query}", "T\u{014d}ky\u{014d}").await,
        "/uri/query=T%C5%8Dky%C5%8D"
    );
}

#[tokio::test]
async fn rest_template_integration_tests__exchange_get() {
    let server = MockWebServer::start().await;
    let response = server
        .client()
        .get()
        .uri(&format!("{}/{{method}}", server.base_url), &["get"])
        .header("MyHeader", "MyValue")
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(response.get_body().map(String::as_str), Some(HELLO_WORLD));
    assert_eq!(server.last_request().header("MyHeader"), Some("MyValue"));
}

#[derive(Serialize)]
struct MySampleBean {
    with1: String,
    with2: String,
    without: String,
}

#[tokio::test]
async fn rest_template_integration_tests__json_post_for_object() {
    let server = MockWebServer::start().await;
    let bean = MySampleBean {
        with1: "with".into(),
        with2: "with".into(),
        without: "without".into(),
    };
    let s: String = server
        .client()
        .post()
        .uri(&format!("{}/jsonpost", server.base_url), &[])
        .content_type(&MediaType::with_charset("application", "json", "UTF-8").unwrap())
        .body(&bean)
        .retrieve()
        .body()
        .await
        .unwrap();
    assert!(s.contains("\"with1\":\"with\""), "{s}");
    assert!(s.contains("\"with2\":\"with\""), "{s}");
    assert!(s.contains("\"without\":\"without\""), "{s}");
}

#[tokio::test]
async fn rest_template_integration_tests__server_port() {
    let server = MockWebServer::start().await;
    let port = server.port.to_string();
    let s: String = server
        .client()
        .get()
        .uri("http://localhost:{port}/get", &[&port])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(s, HELLO_WORLD, "Invalid content");
}
