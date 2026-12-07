#![allow(non_snake_case)]
//! Ports of Spring's `DefaultServerResponseBuilderTests` and `DefaultServerRequestTests`
//! (spring-webflux, `org.springframework.web.reactive.function.server`).

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use ultrafast_webflux::web::{CacheControl, HttpHeaders, HttpMethod, HttpStatus, MediaType};
use ultrafast_webflux::{
    Context, ResponseCookie, ResponseStatusException, ResponseStatusKind, ServerHttpRequest,
    ServerRequest, ServerResponse, ServerWebExchange, URI_TEMPLATE_VARIABLES_ATTRIBUTE,
};

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

// ------------------------------------------------------ DefaultServerResponseBuilderTests

#[test]
fn default_server_response_builder_tests__from() {
    let cookie = ResponseCookie::from("foo", "bar").build();
    let other = ServerResponse::ok()
        .header("foo", "bar")
        .cookie(cookie.clone())
        .hint("foo", "bar")
        .build();
    let result = ServerResponse::from(&other).build();
    assert_eq!(result.status_code(), HttpStatus::OK);
    assert_eq!(result.headers().get_first("foo"), Some("bar"));
    assert_eq!(result.cookie("foo"), Some(&cookie));
}

#[test]
fn default_server_response_builder_tests__status() {
    assert_eq!(
        ServerResponse::status(HttpStatus::CREATED)
            .build()
            .status_code(),
        HttpStatus::CREATED
    );
}

#[test]
fn default_server_response_builder_tests__ok() {
    assert_eq!(ServerResponse::ok().build().status_code(), HttpStatus::OK);
}

#[test]
fn default_server_response_builder_tests__created() {
    let r = ServerResponse::created("https://example.com").build();
    assert_eq!(r.status_code(), HttpStatus::CREATED);
    assert_eq!(r.headers().get_location(), Some("https://example.com"));
}

#[test]
fn default_server_response_builder_tests__accepted() {
    assert_eq!(
        ServerResponse::accepted().build().status_code(),
        HttpStatus::ACCEPTED
    );
}

#[test]
fn default_server_response_builder_tests__no_content() {
    assert_eq!(
        ServerResponse::no_content().build().status_code(),
        HttpStatus::NO_CONTENT
    );
}

#[test]
fn default_server_response_builder_tests__see_other() {
    let r = ServerResponse::see_other("https://example.com").build();
    assert_eq!(r.status_code(), HttpStatus::SEE_OTHER);
    assert_eq!(r.headers().get_location(), Some("https://example.com"));
}

#[test]
fn default_server_response_builder_tests__temporary_redirect() {
    let r = ServerResponse::temporary_redirect("https://example.com").build();
    assert_eq!(r.status_code(), HttpStatus::TEMPORARY_REDIRECT);
    assert_eq!(r.headers().get_location(), Some("https://example.com"));
}

#[test]
fn default_server_response_builder_tests__permanent_redirect() {
    let r = ServerResponse::permanent_redirect("https://example.com").build();
    assert_eq!(r.status_code(), HttpStatus::PERMANENT_REDIRECT);
    assert_eq!(r.headers().get_location(), Some("https://example.com"));
}

#[test]
fn default_server_response_builder_tests__bad_request() {
    assert_eq!(
        ServerResponse::bad_request().build().status_code(),
        HttpStatus::BAD_REQUEST
    );
}

#[test]
fn default_server_response_builder_tests__not_found() {
    assert_eq!(
        ServerResponse::not_found().build().status_code(),
        HttpStatus::NOT_FOUND
    );
}

#[test]
fn default_server_response_builder_tests__unprocessable_entity() {
    assert_eq!(
        ServerResponse::unprocessable_entity().build().status_code(),
        HttpStatus::UNPROCESSABLE_ENTITY
    );
}

#[test]
fn default_server_response_builder_tests__allow() {
    let r = ServerResponse::ok().allow(&[HttpMethod::GET]).build();
    assert_eq!(r.headers().get_first(HttpHeaders::ALLOW), Some("GET"));
}

#[test]
fn default_server_response_builder_tests__content_length() {
    let r = ServerResponse::ok().content_length(42).build();
    assert_eq!(r.headers().get_content_length(), 42);
}

#[test]
fn default_server_response_builder_tests__content_type() {
    let r = ServerResponse::ok()
        .content_type(&MediaType::application_json())
        .build();
    assert_eq!(
        r.headers().get_content_type(),
        Some(MediaType::application_json())
    );
}

#[test]
fn default_server_response_builder_tests__e_tag() {
    let r = ServerResponse::ok().etag("foo").build();
    assert_eq!(r.headers().get_etag(), Some("\"foo\""));
}

#[test]
fn default_server_response_builder_tests__last_modified() {
    let now = now_millis();
    let r = ServerResponse::ok().last_modified(now).build();
    let lm = httpdate::parse_http_date(r.headers().get_first(HttpHeaders::LAST_MODIFIED).unwrap())
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(lm, now / 1000);
}

#[test]
fn default_server_response_builder_tests__cache_control_tag() {
    let r = ServerResponse::ok()
        .cache_control(CacheControl::no_cache())
        .build();
    assert_eq!(r.headers().get_cache_control().as_deref(), Some("no-cache"));
}

#[test]
fn default_server_response_builder_tests__vary_by() {
    let r = ServerResponse::ok().vary_by(&["foo"]).build();
    assert_eq!(
        r.headers().get(HttpHeaders::VARY),
        Some(&vec!["foo".to_string()])
    );
}

#[test]
fn default_server_response_builder_tests__status_code() {
    let r = ServerResponse::status(HttpStatus::ACCEPTED).build();
    assert_eq!(r.status_code(), HttpStatus::ACCEPTED);
}

#[test]
fn default_server_response_builder_tests__headers() {
    let mut new_headers = HttpHeaders::new();
    new_headers.set("foo", "bar");
    let r = ServerResponse::ok()
        .headers(|h| h.add_all(&new_headers))
        .build();
    assert_eq!(r.headers(), &new_headers);
}

#[test]
fn default_server_response_builder_tests__cookies() {
    let new_cookies = vec![ResponseCookie::from("name", "value").build()];
    let r = ServerResponse::ok()
        .cookies(|c| c.extend(new_cookies.clone()))
        .build();
    assert_eq!(r.cookies(), new_cookies.as_slice());
}

#[test]
fn default_server_response_builder_tests__copy_cookies() {
    let r = ServerResponse::ok()
        .cookie(ResponseCookie::from("foo", "bar").build())
        .body_value("body");
    assert!(!r.cookies().is_empty());
    let r = ServerResponse::ok()
        .cookie(ResponseCookie::from("foo", "bar").build())
        .body_value("body");
    assert!(!r.cookies().is_empty());
}

#[tokio::test]
async fn default_server_response_builder_tests__overwrite_headers() {
    let r = ServerResponse::ok()
        .headers(|h| h.set("Foo", "Bar"))
        .build();
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("https://example.org").build());
    exchange.response().with_headers(|h| h.set("Foo", "Baz"));
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(exchange.response().headers().get_first("Foo"), Some("Bar"));
}

#[tokio::test]
async fn default_server_response_builder_tests__build() {
    let r = ServerResponse::status(HttpStatus::CREATED)
        .header("MyKey", "MyValue")
        .cookie(ResponseCookie::from("name", "value").build())
        .build();
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("https://example.com").build());
    r.write_to(&exchange, &Context::default()).await.unwrap();
    let res = exchange.response();
    assert_eq!(res.status_code(), Some(HttpStatus::CREATED.into()));
    assert_eq!(res.headers().get_first("MyKey"), Some("MyValue"));
    assert_eq!(res.cookies()[0].value(), "value");
    assert_eq!(res.body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn default_server_response_builder_tests__build_void_publisher() {
    let r = ServerResponse::ok().build_after(async { Ok(()) });
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("https://example.com").build());
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn default_server_response_builder_tests__not_modified_etag() {
    let etag = "\"foo\"";
    let r = ServerResponse::ok().etag(etag).body_value("bar");
    let exchange = ServerWebExchange::from(
        ServerHttpRequest::get("https://example.com")
            .header("If-None-Match", etag)
            .build(),
    );
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(
        exchange.response().status_code(),
        Some(HttpStatus::NOT_MODIFIED.into())
    );
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "");
}

#[tokio::test]
async fn default_server_response_builder_tests__not_modified_last_modified() {
    let now = now_millis();
    let one_minute_before = now - 60_000;
    let r = ServerResponse::ok()
        .last_modified(one_minute_before)
        .body_value("bar");
    let exchange = ServerWebExchange::from(
        ServerHttpRequest::get("https://example.com")
            .if_modified_since(now)
            .build(),
    );
    r.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(
        exchange.response().status_code(),
        Some(HttpStatus::NOT_MODIFIED.into())
    );
}

// ------------------------------------------------------------- DefaultServerRequestTests

fn request(b: ultrafast_webflux::MockServerHttpRequest) -> ServerRequest {
    ServerRequest::from_mock(b.build())
}

#[test]
fn default_server_request_tests__method() {
    let r = request(ServerHttpRequest::builder(
        HttpMethod::HEAD,
        "https://example.com",
    ));
    assert_eq!(r.method(), &HttpMethod::HEAD);
}

#[test]
fn default_server_request_tests__uri() {
    let r = request(ServerHttpRequest::get("https://example.com"));
    assert_eq!(r.uri(), "https://example.com");
}

#[test]
fn default_server_request_tests__uri_builder() {
    let r = request(ServerHttpRequest::get("http://localhost/path?a=1"));
    let result = r.uri_builder().build();
    assert_eq!(result.get_scheme(), Some("http"));
    assert_eq!(result.get_host(), Some("localhost"));
    assert_eq!(result.get_port(), -1);
    assert_eq!(result.get_path().as_deref(), Some("/path"));
    assert_eq!(result.get_query().as_deref(), Some("a=1"));
}

#[test]
fn default_server_request_tests__attribute() {
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("https://example.com").build());
    exchange.attributes().put("foo", "bar".to_string());
    let r = ServerRequest::new(exchange, Default::default());
    assert_eq!(
        r.attribute::<String>("foo").as_deref().map(String::as_str),
        Some("bar")
    );
}

#[test]
fn default_server_request_tests__query_params() {
    let r = request(ServerHttpRequest::get("https://example.com?foo=bar"));
    assert_eq!(r.query_param("foo").as_deref(), Some("bar"));
}

#[test]
fn default_server_request_tests__empty_query_param() {
    let r = request(ServerHttpRequest::get("https://example.com?foo"));
    assert_eq!(r.query_param("foo").as_deref(), Some(""));
}

#[test]
fn default_server_request_tests__absent_query_param() {
    let r = request(ServerHttpRequest::get("https://example.com?foo"));
    assert_eq!(r.query_param("bar"), None);
}

fn with_path_variables() -> ServerRequest {
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("https://example.com").build());
    let vars: HashMap<String, String> = [("foo".to_string(), "bar".to_string())].into();
    exchange
        .attributes()
        .put(URI_TEMPLATE_VARIABLES_ATTRIBUTE, vars);
    ServerRequest::new(exchange, Default::default())
}

#[test]
fn default_server_request_tests__path_variable() {
    assert_eq!(with_path_variables().path_variable("foo").unwrap(), "bar");
}

#[test]
fn default_server_request_tests__path_variable_not_found() {
    let e = with_path_variables().path_variable("baz").unwrap_err();
    assert!(e.to_string().starts_with("IllegalArgumentException"));
}

#[test]
fn default_server_request_tests__path_variables() {
    let expected: HashMap<String, String> = [("foo".to_string(), "bar".to_string())].into();
    assert_eq!(with_path_variables().path_variables(), expected);
}

#[test]
fn default_server_request_tests__header() {
    let mut h = HttpHeaders::new();
    h.set(HttpHeaders::ACCEPT, "application/json");
    h.set("Accept-Charset", "utf-8");
    h.set_content_length(42);
    h.set_content_type(&MediaType::text_plain());
    h.set("Host", "localhost:80");
    h.set("Range", "bytes=0-42");
    let r = request(ServerHttpRequest::get("https://example.com?foo=bar").headers(&h));
    let headers = r.headers();
    assert_eq!(headers.accept(), vec![MediaType::application_json()]);
    assert_eq!(headers.accept_charset(), vec!["utf-8".to_string()]);
    assert_eq!(headers.content_length(), Some(42));
    assert_eq!(headers.content_type(), Some(MediaType::text_plain()));
    assert_eq!(
        headers.header(HttpHeaders::CONTENT_TYPE),
        vec!["text/plain".to_string()]
    );
    assert_eq!(
        headers.first_header(HttpHeaders::CONTENT_TYPE),
        Some("text/plain")
    );
    assert_eq!(headers.as_http_headers(), &h);
}

#[test]
fn default_server_request_tests__cookies() {
    let r = request(ServerHttpRequest::get("https://example.com").cookie("foo", "bar"));
    let cookies = r.cookies();
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies.get_first("foo"), Some("bar"));
}

fn text_body() -> ultrafast_webflux::MockServerHttpRequest {
    ServerHttpRequest::get("https://example.com?foo=bar")
        .content_type(&MediaType::text_plain())
        .body("foo")
}

#[tokio::test]
async fn default_server_request_tests__body_tests__body() {
    assert_eq!(request(text_body()).body_to_string().await.unwrap(), "foo");
}

#[tokio::test]
async fn default_server_request_tests__body_tests__body_to_mono() {
    assert_eq!(
        request(text_body()).body_to_mono::<String>().await.unwrap(),
        "foo"
    );
}

#[tokio::test]
async fn default_server_request_tests__body_tests__body_to_mono_decoding_exception() {
    let r = request(
        ServerHttpRequest::post("https://example.com/invalid")
            .content_type(&MediaType::application_json())
            .body("{\"invalid\":\"json\" "),
    );
    let e = r
        .body_to_mono::<HashMap<String, String>>()
        .await
        .unwrap_err();
    let rse = e.downcast_ref::<ResponseStatusException>().unwrap();
    assert_eq!(rse.kind(), ResponseStatusKind::ServerWebInput);
}

#[tokio::test]
async fn default_server_request_tests__body_tests__body_to_flux() {
    let items: Vec<String> = request(text_body())
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(items, vec!["foo".to_string()]);
}

#[tokio::test]
async fn default_server_request_tests__body_tests__body_unacceptable() {
    // Spring builds this request with no message readers at all.
    let exchange = ServerWebExchange::from(text_body().build());
    let r = ServerRequest::new(
        exchange,
        std::sync::Arc::new(ultrafast_webflux::web::HttpMessageCodecs::empty()),
    );
    let first = r.body_to_flux::<String>().next().await.unwrap();
    let e = first.unwrap_err();
    let rse = e.downcast_ref::<ResponseStatusException>().unwrap();
    assert_eq!(rse.kind(), ResponseStatusKind::UnsupportedMediaType);
}

#[tokio::test]
async fn default_server_request_tests__form_data() {
    let r = request(
        ServerHttpRequest::get("https://example.com")
            .content_type(&MediaType::application_form_urlencoded())
            .body("foo=bar&baz=qux"),
    );
    let form = r.form_data().await.unwrap();
    assert_eq!(form.len(), 2);
    assert_eq!(form.get_first("foo"), Some("bar"));
    assert_eq!(form.get_first("baz"), Some("qux"));
}

#[tokio::test]
async fn default_server_request_tests__multipart_data() {
    let data = "--12345\r\nContent-Disposition: form-data; name=\"foo\"\r\n\r\nbar\r\n--12345\r\nContent-Disposition: form-data; name=\"baz\"\r\n\r\nqux\r\n--12345--\r\n";
    let r = request(
        ServerHttpRequest::get("https://example.com")
            .header(
                HttpHeaders::CONTENT_TYPE,
                "multipart/form-data; boundary=12345",
            )
            .body(data),
    );
    let parts = r.multipart_data().await.unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].name, "foo");
    assert_eq!(parts[0].value().as_deref(), Some("bar"));
    assert_eq!(parts[1].name, "baz");
    assert_eq!(parts[1].value().as_deref(), Some("qux"));
}

// ------------------------------------------- DefaultServerRequestTests.CheckNotModifiedTests

const SAFE: [HttpMethod; 2] = [HttpMethod::GET, HttpMethod::HEAD];

fn status(r: &Option<ServerResponse>) -> Option<u16> {
    r.as_ref().map(|r| r.status_code().value())
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_wildcard_should_match_when_e_tag_present()
 {
    let r = request(ServerHttpRequest::put("/").header("If-Match", "*"));
    assert_eq!(status(&r.check_not_modified_etag("\"SomeETag\"")), None);
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_wildcard_should_match_when_e_tag_missing()
 {
    let r = request(ServerHttpRequest::put("/").header("If-Match", "*"));
    assert_eq!(status(&r.check_not_modified_etag("")), Some(412));
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_value_should_match_when_e_tag_matches()
 {
    let r = request(
        ServerHttpRequest::put("/")
            .header("If-Match", "\"first\"")
            .header("If-Match", "\"second\""),
    );
    assert_eq!(status(&r.check_not_modified_etag("\"second\"")), None);
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_value_should_not_match_when_e_tag_does_not_match()
 {
    let r = request(
        ServerHttpRequest::put("/")
            .header("If-Match", "\"first\"")
            .header("If-Match", "\"second\""),
    );
    assert_eq!(status(&r.check_not_modified_etag("\"third\"")), Some(412));
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_value_should_use_strong_comparison()
 {
    let r = request(ServerHttpRequest::put("/").header("If-Match", "W/\"spring\""));
    assert_eq!(status(&r.check_not_modified_etag("\"spring\"")), Some(412));
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_match_should_only_be_considered_for_unsafe_methods()
 {
    let r = request(ServerHttpRequest::get("/").header("If-Match", "*"));
    assert_eq!(status(&r.check_not_modified_etag("\"spring\"")), None);
}

fn now_secs_millis() -> u64 {
    now_millis() / 1000 * 1000
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_un_modified_since_should_match_value_when_later()
 {
    let now = now_secs_millis();
    let r = request(ServerHttpRequest::put("/").if_unmodified_since(now));
    assert_eq!(
        status(&r.check_not_modified_last_modified(now - 60_000)),
        None
    );
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_un_modified_since_should_not_match_value_when_earlier()
 {
    let now = now_secs_millis();
    let r = request(ServerHttpRequest::put("/").if_unmodified_since(now - 60_000));
    assert_eq!(status(&r.check_not_modified_last_modified(now)), Some(412));
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_match_identical_e_tag_value()
 {
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("\"Foo\""));
        let res = r.check_not_modified_etag("\"Foo\"").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"Foo\""));
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_match_e_tag_with_separator_char()
 {
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("\"Foo, Bar\""));
        let res = r.check_not_modified_etag("\"Foo, Bar\"").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"Foo, Bar\""));
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_not_match_different_e_tag()
 {
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("Bar"));
        assert_eq!(status(&r.check_not_modified_etag("\"Foo\"")), None);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_match_padded_e_tag()
{
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("\"Foo\""));
        let res = r.check_not_modified_etag("Foo").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"Foo\""));
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_value_should_use_weak_comparison()
 {
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("W/\"spring\""));
        let res = r.check_not_modified_etag("\"spring\"").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"spring\""));
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_ignore_wildcard() {
    for m in SAFE {
        let r = request(ServerHttpRequest::builder(m, "/").if_none_match("*"));
        assert_eq!(status(&r.check_not_modified_etag("\"spring\"")), None);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_should_reject_wildcard_for_unsafe_methods()
 {
    let r = request(ServerHttpRequest::put("/").if_none_match("*"));
    assert_eq!(status(&r.check_not_modified_etag("\"spring\"")), Some(412));
}

fn last_modified_header(res: &ServerResponse) -> u64 {
    httpdate::parse_http_date(res.headers().get_first(HttpHeaders::LAST_MODIFIED).unwrap())
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_modified_since_should_match_if_dates_equal()
 {
    for m in SAFE {
        let now = now_secs_millis();
        let r = request(ServerHttpRequest::builder(m, "/").if_modified_since(now));
        let res = r.check_not_modified_last_modified(now).unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(last_modified_header(&res), now);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_modified_since_should_not_match_if_date_after()
 {
    for m in SAFE {
        let now = now_secs_millis();
        let r = request(ServerHttpRequest::builder(m, "/").if_modified_since(now - 60_000));
        assert_eq!(status(&r.check_not_modified_last_modified(now)), None);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_and_if_not_modified_since_should_match_when_same_e_tag_and_date()
 {
    for m in SAFE {
        let now = now_secs_millis();
        let r = request(
            ServerHttpRequest::builder(m, "/")
                .if_none_match("\"Foo\"")
                .if_modified_since(now),
        );
        let res = r.check_not_modified(now, "\"Foo\"").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"Foo\""));
        assert_eq!(last_modified_header(&res), now);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_and_if_not_modified_since_should_match_when_same_e_tag_and_later_date()
 {
    for m in SAFE {
        let now = now_secs_millis();
        let r = request(
            ServerHttpRequest::builder(m, "/")
                .if_none_match("\"Foo\"")
                .if_modified_since(now - 60_000),
        );
        let res = r.check_not_modified(now, "\"Foo\"").unwrap();
        assert_eq!(res.status_code(), HttpStatus::NOT_MODIFIED);
        assert_eq!(res.headers().get_etag(), Some("\"Foo\""));
        assert_eq!(last_modified_header(&res), now);
    }
}

#[test]
fn default_server_request_tests__check_not_modified_tests__if_none_match_and_if_not_modified_since_should_not_match_when_different_e_tag()
 {
    for m in SAFE {
        let now = now_secs_millis();
        let r = request(
            ServerHttpRequest::builder(m, "/")
                .if_none_match("\"Bar\"")
                .if_modified_since(now),
        );
        assert_eq!(status(&r.check_not_modified(now, "\"Foo\"")), None);
    }
}
