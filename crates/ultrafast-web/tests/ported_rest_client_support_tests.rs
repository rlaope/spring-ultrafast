//! Ports of Spring's `DefaultRestClientTests` (`requiredBody` = ultrafast's `ResponseSpec::body`,
//! which fails on an empty body), `FormHttpMessageReaderTests` / `FormHttpMessageWriterTests`
//! (the reactive form codecs → ultrafast's `FormCodec`) and
//! `RestClientResponseExceptionTests#caseInsensitiveHeaders` (response headers carried by the
//! client error → `RestClientError::Response::headers`).
#![allow(non_snake_case)]

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use ultrafast_web::codec::read_value;
use ultrafast_web::{
    BodyKind, FormCodec, HttpHeaders, HttpMessageCodec, MediaType, RestClient, RestClientError,
};

/// One-shot server: replies with `status`, `headers` and `body` to the first request.
async fn serve_once(status: u16, headers: &[(&str, &str)], body: &str) -> String {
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
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = sock.read(&mut chunk).await.unwrap();
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        sock.write_all(resp.as_bytes()).await.unwrap();
        sock.shutdown().await.ok();
    });
    format!("http://{addr}")
}

const BODY: &str = "Hello World";

#[tokio::test]
async fn default_rest_client_tests__required_body_with_class() {
    let url = serve_once(200, &[("Content-Type", "text/plain")], BODY).await;
    let result: String = RestClient::create()
        .get()
        .uri(&url, &[])
        .retrieve()
        .body()
        .await
        .unwrap();
    assert_eq!(result, BODY);
}

#[tokio::test]
async fn default_rest_client_tests__required_body_with_class_and_null_body() {
    let url = serve_once(200, &[], "").await;
    let r = RestClient::create()
        .get()
        .uri(&url, &[])
        .retrieve()
        .body::<String>()
        .await;
    assert!(matches!(r, Err(RestClientError::Client(_))), "{r:?}");
}

#[tokio::test]
async fn default_rest_client_tests__required_body_with_parameterized_type_reference() {
    let url = serve_once(200, &[("Content-Type", "text/plain")], BODY).await;
    let result = RestClient::create()
        .get()
        .uri(&url, &[])
        .retrieve()
        .body::<String>()
        .await
        .unwrap();
    assert_eq!(result, BODY);
}

#[tokio::test]
async fn default_rest_client_tests__required_body_with_parameterized_type_reference_and_null_body()
{
    let url = serve_once(200, &[], "").await;
    let r = RestClient::create()
        .get()
        .uri(&url, &[])
        .retrieve()
        .body::<String>()
        .await;
    assert!(matches!(r, Err(RestClientError::Client(_))), "{r:?}");
}

#[test]
fn rest_client_response_exception_tests__case_insensitive_headers() {
    let mut headers = HttpHeaders::new();
    headers.set("foo", "bar");
    let ex = RestClientError::Response {
        status: 200,
        reason: "statusText".into(),
        headers,
        body: String::new(),
    };
    match ex {
        RestClientError::Response {
            headers: response_headers,
            ..
        } => {
            assert_eq!(response_headers.size(), 1);
            assert_eq!(response_headers.get_first("FOO"), Some("bar"));
        }
        other => panic!("expected a response error, got {other:?}"),
    }
}

#[test]
fn form_http_message_reader_tests__can_read() {
    let form = MediaType::application_form_urlencoded();
    assert!(FormCodec.can_read(BodyKind::Object, Some(&form)));
    assert!(!FormCodec.can_read(
        BodyKind::Object,
        Some(&MediaType::new("multipart", "form-data").unwrap())
    ));
}

#[test]
fn form_http_message_writer_tests__can_write() {
    // Spring's reactive writer rejects `multipart/form-data` for a `MultiValueMap<String, String>`.
    assert!(!FormCodec.can_write(
        BodyKind::Object,
        Some(&MediaType::new("multipart", "form-data").unwrap())
    ));
}

#[test]
fn form_http_message_reader_tests__read_form_error() {
    // Spring feeds a body stream that fails after `name=value`; the blocking analogue is a body
    // that is not valid UTF-8 after `name=value`, which must surface as an error, not a result.
    let mut body = b"name=value&x=".to_vec();
    body.push(0xff);
    let r: Result<Vec<(String, String)>, _> = read_value(
        &FormCodec,
        &body,
        Some(&MediaType::application_form_urlencoded()),
    );
    assert!(r.is_err(), "{r:?}");
}
