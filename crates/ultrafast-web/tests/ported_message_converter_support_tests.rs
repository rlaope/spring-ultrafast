//! Ports of Spring's `HttpMessageConverterTests` (an `AbstractHttpMessageConverter` subclass's
//! `canRead`/`canWrite` media type rules → a custom `HttpMessageCodec` with the trait's default
//! `can_read`/`can_write`), `HeaderContentNegotiationStrategyTests` (Accept parsing + specificity
//! sort → `HttpHeaders::get_accept` + `MediaType::sort_by_specificity`) and the `hasError` part
//! of `DefaultResponseErrorHandlerTests` (→ `HttpStatusCode::is_error`, which `RestClient` uses
//! to decide whether a response is an error).
#![allow(non_snake_case)]

use ultrafast_web::codec::DeserializeSink;
use ultrafast_web::{
    BodyKind, CodecError, HttpHeaders, HttpMessageCodec, HttpStatus, HttpStatusCode, MediaType,
};

/// Spring: `MyHttpMessageConverter` supporting one media type; read/write are never called.
struct MyCodec(MediaType);

impl HttpMessageCodec for MyCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        vec![self.0.clone()]
    }
    fn reads(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Object
    }
    fn writes(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Object
    }
    fn write(
        &self,
        _value: &dyn erased_serde::Serialize,
        _media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        panic!("Not expected")
    }
    fn read(
        &self,
        _body: &[u8],
        _content_type: Option<&MediaType>,
        _sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        panic!("Not expected")
    }
}

fn mt(t: &str, s: &str) -> MediaType {
    MediaType::new(t, s).unwrap()
}

#[test]
fn http_message_converter_tests__can_read() {
    let media_type = mt("foo", "bar");
    let converter = MyCodec(media_type.clone());
    assert!(converter.can_read(BodyKind::Object, Some(&media_type)));
    assert!(!converter.can_read(BodyKind::Object, Some(&mt("foo", "*"))));
    assert!(!converter.can_read(BodyKind::Object, Some(&MediaType::all())));
}

#[test]
fn http_message_converter_tests__can_read_with_wildcard_subtype() {
    let converter = MyCodec(MediaType::new_type("foo").unwrap());
    assert!(converter.can_read(BodyKind::Object, Some(&mt("foo", "bar"))));
    assert!(converter.can_read(BodyKind::Object, Some(&mt("foo", "*"))));
    assert!(!converter.can_read(BodyKind::Object, Some(&MediaType::all())));
}

#[test]
fn http_message_converter_tests__can_write() {
    let media_type = mt("foo", "bar");
    let converter = MyCodec(media_type.clone());
    assert!(converter.can_write(BodyKind::Object, Some(&media_type)));
    assert!(converter.can_write(BodyKind::Object, Some(&mt("foo", "*"))));
    assert!(converter.can_write(BodyKind::Object, Some(&MediaType::all())));
}

#[test]
fn http_message_converter_tests__can_write_with_wildcard_in_supported_subtype() {
    let converter = MyCodec(MediaType::new_type("foo").unwrap());
    assert!(converter.can_write(BodyKind::Object, Some(&mt("foo", "bar"))));
    assert!(converter.can_write(BodyKind::Object, Some(&mt("foo", "*"))));
    assert!(converter.can_write(BodyKind::Object, Some(&MediaType::all())));
}

/// Spring: `HeaderContentNegotiationStrategy#resolveMediaTypes`.
fn resolve_media_types(headers: &HttpHeaders) -> Result<Vec<MediaType>, String> {
    let mut list = headers.get_accept().map_err(|e| e.to_string())?;
    MediaType::sort_by_specificity(&mut list);
    Ok(list)
}

fn strings(list: &[MediaType]) -> Vec<String> {
    list.iter().map(MediaType::to_string).collect()
}

#[test]
fn header_content_negotiation_strategy_tests__resolve_media_types() {
    let mut headers = HttpHeaders::new();
    headers.add(
        "Accept",
        "text/plain; q=0.5, text/html, text/x-dvi; q=0.8, text/x-c",
    );
    let media_types = resolve_media_types(&headers).unwrap();
    assert_eq!(
        strings(&media_types),
        [
            "text/html",
            "text/x-c",
            "text/x-dvi;q=0.8",
            "text/plain;q=0.5"
        ]
    );
}

#[test]
fn header_content_negotiation_strategy_tests__resolve_media_types_from_multiple_header_values() {
    let mut headers = HttpHeaders::new();
    headers.add("Accept", "text/plain; q=0.5, text/html");
    headers.add("Accept", "text/x-dvi; q=0.8, text/x-c");
    let media_types = resolve_media_types(&headers).unwrap();
    assert_eq!(
        strings(&media_types),
        [
            "text/html",
            "text/x-c",
            "text/x-dvi;q=0.8",
            "text/plain;q=0.5"
        ]
    );
}

#[test]
fn header_content_negotiation_strategy_tests__resolve_media_types_with_max_elements() {
    let mut headers = HttpHeaders::new();
    headers.add("Accept", "text/plain, text/html,".repeat(25));
    let media_types = resolve_media_types(&headers).unwrap();
    assert_eq!(media_types.len(), 50);
    let mut distinct: Vec<String> = Vec::new();
    for s in strings(&media_types) {
        if !distinct.contains(&s) {
            distinct.push(s);
        }
    }
    assert_eq!(distinct, ["text/plain", "text/html"]);
}

#[test]
fn header_content_negotiation_strategy_tests__resolve_media_types_parse_error() {
    let mut headers = HttpHeaders::new();
    headers.add("Accept", "textplain; q=0.5");
    let err = resolve_media_types(&headers).unwrap_err();
    assert!(err.contains("Invalid mime type"), "{err}");
}

#[test]
fn default_response_error_handler_tests__has_error_true() {
    assert!(HttpStatusCode::from(HttpStatus::NOT_FOUND).is_error());
}

#[test]
fn default_response_error_handler_tests__has_error_false() {
    assert!(!HttpStatusCode::from(HttpStatus::OK).is_error());
}

#[test]
fn default_response_error_handler_tests__has_error_for_unknown_status_code() {
    assert!(!HttpStatusCode(999).is_error());
}

#[test]
fn default_response_error_handler_tests__has_error_for_custom_client_error() {
    assert!(HttpStatusCode(499).is_error());
}

#[test]
fn default_response_error_handler_tests__has_error_for_custom_server_error() {
    assert!(HttpStatusCode(599).is_error());
}
