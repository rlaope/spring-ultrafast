#![allow(non_snake_case)]
//! Ports of Spring's `WebClientIntegrationTests` (against a local recording server, the role
//! of Spring's `MockWebServer`), `ExchangeFilterFunctionsTests` and
//! `WebClientResponseExceptionTests` (spring-webflux,
//! `org.springframework.web.reactive.function.client`).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpHeaders, HttpMethod, HttpStatus, HttpStatusCode, MediaType};
use ultrafast_webflux::{
    ClientRequest, ClientResponse, ExchangeFilterFunction, ExchangeFilterFunctions,
    ExchangeFunction, HandlerError, HandlerFunction, RouterFunction, ServerRequest, ServerResponse,
    WebClient, WebClientResponseException, to_http_handler,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Pojo {
    foo: String,
    bar: String,
}

impl Pojo {
    fn new(foo_value: &str, bar_value: &str) -> Self {
        Pojo {
            foo: foo_value.into(),
            bar: bar_value.into(),
        }
    }
}

#[derive(Debug)]
struct MyException(String);
impl std::fmt::Display for MyException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MyException {}

/// One recorded request. Spring: `RecordedRequest`.
#[derive(Clone, Debug)]
struct Recorded {
    method: HttpMethod,
    target: String,
    headers: HttpHeaders,
    body: String,
}

/// A prepared response. Spring: `MockResponse`.
#[derive(Clone, Default)]
struct Prepared {
    code: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Prepared {
    fn ok() -> Self {
        Prepared {
            code: 200,
            ..Default::default()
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

/// A local server that answers with prepared responses and records requests. Spring:
/// `MockWebServer` in `AbstractMockWebServerTests`.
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
    fn request_count(&self) -> usize {
        self.recorded.lock().unwrap().len()
    }
    fn take_request(&self) -> Recorded {
        self.recorded.lock().unwrap().remove(0)
    }
}

fn accept_of(r: &Recorded) -> Option<&str> {
    r.headers.get_first(HttpHeaders::ACCEPT)
}

// ------------------------------------------------------------ WebClientIntegrationTests

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .body("Hello Spring!"),
    );
    let result = s
        .client()
        .get()
        .uri("/greeting", &[])
        .cookie("testkey", "testvalue")
        .header("X-Test-Header", "testvalue")
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(result.as_deref(), Some("Hello Spring!"));
    assert_eq!(s.request_count(), 1);
    let r = s.take_request();
    assert_eq!(
        r.headers.get_first(HttpHeaders::COOKIE),
        Some("testkey=testvalue")
    );
    assert_eq!(r.headers.get_first("X-Test-Header"), Some("testvalue"));
    assert_eq!(accept_of(&r), Some("*/*"));
    assert_eq!(r.target, "/greeting");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_json() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(r#"{"bar":"barbar","foo":"foofoo"}"#),
    );
    let result = s
        .client()
        .get()
        .uri("/pojo", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .body_to_mono::<Pojo>()
        .await
        .unwrap();
    assert_eq!(result, Some(Pojo::new("foofoo", "barbar")));
    let r = s.take_request();
    assert_eq!(r.target, "/pojo");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_json_as_response_entity() {
    let s = MockWebServer::start();
    let content = r#"{"bar":"barbar","foo":"foofoo"}"#;
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(content),
    );
    let entity = s
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(
        entity.get_headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(entity.get_headers().get_content_length(), 31);
    assert_eq!(entity.get_body().map(String::as_str), Some(content));
    let r = s.take_request();
    assert_eq!(r.target, "/json");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_json_as_bodiless_entity() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(r#"{"bar":"barbar","foo":"foofoo"}"#),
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
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_json_array() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(r#"[{"bar":"bar1","foo":"foo1"},{"bar":"bar2","foo":"foo2"}]"#),
    );
    let result: Vec<Pojo> = s
        .client()
        .get()
        .uri("/pojos", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .body_to_flux::<Pojo>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(result[0].bar, "bar1");
    assert_eq!(result[1].bar, "bar2");
    assert_eq!(result.len(), 2);
    let r = s.take_request();
    assert_eq!(r.target, "/pojos");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_json_null() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body("null"),
    );
    let result = s
        .client()
        .get()
        .uri("/null", &[])
        .retrieve()
        .body_to_mono::<std::collections::HashMap<String, String>>()
        .await
        .unwrap();
    assert!(result.is_none());
}

fn as_wcre(e: &HandlerError) -> &WebClientResponseException {
    e.downcast_ref::<WebClientResponseException>()
        .expect("WebClientResponseException")
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve404() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(404)
            .header("Content-Type", "text/plain"),
    );
    let e = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    assert_eq!(as_wcre(&e).status_code(), HttpStatus::NOT_FOUND);
    let r = s.take_request();
    assert_eq!(accept_of(&r), Some("*/*"));
    assert_eq!(r.target, "/greeting");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve404_with_body() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(404)
            .header("Content-Type", "text/plain")
            .body("Not Found"),
    );
    let e = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    assert_eq!(as_wcre(&e).response_body_as_string(), "Not Found");
    assert_eq!(s.request_count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve500() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body("Internal Server error"),
    );
    let e = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    let ex = as_wcre(&e);
    assert_eq!(ex.status_code(), HttpStatus::INTERNAL_SERVER_ERROR);
    assert_eq!(
        ex.status_text(),
        HttpStatus::INTERNAL_SERVER_ERROR.reason_phrase()
    );
    assert_eq!(
        ex.headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(ex.response_body_as_string(), "Internal Server error");
    let (method, url) = ex.request().unwrap();
    assert_eq!(method, &HttpMethod::GET);
    assert_eq!(url, format!("{}/greeting", s.base));
    let r = s.take_request();
    assert_eq!(accept_of(&r), Some("*/*"));
    assert_eq!(r.target, "/greeting");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve500_as_entity() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body("Internal Server error"),
    );
    let e = s
        .client()
        .get()
        .uri("/", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .to_entity::<String>()
        .await
        .unwrap_err();
    assert_eq!(as_wcre(&e).status_code(), HttpStatus::INTERNAL_SERVER_ERROR);
    let r = s.take_request();
    assert_eq!(r.target, "/");
    assert_eq!(accept_of(&r), Some("application/json"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve555_unknown_status() {
    let s = MockWebServer::start();
    assert!(HttpStatus::resolve(555).is_none());
    s.prepare(
        Prepared::ok()
            .code(555)
            .header("Content-Type", "text/plain")
            .body("Something went wrong"),
    );
    let e = s
        .client()
        .get()
        .uri("/unknownPage", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    let ex = as_wcre(&e);
    assert!(ex.is_unknown_status());
    assert_eq!(ex.to_string(), "Unknown status code [555]");
    assert_eq!(ex.status_text(), "");
    assert_eq!(
        ex.headers().get_content_type(),
        Some(MediaType::text_plain())
    );
    assert_eq!(ex.response_body_as_string(), "Something went wrong");
    let r = s.take_request();
    assert_eq!(r.target, "/unknownPage");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__post_pojo_as_json() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(r#"{"bar":"BARBAR","foo":"FOOFOO"}"#),
    );
    let result = s
        .client()
        .post()
        .uri("/pojo/capitalize", &[])
        .accept(&[MediaType::application_json()])
        .content_type(&MediaType::application_json())
        .body_value(&Pojo::new("foofoo", "barbar"))
        .retrieve()
        .body_to_mono::<Pojo>()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.bar, "BARBAR");
    let r = s.take_request();
    assert_eq!(r.method, HttpMethod::POST);
    assert_eq!(r.target, "/pojo/capitalize");
    assert_eq!(r.body, r#"{"foo":"foofoo","bar":"barbar"}"#);
    assert_eq!(r.headers.get_first(HttpHeaders::CONTENT_LENGTH), Some("31"));
    assert_eq!(accept_of(&r), Some("application/json"));
    assert_eq!(
        r.headers.get_first(HttpHeaders::CONTENT_TYPE),
        Some("application/json")
    );
}

fn error_500(s: &MockWebServer) {
    s.prepare(
        Prepared::ok()
            .code(500)
            .header("Content-Type", "text/plain")
            .body("Internal Server error"),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__status_handler() {
    let s = MockWebServer::start();
    error_500(&s);
    let e = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .on_status(
            |st| st.is_5xx_server_error(),
            |_| async { Some(Box::new(MyException("500 error!".into())) as HandlerError) },
        )
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    assert!(e.downcast_ref::<MyException>().is_some());
    assert_eq!(s.request_count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__status_handler_raw_status() {
    let s = MockWebServer::start();
    error_500(&s);
    let e = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .on_raw_status(
            |v| (500..600).contains(&v),
            |_| async { Some(Box::new(MyException("500 error!".into())) as HandlerError) },
        )
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    assert!(e.downcast_ref::<MyException>().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__status_handler_suppressed_error_signal() {
    let s = MockWebServer::start();
    error_500(&s);
    let result = s
        .client()
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .on_status(|st| st.is_5xx_server_error(), |_| async { None })
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(result.as_deref(), Some("Internal Server error"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__exchange_for_plain_text() {
    let s = MockWebServer::start();
    s.prepare(Prepared::ok().body("Hello Spring!"));
    let result = s
        .client()
        .get()
        .uri("/greeting", &[])
        .header("X-Test-Header", "testvalue")
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(result.as_deref(), Some("Hello Spring!"));
    let r = s.take_request();
    assert_eq!(r.headers.get_first("X-Test-Header"), Some("testvalue"));
    assert_eq!(accept_of(&r), Some("*/*"));
    assert_eq!(r.target, "/greeting");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__exchange_for_json_as_response_entity() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "application/json")
            .body(r#"{"bar":"barbar","foo":"foofoo"}"#),
    );
    let entity = s
        .client()
        .get()
        .uri("/json", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .to_entity::<Pojo>()
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::OK);
    assert_eq!(
        entity.get_headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(entity.get_headers().get_content_length(), 31);
    assert_eq!(entity.get_body(), Some(&Pojo::new("foofoo", "barbar")));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__exchange_for404() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(404)
            .header("Content-Type", "text/plain")
            .body("Not Found"),
    );
    let entity = s
        .client()
        .get()
        .uri("/greeting", &[])
        .exchange_to_mono(|r: ClientResponse| r.to_bodiless_entity())
        .await
        .unwrap();
    assert_eq!(entity.get_status_code(), HttpStatus::NOT_FOUND);
    let r = s.take_request();
    assert_eq!(accept_of(&r), Some("*/*"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__exchange_for_unknown_status_code() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .code(555)
            .header("Content-Type", "text/plain")
            .body("Something went wrong"),
    );
    let entity = s
        .client()
        .get()
        .uri("/unknownPage", &[])
        .exchange_to_mono(|r: ClientResponse| r.to_bodiless_entity())
        .await
        .unwrap();
    assert_eq!(entity.get_status_code().value(), 555);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__filter() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .body("Hello Spring!"),
    );
    let filtered = s
        .client()
        .mutate()
        .filter(ExchangeFilterFunction::new(
            |req: ClientRequest, next: ExchangeFunction| {
                let filtered = ClientRequest::from(&req).header("foo", "bar").build();
                next(filtered)
            },
        ))
        .build();
    let result = filtered
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(result.as_deref(), Some("Hello Spring!"));
    assert_eq!(s.take_request().headers.get_first("foo"), Some("bar"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__filter_for_error_handling() {
    let s = MockWebServer::start();
    let filter = ExchangeFilterFunction::of_response_processor(|res: ClientResponse| async move {
        if res.header("Foo").is_empty() {
            Err(
                Box::new(MyException("Response does not contain Foo header".into()))
                    as HandlerError,
            )
        } else {
            Ok(res)
        }
    });
    let filtered = s.client().mutate().filter(filter).build();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .body("Hello Spring!"),
    );
    let e = filtered
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap_err();
    assert!(e.downcast_ref::<MyException>().is_some());
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .header("Foo", "Bar")
            .body("Hello Spring!"),
    );
    let ok = filtered
        .get()
        .uri("/greeting", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(ok.as_deref(), Some("Hello Spring!"));
    assert_eq!(s.request_count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__exchange_response_cookies() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .header("Set-Cookie", "testkey1=testvalue1")
            .header(
                "Set-Cookie",
                "testkey2=testvalue2; Max-Age=42; HttpOnly; SameSite=Lax; Secure",
            )
            .body("test"),
    );
    s.client()
        .get()
        .uri("/test", &[])
        .exchange_to_mono(|res: ClientResponse| async move {
            let cookies = res.cookies();
            assert_eq!(
                cookies.keys().cloned().collect::<Vec<_>>(),
                vec!["testkey1", "testkey2"]
            );
            let c1 = &cookies["testkey1"][0];
            assert_eq!(c1.value(), "testvalue1");
            assert!(!c1.is_secure());
            assert!(!c1.is_http_only());
            assert_eq!(c1.max_age_seconds(), -1);
            let c2 = &cookies["testkey2"][0];
            assert_eq!(c2.value(), "testvalue2");
            assert!(c2.is_secure());
            assert!(c2.is_http_only());
            assert_eq!(c2.same_site(), Some("Lax"));
            assert_eq!(c2.max_age_seconds(), 42);
            res.release_body().await
        })
        .await
        .unwrap();
    assert_eq!(s.request_count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn web_client_integration_tests__retrieve_text_decoded_to_flux() {
    let s = MockWebServer::start();
    s.prepare(
        Prepared::ok()
            .header("Content-Type", "text/plain")
            .body("Hey now"),
    );
    let result: Vec<String> = s
        .client()
        .get()
        .uri("/", &[])
        .accept(&[MediaType::text_plain()])
        .retrieve()
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(result, vec!["Hey now".to_string()]);
}

// --------------------------------------------------------- ExchangeFilterFunctionsTests

const DEFAULT_URL: &str = "https://example.com";

fn marked_response() -> ClientResponse {
    ClientResponse::create(HttpStatus::OK)
        .header("X-Mock", "response")
        .build()
}

fn mock_exchange() -> ExchangeFunction {
    Arc::new(|_r| Box::pin(async { Ok(marked_response()) }))
}

fn is_mock(r: &ClientResponse) -> bool {
    r.headers().get_first("X-Mock") == Some("response")
}

#[tokio::test]
async fn exchange_filter_functions_tests__and_then() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let invoked = Arc::new(Mutex::new([false, false]));
    let (i1, i2) = (invoked.clone(), invoked.clone());
    let filter1 = ExchangeFilterFunction::new(move |r, n: ExchangeFunction| {
        {
            let mut v = i1.lock().unwrap();
            assert!(!v[0] && !v[1]);
            v[0] = true;
        }
        n(r)
    });
    let filter2 = ExchangeFilterFunction::new(move |r, n: ExchangeFunction| {
        {
            let mut v = i2.lock().unwrap();
            assert!(v[0] && !v[1]);
            v[1] = true;
        }
        n(r)
    });
    let result = filter1
        .and_then(filter2)
        .filter(request, mock_exchange())
        .await
        .unwrap();
    assert!(is_mock(&result));
    assert_eq!(*invoked.lock().unwrap(), [true, true]);
}

#[tokio::test]
async fn exchange_filter_functions_tests__apply() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let invoked = Arc::new(Mutex::new(false));
    let i = invoked.clone();
    let filter = ExchangeFilterFunction::new(move |r, n: ExchangeFunction| {
        let mut v = i.lock().unwrap();
        assert!(!*v);
        *v = true;
        n(r)
    });
    let filtered = filter.apply(mock_exchange());
    let result = filtered(request).await.unwrap();
    assert!(is_mock(&result));
    assert!(*invoked.lock().unwrap());
}

fn auth_checking_exchange(expected: &'static str) -> ExchangeFunction {
    Arc::new(move |r: ClientRequest| {
        assert!(r.headers().contains_header("Authorization"));
        assert_eq!(r.headers().get_first("Authorization"), Some(expected));
        Box::pin(async { Ok(marked_response()) })
    })
}

#[tokio::test]
async fn exchange_filter_functions_tests__basic_authentication_username_password() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    assert!(!request.headers().contains_header("Authorization"));
    let auth = ExchangeFilterFunctions::basic_authentication("foo", "bar");
    let result = auth
        .filter(request, auth_checking_exchange("Basic Zm9vOmJhcg=="))
        .await
        .unwrap();
    assert!(is_mock(&result));
}

#[tokio::test]
async fn exchange_filter_functions_tests__basic_authentication_username_and_unicode_password() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let auth = ExchangeFilterFunctions::basic_authentication_utf8("foo", "\u{1F4A9}");
    let result = auth
        .filter(request, auth_checking_exchange("Basic Zm9vOvCfkqk="))
        .await
        .unwrap();
    assert!(is_mock(&result));
}

#[tokio::test]
async fn exchange_filter_functions_tests__basic_authentication_invalid_characters() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let e = ExchangeFilterFunctions::basic_authentication("foo", "\u{1F4A9}")
        .filter(request, mock_exchange())
        .await
        .unwrap_err();
    assert!(e.to_string().starts_with("IllegalArgumentException"));
}

fn not_found_exchange() -> ExchangeFunction {
    Arc::new(|_r| Box::pin(async { Ok(ClientResponse::create(HttpStatus::NOT_FOUND).build()) }))
}

#[tokio::test]
async fn exchange_filter_functions_tests__status_handler_match() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let handler = ExchangeFilterFunctions::status_error(
        |s| s.is_4xx_client_error(),
        |_| Box::new(MyException(String::new())),
    );
    let e = handler
        .filter(request, not_found_exchange())
        .await
        .unwrap_err();
    assert!(e.downcast_ref::<MyException>().is_some());
}

#[tokio::test]
async fn exchange_filter_functions_tests__status_handler_no_match() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let result = ExchangeFilterFunctions::status_error(
        |s| s.is_5xx_server_error(),
        |_| Box::new(MyException(String::new())),
    )
    .filter(request, not_found_exchange())
    .await
    .unwrap();
    assert_eq!(result.status_code(), HttpStatus::NOT_FOUND);
}

#[tokio::test]
async fn exchange_filter_functions_tests__limit_response_size() {
    let request = ClientRequest::create(HttpMethod::GET, DEFAULT_URL).build();
    let exchange: ExchangeFunction = Arc::new(move |_r| {
        let body =
            futures_util::stream::iter(["foo", "bar", "baz"].map(|s| Ok(Bytes::from(s)))).boxed();
        Box::pin(async move {
            Ok(ClientResponse::create(HttpStatus::OK)
                .body_stream(body)
                .build())
        })
    });
    let result = ExchangeFilterFunctions::limit_response_size(5)
        .filter(request, exchange)
        .await
        .unwrap();
    let chunks: Vec<String> = result
        .into_body()
        .map(|b| String::from_utf8(b.unwrap().to_vec()).unwrap())
        .collect()
        .await;
    assert_eq!(chunks, vec!["foo".to_string(), "ba".to_string()]);
}

// --------------------------------------------------------- WebClientResponseExceptionTests

/// A cause like Java's `new RuntimeException("example cause")`.
#[derive(Debug)]
struct RuntimeException(&'static str);
impl std::fmt::Display for RuntimeException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RuntimeException: {}", self.0)
    }
}
impl std::error::Error for RuntimeException {}

#[test]
fn web_client_response_exception_tests__construct_with_success_status_code_and_no_cause_additional_message()
 {
    let ex = WebClientResponseException::new(200, "OK", None, None);
    assert!(std::error::Error::source(&ex).is_none());
    assert_eq!(
        ex.to_string(),
        "200 OK, but response failed with cause: null"
    );
}

fn with_cause(status: u16) -> WebClientResponseException {
    WebClientResponseException::new(status, "reasonPhrase", None, None)
        .init_cause(RuntimeException("example cause"))
}

#[test]
fn web_client_response_exception_tests__construct_with1xx_status_code_and_cause_additional_message()
{
    assert_eq!(
        with_cause(100).to_string(),
        "100 reasonPhrase, but response failed with cause: RuntimeException: example cause"
    );
}

#[test]
fn web_client_response_exception_tests__construct_with2xx_status_code_and_cause_additional_message()
{
    assert_eq!(
        with_cause(200).to_string(),
        "200 reasonPhrase, but response failed with cause: RuntimeException: example cause"
    );
}

#[test]
fn web_client_response_exception_tests__construct_with3xx_status_code_and_cause_additional_message()
{
    assert_eq!(
        with_cause(300).to_string(),
        "300 reasonPhrase, but response failed with cause: RuntimeException: example cause"
    );
}

#[test]
fn web_client_response_exception_tests__construct_with_explicit_message_and_not_error_code_additional_message()
 {
    let ex = WebClientResponseException::with_message("explicit message", 100, "reasonPhrase");
    assert_eq!(
        ex.to_string(),
        "explicit message, but response failed with cause: null"
    );
}

#[test]
fn web_client_response_exception_tests__construct_with_explicit_message_and_not_error_code_and_cause_additional_message()
 {
    let ex = WebClientResponseException::with_message("explicit message", 100, "reasonPhrase")
        .init_cause(RuntimeException("example cause"));
    assert_eq!(
        ex.to_string(),
        "explicit message, but response failed with cause: RuntimeException: example cause"
    );
    assert!(ex.root_cause_message().unwrap().ends_with("example cause"));
}

#[test]
fn web_client_response_exception_tests__construct_with_explicit_message_and_error_code_and_cause_no_additional_message()
 {
    let ex = WebClientResponseException::with_message("explicit message", 404, "reasonPhrase")
        .init_cause(RuntimeException("example cause"));
    assert_eq!(ex.to_string(), "explicit message");
    assert!(ex.root_cause_message().unwrap().ends_with("example cause"));
}

#[test]
fn web_client_response_exception_tests__construct_with4xx_status_code_and_cause_no_additional_message()
 {
    let ex = with_cause(400);
    assert_eq!(ex.to_string(), "400 reasonPhrase");
    assert!(ex.root_cause_message().unwrap().ends_with("example cause"));
}

#[test]
fn web_client_response_exception_tests__construct_with5xx_status_code_and_cause_no_additional_message()
 {
    let ex = with_cause(500);
    assert_eq!(ex.to_string(), "500 reasonPhrase");
    assert!(ex.root_cause_message().unwrap().ends_with("example cause"));
}

#[test]
fn web_client_response_exception_tests__create_exception_with_status() {
    for status in HttpStatus::VALUES {
        let ex = WebClientResponseException::create(
            status.value(),
            "reasonPhrase",
            HttpHeaders::new(),
            Vec::new(),
        );
        assert_eq!(ex.status_code(), *status);
    }
}
