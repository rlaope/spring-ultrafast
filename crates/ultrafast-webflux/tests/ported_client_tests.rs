#![allow(non_snake_case)]
//! Ports of Spring's `DefaultClientRequestBuilderTests`, `DefaultClientResponseBuilderTests`,
//! `DefaultClientResponseTests` and `DefaultWebClientTests` (spring-webflux,
//! `org.springframework.web.reactive.function.client`).
//!
//! `DefaultWebClientTests` mocks the `ExchangeFunction`; here a filter that records the request
//! and answers without calling `next` plays that part.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use ultrafast_webflux::web::{HttpHeaders, HttpMethod, HttpStatus, HttpStatusCode, MediaType};
use ultrafast_webflux::{
    ClientRequest, ClientResponse, ExchangeFilterFunction, ExchangeFunction, HandlerError,
    ResponseCookie, WebClient, WebClientResponseException, collect_body,
};

const DEFAULT_URL: &str = "https://example.com";

// ------------------------------------------------------ DefaultClientRequestBuilderTests

#[test]
fn default_client_request_builder_tests__from() {
    let other = ClientRequest::create(HttpMethod::GET, DEFAULT_URL)
        .header("foo", "bar")
        .cookie("baz", "qux")
        .attribute("attributeKey", "attributeValue")
        .attribute("anotherAttributeKey", "anotherAttributeValue")
        .build();
    let result = ClientRequest::from(&other)
        .headers(|h| h.set("foo", "baar"))
        .build();
    assert_eq!(result.url(), DEFAULT_URL);
    assert_eq!(result.method(), &HttpMethod::GET);
    assert_eq!(result.headers().size(), 1);
    assert_eq!(result.headers().get_first("foo"), Some("baar"));
    assert_eq!(result.cookies().len(), 1);
    assert_eq!(
        result.attributes().get("attributeKey").map(String::as_str),
        Some("attributeValue")
    );
    assert_eq!(
        result
            .attributes()
            .get("anotherAttributeKey")
            .map(String::as_str),
        Some("anotherAttributeValue")
    );
    // The source request is unchanged.
    assert_eq!(other.headers().get_first("foo"), Some("bar"));
}

#[test]
fn default_client_request_builder_tests__from_copies_body() {
    let other = ClientRequest::create(HttpMethod::POST, DEFAULT_URL)
        .body("foo")
        .build();
    let result = ClientRequest::from(&other).build();
    assert_eq!(&result.body()[..], b"foo");
}

#[test]
fn default_client_request_builder_tests__cookie() {
    let result = ClientRequest::create(HttpMethod::GET, DEFAULT_URL)
        .cookie("foo", "bar")
        .build();
    let first = result
        .cookies()
        .iter()
        .find(|(k, _)| k == "foo")
        .map(|(_, v)| v.as_str());
    assert_eq!(first, Some("bar"));
}

#[test]
fn default_client_request_builder_tests__body_inserter() {
    let result = ClientRequest::create(HttpMethod::POST, DEFAULT_URL)
        .body("foo")
        .build();
    assert!(!result.body().is_empty());
    assert_eq!(&result.body()[..], b"foo");
}

// ----------------------------------------------------- DefaultClientResponseBuilderTests

#[tokio::test]
async fn default_client_response_builder_tests__normal() {
    let response = ClientResponse::create(HttpStatus::BAD_GATEWAY)
        .header("foo", "bar")
        .header("Set-Cookie", "baz=qux")
        .body("baz")
        .build();
    assert_eq!(response.status_code(), HttpStatus::BAD_GATEWAY);
    assert_eq!(response.headers().get_first("foo"), Some("bar"));
    let cookies = response.cookies();
    let baz = cookies.get("baz").and_then(|v| v.first()).expect("qux");
    assert_eq!(baz.value(), "qux");
    let items: Vec<String> = response
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(items, vec!["baz".to_string()]);
}

// ------------------------------------------------------------ DefaultClientResponseTests

fn text_plain_response(status: impl Into<HttpStatusCode>) -> ClientResponse {
    ClientResponse::create(status)
        .header(HttpHeaders::CONTENT_TYPE, "text/plain")
        .body("foo")
        .build()
}

#[test]
fn default_client_response_tests__status_code() {
    let response = ClientResponse::create(HttpStatus::CONTINUE).build();
    assert_eq!(response.status_code(), HttpStatus::CONTINUE);
}

#[test]
fn default_client_response_tests__header() {
    let response = ClientResponse::create(HttpStatus::OK)
        .header("Content-Length", "42")
        .header("Content-Type", "text/plain")
        .header("Host", "localhost:80")
        .header("Range", "bytes=0-42")
        .build();
    let headers = response.headers();
    assert_eq!(headers.get_content_length(), 42);
    assert_eq!(headers.get_content_type(), Some(MediaType::text_plain()));
    let mut expected = HttpHeaders::new();
    expected.add("Content-Length", "42");
    expected.add("Content-Type", "text/plain");
    expected.add("Host", "localhost:80");
    expected.add("Range", "bytes=0-42");
    assert_eq!(headers, &expected);
}

#[test]
fn default_client_response_tests__cookies() {
    let cookie = ResponseCookie::from("foo", "bar").build();
    let response = ClientResponse::create(HttpStatus::OK)
        .header("Set-Cookie", &cookie.to_string())
        .build();
    let cookies = response.cookies();
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies.get("foo"), Some(&vec![cookie]));
}

#[tokio::test]
async fn default_client_response_tests__body() {
    let response = text_plain_response(HttpStatus::OK);
    let bytes = collect_body(response.into_body()).await.unwrap();
    assert_eq!(String::from_utf8(bytes.to_vec()).unwrap(), "foo");
}

#[tokio::test]
async fn default_client_response_tests__body_to_mono() {
    let response = text_plain_response(HttpStatus::OK);
    let result = response.body_to_mono::<String>().await.unwrap();
    assert_eq!(result.as_deref(), Some("foo"));
}

#[tokio::test]
async fn default_client_response_tests__body_to_flux() {
    let response = text_plain_response(HttpStatus::OK);
    let result: Vec<String> = response
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(result, vec!["foo".to_string()]);
}

#[tokio::test]
async fn default_client_response_tests__to_entity() {
    let response = text_plain_response(HttpStatus::OK);
    let result = response.to_entity::<String>().await.unwrap();
    assert_eq!(result.get_body().map(String::as_str), Some("foo"));
    assert_eq!(result.get_status_code(), HttpStatus::OK);
    assert_eq!(
        result.get_headers().get_content_type(),
        Some(MediaType::text_plain())
    );
}

#[tokio::test]
async fn default_client_response_tests__to_entity_with_unknown_status_code() {
    let response = text_plain_response(HttpStatusCode(999));
    let result = response.to_entity::<String>().await.unwrap();
    assert_eq!(result.get_body().map(String::as_str), Some("foo"));
    assert_eq!(result.get_status_code().value(), 999);
    assert_eq!(
        result.get_headers().get_content_type(),
        Some(MediaType::text_plain())
    );
}

// ---------------------------------------------------------------- DefaultWebClientTests

/// The mocked `ExchangeFunction`: records every request and answers `response()`.
#[derive(Clone, Default)]
struct Recorder {
    requests: Arc<Mutex<Vec<ClientRequest>>>,
}

impl Recorder {
    fn filter(&self, status: HttpStatus) -> ExchangeFilterFunction {
        let requests = self.requests.clone();
        ExchangeFilterFunction::new(move |req: ClientRequest, _next: ExchangeFunction| {
            requests.lock().unwrap().push(req);
            async move { Ok(ClientResponse::create(status).build()) }
        })
    }
    /// Spring: `verifyAndGetRequest()`: exactly one exchange happened.
    fn verify_and_get_request(&self) -> ClientRequest {
        let mut v = self.requests.lock().unwrap();
        assert_eq!(v.len(), 1, "exactly one exchange");
        v.remove(0)
    }
    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

fn cookie_of<'a>(r: &'a ClientRequest, name: &str) -> Option<&'a str> {
    r.cookies()
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn default_web_client_tests__request_header_and_cookie() {
    let rec = Recorder::default();
    let client = WebClient::builder()
        .base_url("/base")
        .filter(rec.filter(HttpStatus::OK))
        .build();
    client
        .get()
        .uri("/path", &[])
        .accept(&[MediaType::application_json()])
        .cookie("id", "123")
        .retrieve()
        .body_to_mono::<()>()
        .await
        .unwrap();
    let request = rec.verify_and_get_request();
    assert_eq!(request.url(), "/base/path");
    assert_eq!(
        request.headers().get_first("Accept"),
        Some("application/json")
    );
    assert_eq!(cookie_of(&request, "id"), Some("123"));
}

#[tokio::test]
async fn default_web_client_tests__on_status_handlers_apply_for_to_entity_methods() {
    let rec = Recorder::default();
    let client = WebClient::builder()
        .base_url("/base")
        .filter(rec.filter(HttpStatus::BAD_REQUEST))
        .build();
    let err = client
        .get()
        .uri("/path", &[])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<WebClientResponseException>().is_some());
    let err = client
        .get()
        .uri("/path", &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<WebClientResponseException>().is_some());
}

#[tokio::test]
async fn default_web_client_tests__default_header_and_cookie() {
    let rec = Recorder::default();
    let client = WebClient::builder()
        .base_url("/base")
        .filter(rec.filter(HttpStatus::OK))
        .default_header("Accept", "application/json")
        .default_cookie("id", "123")
        .build();
    client
        .get()
        .uri("/path", &[])
        .retrieve()
        .body_to_mono::<()>()
        .await
        .unwrap();
    let request = rec.verify_and_get_request();
    assert_eq!(
        request.headers().get_first("Accept"),
        Some("application/json")
    );
    assert_eq!(cookie_of(&request, "id"), Some("123"));
}

#[tokio::test]
async fn default_web_client_tests__with_string_attribute() {
    let rec = Recorder::default();
    let seen: Arc<Mutex<Option<String>>> = Arc::default();
    let seen2 = seen.clone();
    let observe = ExchangeFilterFunction::new(move |req: ClientRequest, next: ExchangeFunction| {
        *seen2.lock().unwrap() = req.attributes().get("foo").cloned();
        next(req)
    });
    let client = WebClient::builder()
        .base_url("/base")
        .filter(observe)
        .filter(rec.filter(HttpStatus::OK))
        .build();
    client
        .get()
        .uri("/path", &[])
        .attribute("foo", "bar")
        .retrieve()
        .body_to_mono::<()>()
        .await
        .unwrap();
    assert_eq!(seen.lock().unwrap().as_deref(), Some("bar"));
    let request = rec.verify_and_get_request();
    assert_eq!(
        request.attributes().get("foo").map(String::as_str),
        Some("bar")
    );
}

#[tokio::test]
async fn default_web_client_tests__should_apply_filters_at_subscription() {
    let rec = Recorder::default();
    let add_header = ExchangeFilterFunction::new(|req: ClientRequest, next: ExchangeFunction| {
        next(ClientRequest::from(&req).header("Custom", "value").build())
    });
    let client = WebClient::builder()
        .base_url("/base")
        .filter(add_header)
        .filter(rec.filter(HttpStatus::OK))
        .build();
    let result = client
        .get()
        .uri("/path", &[])
        .retrieve()
        .body_to_mono::<()>();
    // Nothing is exchanged before the result is awaited (Spring: subscribed).
    assert_eq!(rec.count(), 0);
    result.await.unwrap();
    let request = rec.verify_and_get_request();
    assert_eq!(request.headers().get_first("Custom"), Some("value"));
}

#[derive(Debug)]
struct IllegalState(&'static str);

impl std::fmt::Display for IllegalState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for IllegalState {}

#[tokio::test]
async fn default_web_client_tests__on_status_handlers_order_is_preserved() {
    let rec = Recorder::default();
    let client = WebClient::builder()
        .base_url("/base")
        .filter(rec.filter(HttpStatus::BAD_REQUEST))
        .build();
    let err = client
        .get()
        .uri("/path", &[])
        .retrieve()
        .on_status(
            |s| s.is_4xx_client_error(),
            |_| async { Some(Box::new(IllegalState("1")) as HandlerError) },
        )
        .on_status(
            |s| s.is_4xx_client_error(),
            |_| async { Some(Box::new(IllegalState("2")) as HandlerError) },
        )
        .body_to_mono::<()>()
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "1");
}

#[tokio::test]
async fn default_web_client_tests__on_status_handlers_default_handler_is_last() {
    let rec = Recorder::default();
    let client = WebClient::builder()
        .base_url("/base")
        .filter(rec.filter(HttpStatus::BAD_REQUEST))
        .build();
    let calls1 = Arc::new(AtomicUsize::new(0));
    let calls2 = Arc::new(AtomicUsize::new(0));
    let (c1, c2) = (calls1.clone(), calls2.clone());
    let err = client
        .get()
        .uri("/path", &[])
        .retrieve()
        .on_status(
            move |s| {
                assert_eq!(s, HttpStatus::BAD_REQUEST);
                c1.fetch_add(1, Ordering::SeqCst);
                false
            },
            |_| async { Some(Box::new(IllegalState("1")) as HandlerError) },
        )
        .on_status(
            move |s| {
                assert_eq!(s, HttpStatus::BAD_REQUEST);
                c2.fetch_add(1, Ordering::SeqCst);
                false
            },
            |_| async { Some(Box::new(IllegalState("2")) as HandlerError) },
        )
        .body_to_mono::<()>()
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<WebClientResponseException>().is_some());
    assert_eq!(calls1.load(Ordering::SeqCst), 1);
    assert_eq!(calls2.load(Ordering::SeqCst), 1);
}
