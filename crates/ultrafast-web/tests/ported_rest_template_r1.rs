//! R1 ports of `org.springframework.web.client.RestTemplateTests` against ultrafast's
//! `RestClient` (there is no `RestTemplate`). Spring mocks the request factory and inspects the
//! request it is handed; here a one-shot tokio server records the request line, headers and
//! body, and replies with a canned response.
//!
//! `RestClient::body` always encodes through the object codecs (JSON by default), so where
//! Spring posts `"Hello World"` as text the port posts it as JSON; the cases below assert only
//! what Spring asserts about the exchange (method, URI, headers, Location, status, body).
#![allow(non_snake_case)]

use std::collections::HashMap;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use ultrafast_web::{HttpMethod, HttpStatus, RestClient, RestClientError, UriComponentsBuilder};

/// What the server saw.
struct Seen {
    line: String,
    headers: HashMap<String, Vec<String>>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .and_then(|v| v.first())
            .map(String::as_str)
    }
    fn header_values(&self, name: &str) -> Vec<String> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }
}

/// Replies once with `status`, extra response headers and a body.
async fn serve_once(
    status: u16,
    headers: &[(&str, &str)],
    body: &str,
) -> (String, JoinHandle<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut resp = format!("HTTP/1.1 {status} X\r\n");
    for (k, v) in headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    let handle = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        let head_end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            let n = sock.read(&mut chunk).await.unwrap();
            assert!(n > 0, "connection closed before the request head");
            buf.extend_from_slice(&chunk[..n]);
        };
        let head = String::from_utf8(buf[..head_end].to_vec()).unwrap();
        let mut lines = head.split("\r\n");
        let line = lines.next().unwrap().to_string();
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for l in lines {
            let (k, v) = l.split_once(':').unwrap();
            map.entry(k.trim().to_ascii_lowercase())
                .or_default()
                .push(v.trim().to_string());
        }
        let len: usize = map
            .get("content-length")
            .and_then(|v| v.first())
            .map(|v| v.parse().unwrap())
            .unwrap_or(0);
        let mut body = buf[head_end + 4..].to_vec();
        while body.len() < len {
            let n = sock.read(&mut chunk).await.unwrap();
            assert!(n > 0, "connection closed before the request body");
            body.extend_from_slice(&chunk[..n]);
        }
        sock.write_all(resp.as_bytes()).await.unwrap();
        sock.shutdown().await.ok();
        Seen {
            line,
            headers: map,
            body,
        }
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn rest_template_tests__map_template_variables() {
    let (base, handle) = serve_once(200, &[], "").await;
    let vars = HashMap::from([("hotel", "42")]);
    let uri = UriComponentsBuilder::from_uri_string(&format!(
        "{base}/hotels/{{hotel}}/bookings/{{hotel}}"
    ))
    .unwrap()
    .build()
    .expand_map(&vars)
    .unwrap()
    .to_uri_string();
    let entity = RestClient::create()
        .get()
        .uri(&uri, &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(
        handle.await.unwrap().line,
        "GET /hotels/42/bookings/42 HTTP/1.1"
    );
}

#[tokio::test]
async fn rest_template_tests__error_handling() {
    let (base, handle) = serve_once(500, &[], "").await;
    let err = RestClient::create()
        .get()
        .uri(&base, &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .expect_err("500 is a server error");
    match err {
        RestClientError::Response { status, .. } => assert_eq!(status, 500),
        other => panic!("expected a response error, got {other}"),
    }
    assert!(handle.await.unwrap().line.starts_with("GET / "));
}

/// Spring's `DefaultUriBuilderFactory` encodes URI variables strictly, so `pics/logo.png`
/// becomes `pics%2Flogo.png`; `RestClient#uri` encodes positional variables the same way.
#[tokio::test]
async fn rest_template_tests__get_for_object_with_custom_uri_template_handler() {
    let (base, handle) = serve_once(200, &[], "").await;
    let entity = RestClient::create()
        .get()
        .uri(
            &format!("{base}/hotels/{{hotel}}/pic/{{publicpath}}/size/{{scale}}"),
            &["1", "pics/logo.png", "150x150"],
        )
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert!(!entity.has_body());
    assert_eq!(
        handle.await.unwrap().line,
        "GET /hotels/1/pic/pics%2Flogo.png/size/150x150 HTTP/1.1"
    );
}

#[tokio::test]
async fn rest_template_tests__head_for_headers() {
    let (base, handle) = serve_once(200, &[("X-Custom", "abc")], "").await;
    let entity = RestClient::create()
        .method(HttpMethod::HEAD)
        .uri(&base, &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_headers().get_first("X-Custom"), Some("abc"));
    assert!(handle.await.unwrap().line.starts_with("HEAD / "));
}

#[tokio::test]
async fn rest_template_tests__post_for_location() {
    let (base, handle) = serve_once(200, &[("Location", "https://example.com/hotels")], "").await;
    let entity = RestClient::create()
        .post()
        .uri(&base, &[])
        .body("Hello World")
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(
        entity.get_headers().get_location(),
        Some("https://example.com/hotels")
    );
    let seen = handle.await.unwrap();
    assert!(seen.line.starts_with("POST / "));
    assert_eq!(seen.body, b"\"Hello World\"");
}

#[tokio::test]
async fn rest_template_tests__post_for_location_entity_custom_header() {
    let (base, handle) = serve_once(200, &[("Location", "https://example.com/hotels")], "").await;
    let entity = RestClient::create()
        .post()
        .uri(&base, &[])
        .header("MyHeader", "MyValue")
        .body("Hello World")
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(
        entity.get_headers().get_location(),
        Some("https://example.com/hotels")
    );
    assert_eq!(handle.await.unwrap().header("MyHeader"), Some("MyValue"));
}

/// Spring: the response is `bar/baz` and no converter can read it into the requested type, so
/// the client raises `RestClientException`. Here the requested type is read by the JSON codec,
/// which does not read `bar/baz`.
#[tokio::test]
async fn rest_template_tests__get_unsupported_media_type() {
    let (base, handle) = serve_once(200, &[("Content-Type", "bar/baz")], "Foo").await;
    let err = RestClient::create()
        .get()
        .uri(&format!("{base}/{{p}}"), &["resource"])
        .retrieve()
        .to_entity::<serde_json::Value>()
        .await
        .expect_err("no codec reads bar/baz");
    assert!(matches!(err, RestClientError::Client(_)), "{err}");
    assert_eq!(handle.await.unwrap().line, "GET /resource HTTP/1.1");
}

#[tokio::test]
async fn rest_template_tests__post_for_location_no_location() {
    let (base, handle) = serve_once(200, &[], "").await;
    let entity = RestClient::create()
        .post()
        .uri(&base, &[])
        .body("Hello World")
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_headers().get_location(), None);
    handle.await.unwrap();
}

#[tokio::test]
async fn rest_template_tests__put() {
    let (base, handle) = serve_once(200, &[], "").await;
    RestClient::create()
        .put()
        .uri(&base, &[])
        .body("Hello World")
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    let seen = handle.await.unwrap();
    assert!(seen.line.starts_with("PUT / "));
    assert_eq!(seen.body, b"\"Hello World\"");
}

/// Spring: a PUT with no body to a server answering 500 still carries `Accept: */*`.
#[tokio::test]
async fn rest_template_tests__header_accept_all_on_put() {
    let (base, handle) = serve_once(500, &[], "internal server error").await;
    let err = RestClient::create()
        .put()
        .uri(&format!("{base}/internal/server/error"), &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .expect_err("500");
    assert!(matches!(err, RestClientError::Response { status: 500, .. }));
    let seen = handle.await.unwrap();
    assert_eq!(seen.line, "PUT /internal/server/error HTTP/1.1");
    assert_eq!(seen.header_values("Accept"), vec!["*/*".to_string()]);
}
