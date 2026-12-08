//! Port of Spring's `org.springframework.web.client.RestClientIntegrationTests` against
//! ultrafast's async `RestClient` (reqwest). Spring runs each test once per
//! `ClientHttpRequestFactory`; ultrafast has one transport, so each test runs once. Spring's
//! `MockWebServer` is replaced by a one-shot tokio server below that records the request and
//! replies with a canned response.
#![allow(non_snake_case)]

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use ultrafast_web::{HttpStatus, MediaType, RestClient, RestClientError};

/// The request the mock server received.
#[derive(Debug)]
struct RecordedRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RecordedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn body_utf8(&self) -> String {
        String::from_utf8(self.body.clone()).unwrap()
    }
}

struct MockServer {
    base_url: String,
    handle: JoinHandle<RecordedRequest>,
}

impl MockServer {
    /// Serves exactly one request with `status`, `content_type` and `body`.
    async fn start(status: u16, content_type: Option<&str>, body: &str) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut response = format!("HTTP/1.1 {status} {}\r\n", reason(status));
        if let Some(ct) = content_type {
            response.push_str(&format!("Content-Type: {ct}\r\n"));
        }
        response.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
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
            let mut request_line = lines.next().unwrap().split(' ');
            let method = request_line.next().unwrap().to_string();
            let target = request_line.next().unwrap().to_string();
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
            sock.write_all(response.as_bytes()).await.unwrap();
            sock.shutdown().await.ok();
            RecordedRequest {
                method,
                target,
                headers,
                body,
            }
        });
        MockServer {
            base_url: format!("http://{addr}"),
            handle,
        }
    }

    fn client(&self) -> RestClient {
        RestClient::builder().base_url(&self.base_url).build()
    }

    /// Spring: `expectRequestCount(1)` + `expectRequest(...)`: the one request served.
    async fn take_request(self) -> RecordedRequest {
        self.handle.await.unwrap()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        404 => "Not Found",
        500 => "Server Error",
        555 => "Server Error",
        _ => "Unknown",
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Pojo {
    foo: String,
    bar: String,
}

impl Pojo {
    fn new(foo_value: &str, bar_value: &str) -> Pojo {
        Pojo {
            foo: foo_value.into(),
            bar: bar_value.into(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValueContainer<T> {
    container_value: T,
}

fn json() -> MediaType {
    MediaType::application_json()
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve() {
    let server = MockServer::start(200, Some("text/plain"), "Hello Spring!").await;
    let result: String = server
        .client()
        .get()
        .uri("/greeting", &[])
        .header("X-Test-Header", "testvalue")
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result, "Hello Spring!");
    let request = server.take_request().await;
    assert_eq!(request.header("X-Test-Header"), Some("testvalue"));
    assert_eq!(request.target, "/greeting");
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json() {
    let server = MockServer::start(
        200,
        Some("application/json"),
        "{\"bar\":\"barbar\",\"foo\":\"foofoo\"}",
    )
    .await;
    let result: Pojo = server
        .client()
        .get()
        .uri("/pojo", &[])
        .accept(&[json()])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result.foo, "foofoo");
    assert_eq!(result.bar, "barbar");
    let request = server.take_request().await;
    assert_eq!(request.target, "/pojo");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_with_parameterized_type_reference() {
    let content = "{\"containerValue\":{\"bar\":\"barbar\",\"foo\":\"foofoo\"}}";
    let server = MockServer::start(200, Some("application/json"), content).await;
    let result: ValueContainer<Pojo> = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .body()
        .await
        .unwrap();
    let pojo = result.container_value;
    assert_eq!(pojo.foo, "foofoo");
    assert_eq!(pojo.bar, "barbar");
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_with_list_parameterized_type_reference() {
    let content = "{\"containerValue\":[{\"bar\":\"barbar\",\"foo\":\"foofoo\"}]}";
    let server = MockServer::start(200, Some("application/json"), content).await;
    let result: ValueContainer<Vec<Pojo>> = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result.container_value, vec![Pojo::new("foofoo", "barbar")]);
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_as_response_entity() {
    let content = "{\"bar\":\"barbar\",\"foo\":\"foofoo\"}";
    let server = MockServer::start(200, Some("application/json"), content).await;
    let result = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(result.get_status_code(), HttpStatus::OK);
    assert_eq!(result.get_headers().get_content_type(), Some(json()));
    assert_eq!(result.get_headers().get_content_length(), 31);
    assert_eq!(result.get_body().map(String::as_str), Some(content));
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_as_bodiless_entity() {
    let server = MockServer::start(
        200,
        Some("application/json"),
        "{\"bar\":\"barbar\",\"foo\":\"foofoo\"}",
    )
    .await;
    let result = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(result.get_status_code(), HttpStatus::OK);
    assert_eq!(result.get_headers().get_content_type(), Some(json()));
    assert_eq!(result.get_headers().get_content_length(), 31);
    assert!(result.get_body().is_none());
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_array() {
    let server = MockServer::start(
        200,
        Some("application/json"),
        "[{\"bar\":\"bar1\",\"foo\":\"foo1\"},{\"bar\":\"bar2\",\"foo\":\"foo2\"}]",
    )
    .await;
    let result: Vec<Pojo> = server
        .client()
        .get()
        .uri("/pojos", &[])
        .accept(&[json()])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0], Pojo::new("foo1", "bar1"));
    assert_eq!(result[1], Pojo::new("foo2", "bar2"));
    let request = server.take_request().await;
    assert_eq!(request.target, "/pojos");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_array_as_response_entity_list() {
    let content = "[{\"bar\":\"bar1\",\"foo\":\"foo1\"}, {\"bar\":\"bar2\",\"foo\":\"foo2\"}]";
    let server = MockServer::start(200, Some("application/json"), content).await;
    let result = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .to_entity::<Vec<Pojo>>()
        .await
        .unwrap();
    assert_eq!(result.get_status_code(), HttpStatus::OK);
    assert_eq!(result.get_headers().get_content_type(), Some(json()));
    assert_eq!(result.get_headers().get_content_length(), 58);
    let body = result.get_body().unwrap();
    assert_eq!(body.len(), 2);
    assert_eq!(body[0], Pojo::new("foo1", "bar1"));
    assert_eq!(body[1], Pojo::new("foo2", "bar2"));
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve_json_as_serialized_text() {
    let content = "{\"bar\":\"barbar\",\"foo\":\"foofoo\"}";
    let server = MockServer::start(200, Some("application/json"), content).await;
    let result: String = server
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[json()])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result, content);
    let request = server.take_request().await;
    assert_eq!(request.target, "/json");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve404() {
    let server = MockServer::start(404, Some("text/plain"), "").await;
    let err = server
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body::<String>()
        .await
        .unwrap_err();
    assert!(
        matches!(err, RestClientError::Response { status: 404, .. }),
        "{err:?}"
    );
    let request = server.take_request().await;
    assert_eq!(request.target, "/greeting");
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve404_with_body() {
    let server = MockServer::start(404, Some("text/plain"), "Not Found").await;
    let err = server
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body::<String>()
        .await
        .unwrap_err();
    assert!(
        matches!(err, RestClientError::Response { status: 404, .. }),
        "{err:?}"
    );
    let request = server.take_request().await;
    assert_eq!(request.target, "/greeting");
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve500() {
    let error_message = "Internal Server error";
    let server = MockServer::start(500, Some("text/plain"), error_message).await;
    let path = "/greeting";
    let err = server
        .client()
        .get()
        .uri(path, &[])
        .retrieve()
        .body::<String>()
        .await
        .unwrap_err();
    match err {
        RestClientError::Response {
            status,
            headers,
            body,
            ..
        } => {
            assert_eq!(status, HttpStatus::INTERNAL_SERVER_ERROR.value());
            assert_eq!(headers.get_content_type(), Some(MediaType::text_plain()));
            assert_eq!(body, error_message);
        }
        other => panic!("expected a response error, got {other:?}"),
    }
    let request = server.take_request().await;
    assert_eq!(request.target, path);
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve500_as_entity() {
    let server = MockServer::start(500, Some("text/plain"), "Internal Server error").await;
    let err = server
        .client()
        .get()
        .uri("/", &[])
        .accept(&[json()])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap_err();
    assert!(
        matches!(err, RestClientError::Response { status: 500, .. }),
        "{err:?}"
    );
    let request = server.take_request().await;
    assert_eq!(request.target, "/");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__retrieve500_as_bodiless_entity() {
    let server = MockServer::start(500, Some("text/plain"), "Internal Server error").await;
    let err = server
        .client()
        .get()
        .uri("/", &[])
        .accept(&[json()])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap_err();
    assert!(
        matches!(err, RestClientError::Response { status: 500, .. }),
        "{err:?}"
    );
    let request = server.take_request().await;
    assert_eq!(request.target, "/");
    assert_eq!(request.header("Accept"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__post_pojo_as_json() {
    let server = MockServer::start(
        200,
        Some("application/json"),
        "{\"bar\":\"BARBAR\",\"foo\":\"FOOFOO\"}",
    )
    .await;
    let result: Pojo = server
        .client()
        .post()
        .uri("/pojo/capitalize", &[])
        .accept(&[json()])
        .content_type(&json())
        .body(&Pojo::new("foofoo", "barbar"))
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result.foo, "FOOFOO");
    assert_eq!(result.bar, "BARBAR");
    let request = server.take_request().await;
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/pojo/capitalize");
    assert_eq!(
        request.body_utf8(),
        "{\"foo\":\"foofoo\",\"bar\":\"barbar\"}"
    );
    assert_eq!(request.header("Accept"), Some("application/json"));
    assert_eq!(request.header("Content-Type"), Some("application/json"));
}

#[tokio::test]
async fn rest_client_integration_tests__default_headers() {
    let server = MockServer::start(200, Some("text/plain"), "Hello Spring!").await;
    let headers_client = RestClient::builder()
        .base_url(&server.base_url)
        .default_header("foo", "bar")
        .build();
    let result: String = headers_client
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result, "Hello Spring!");
    let request = server.take_request().await;
    assert_eq!(request.header("foo"), Some("bar"));
}
