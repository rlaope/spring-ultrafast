#![allow(non_snake_case)]
//! Ports of Spring's `ResponseEntityResultHandlerTests` (spring-webflux,
//! `org.springframework.web.reactive.result.method.annotation`): a controller's
//! `ResponseEntity` return value is turned into the response through `IntoServerResponse`
//! (Spring: `ResponseEntityResultHandler#handleResult`) and written with `write_to`.

use std::time::{SystemTime, UNIX_EPOCH};

use ultrafast_webflux::web::{HttpMethod, MediaType, ResponseEntity};
use ultrafast_webflux::{
    Context, IntoServerResponse, MockServerHttpRequest, ServerHttpRequest, ServerWebExchange,
    collect_body,
};

/// Spring: `resultHandler.handleResult(exchange, handlerResult(value, returnType))`.
async fn handle<T: IntoServerResponse>(
    request: MockServerHttpRequest,
    value: T,
) -> ServerWebExchange {
    let exchange = ServerWebExchange::from(request.build());
    let response = value.into_server_response().unwrap();
    response
        .write_to(&exchange, &Context::default())
        .await
        .unwrap();
    exchange
}

fn get() -> MockServerHttpRequest {
    ServerHttpRequest::get("/path")
}

async fn body(exchange: &ServerWebExchange) -> String {
    match exchange.response().take_body() {
        Ok(b) => String::from_utf8_lossy(&collect_body(b).await.unwrap()).into_owned(),
        Err(_) => String::new(),
    }
}

fn now_secs_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        * 1000
}

fn status(exchange: &ServerWebExchange) -> Option<u16> {
    exchange.response().status_code().map(|s| s.value())
}

#[tokio::test]
async fn response_entity_result_handler_tests__response_entity_status_code() {
    let value: ResponseEntity<()> = ResponseEntity::no_content().build();
    let exchange = handle(get(), value).await;
    assert_eq!(status(&exchange), Some(204));
    assert!(exchange.response().headers().is_empty());
    assert_eq!(body(&exchange).await, "");
}

#[tokio::test]
async fn response_entity_result_handler_tests__response_entity_headers() {
    let value: ResponseEntity<()> = ResponseEntity::created("/path").build();
    let exchange = handle(get(), value).await;
    assert_eq!(status(&exchange), Some(201));
    assert_eq!(exchange.response().headers().size(), 1);
    assert_eq!(exchange.response().headers().get_location(), Some("/path"));
    assert_eq!(body(&exchange).await, "");
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_response_entity_with_null_body() {
    // Spring: `Mono.just(notFound().build())` declared as `Mono<ResponseEntity<String>>`.
    let value: ResponseEntity<String> = ResponseEntity::not_found().build();
    let exchange = handle(get(), async { value }.await).await;
    assert_eq!(status(&exchange), Some(404));
    assert_eq!(body(&exchange).await, "");
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_types() {
    // Spring checks `ResponseEntity<String>`, `Object`, `Mono`, `Single` and
    // `CompletableFuture` wrappers; here the plain value and an awaited future.
    for value in [
        ResponseEntity::ok_body("abc".to_string()),
        async { ResponseEntity::ok_body("abc".to_string()) }.await,
    ] {
        let exchange = handle(get(), value).await;
        assert_eq!(status(&exchange), Some(200));
        let ct = exchange.response().headers().get_content_type().unwrap();
        assert!(ct.equals_type_and_subtype(&MediaType::text_plain()), "{ct}");
        assert_eq!(body(&exchange).await, "abc");
    }
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_value_last_modified() {
    let current = now_secs_millis();
    let one_min_ago = current - 60_000;
    let value = ResponseEntity::ok()
        .last_modified(one_min_ago)
        .body("body".to_string());
    let exchange = handle(get().if_modified_since(current), value).await;
    assert_eq!(status(&exchange), Some(304));
    assert_eq!(body(&exchange).await, "");
    let lm = exchange.response().headers().get("Last-Modified").cloned();
    assert_eq!(lm.map(|v| v.len()), Some(1));
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_value_etag() {
    let etag = "\"deadb33f8badf00d\"";
    let value = ResponseEntity::ok()
        .etag(Some(etag))
        .body("body".to_string());
    let exchange = handle(get().if_none_match(etag), value).await;
    assert_eq!(status(&exchange), Some(304));
    assert_eq!(body(&exchange).await, "");
    assert_eq!(exchange.response().headers().get_etag(), Some(etag));
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_value_etag_invalid_if_none_match() {
    let value = ResponseEntity::ok()
        .etag(Some("\"deadb33f8badf00d\""))
        .body("body".to_string());
    let exchange = handle(get().if_none_match("unquoted"), value).await;
    assert_eq!(status(&exchange), Some(200));
    assert_eq!(body(&exchange).await, "body");
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_value_e_tag_and_last_modified() {
    let etag = "\"deadb33f8badf00d\"";
    let current = now_secs_millis();
    let value = ResponseEntity::ok()
        .etag(Some(etag))
        .last_modified(current - 60_000)
        .body("body".to_string());
    let exchange = handle(get().if_none_match(etag).if_modified_since(current), value).await;
    assert_eq!(status(&exchange), Some(304));
    assert_eq!(body(&exchange).await, "");
    assert_eq!(exchange.response().headers().get_etag(), Some(etag));
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_return_value_changed_e_tag_and_last_modified()
{
    let etag = "\"deadb33f8badf00d\"";
    let new_etag = "\"changed-etag-value\"";
    let current = now_secs_millis();
    let value = ResponseEntity::ok()
        .etag(Some(new_etag))
        .last_modified(current - 60_000)
        .body("body".to_string());
    let exchange = handle(get().if_none_match(etag).if_modified_since(current), value).await;
    assert_eq!(status(&exchange), Some(200));
    assert_eq!(body(&exchange).await, "body");
    assert_eq!(exchange.response().headers().get_etag(), Some(new_etag));
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_mono_with_wildcard_body_type() {
    let value = async { ResponseEntity::ok().body("body".to_string()) }.await;
    let exchange = handle(get(), value).await;
    assert_eq!(status(&exchange), Some(200));
    assert_eq!(body(&exchange).await, "body");
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_mono_with_wildcard_body_type_and_null_body() {
    let value: ResponseEntity<String> = async { ResponseEntity::not_found().build() }.await;
    let exchange = handle(get(), value).await;
    assert_eq!(status(&exchange), Some(404));
    assert_eq!(body(&exchange).await, "");
}

#[tokio::test]
async fn response_entity_result_handler_tests__handle_with_preset_content_type() {
    let value: ResponseEntity<()> = ResponseEntity::ok()
        .content_type(&MediaType::application_json())
        .build();
    let exchange = ServerWebExchange::from(get().build());
    exchange
        .response()
        .with_headers(|h| h.set_content_type(&MediaType::text_plain()));
    value
        .into_server_response()
        .unwrap()
        .write_to(&exchange, &Context::default())
        .await
        .unwrap();
    assert_eq!(status(&exchange), Some(200));
    assert_eq!(exchange.response().headers().size(), 1);
    assert_eq!(
        exchange.response().headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(body(&exchange).await, "");
}

#[tokio::test]
async fn response_entity_result_handler_tests__http_headers() {
    // Spring's `httpHeaders` returns a bare `HttpHeaders`; the entity form is checked here.
    let value: ResponseEntity<()> = ResponseEntity::ok()
        .allow(&[HttpMethod::GET, HttpMethod::POST, HttpMethod::OPTIONS])
        .build();
    let exchange = handle(get(), value).await;
    assert_eq!(status(&exchange), Some(200));
    assert_eq!(exchange.response().headers().size(), 1);
    assert_eq!(
        exchange.response().headers().get_first("Allow"),
        Some("GET,POST,OPTIONS")
    );
    assert_eq!(body(&exchange).await, "");
}
