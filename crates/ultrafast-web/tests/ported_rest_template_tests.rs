//! Port of the transport-level cases of Spring's `org.springframework.web.client.RestTemplateTests`
//! against ultrafast's `RestClient` (there is no `RestTemplate`). Spring mocks the request
//! factory and verifies the URI and method it is asked for; here a one-shot tokio server records
//! the request line instead.
#![allow(non_snake_case)]

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use ultrafast_web::{HttpStatus, RestClient};

/// Replies once with `status` and an optional text body; yields the request line.
async fn serve_once(status: u16, body: &str) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut resp = format!("HTTP/1.1 {status} X\r\n");
    if !body.is_empty() {
        resp.push_str("Content-Type: text/plain\r\n");
    }
    resp.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    let handle = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = sock.read(&mut chunk).await.unwrap();
            assert!(n > 0, "connection closed before the request head");
            buf.extend_from_slice(&chunk[..n]);
        }
        sock.write_all(resp.as_bytes()).await.unwrap();
        sock.shutdown().await.ok();
        let head = String::from_utf8(buf).unwrap();
        head.split("\r\n").next().unwrap().to_string()
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn rest_template_tests__var_args_template_variables() {
    let (base, handle) = serve_once(200, "").await;
    let entity = RestClient::create()
        .get()
        .uri(
            &format!("{base}/hotels/{{hotel}}/bookings/{{booking}}"),
            &["42", "21"],
        )
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(handle.await.unwrap(), "GET /hotels/42/bookings/21 HTTP/1.1");
}

#[tokio::test]
async fn rest_template_tests__uri_template_with_trailing_slash() {
    let (base, handle) = serve_once(200, "").await;
    RestClient::create()
        .get()
        .uri(&format!("{base}/spring/"), &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(handle.await.unwrap(), "GET /spring/ HTTP/1.1");
}

#[tokio::test]
async fn rest_template_tests__delete() {
    let (base, handle) = serve_once(200, "").await;
    let entity = RestClient::create()
        .delete()
        .uri(&base, &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert!(handle.await.unwrap().starts_with("DELETE / "));
}

/// Spring: `IntrospectingClientHttpResponseTests#noMessageBodyWhenStatus` — a 204 or 304
/// response has no message body (EARLY_HINTS 103 is an interim response the HTTP client never
/// hands back as a final one).
#[tokio::test]
async fn introspecting_client_http_response_tests__no_message_body_when_status() {
    for status in [204, 304] {
        let (base, handle) = serve_once(status, "").await;
        let entity = RestClient::create()
            .get()
            .uri(&base, &[])
            .retrieve()
            .to_entity::<String>()
            .await
            .unwrap();
        assert_eq!(entity.get_status_code().value(), status);
        assert!(!entity.has_body(), "status {status}");
        handle.await.unwrap();
    }
}
