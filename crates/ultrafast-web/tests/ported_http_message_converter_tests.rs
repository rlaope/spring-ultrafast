//! Port of Spring's `StringHttpMessageConverterTests` and `FormHttpMessageConverterTests`
//! against ultrafast's `StringCodec` / `FormCodec` (`HttpMessageCodec`). Spring's
//! `canRead(String.class, …)` is `BodyKind::Text`, a `MultiValueMap`/POJO body is
//! `BodyKind::Object`; there is no output message, so the written bytes and the codec's
//! `content_type_for` stand in for the message body and its `Content-Type` header.
#![allow(non_snake_case)]

use ultrafast_web::codec::{read_value, write_value};
use ultrafast_web::{BodyKind, FormCodec, HttpMessageCodec, MediaType, StringCodec};

fn text_plain_utf8() -> MediaType {
    MediaType::with_charset("text", "plain", "UTF-8").unwrap()
}

#[test]
fn string_http_message_converter_tests__can_read() {
    assert!(StringCodec.can_read(BodyKind::Text, Some(&MediaType::text_plain())));
}

#[test]
fn string_http_message_converter_tests__can_write() {
    assert!(StringCodec.can_write(BodyKind::Text, Some(&MediaType::text_plain())));
    assert!(StringCodec.can_write(BodyKind::Text, Some(&MediaType::all())));
}

#[test]
fn string_http_message_converter_tests__read() {
    let body = "Hello World";
    let result: String =
        read_value(&StringCodec, body.as_bytes(), Some(&text_plain_utf8())).unwrap();
    assert_eq!(result, body);
}

#[test]
fn string_http_message_converter_tests__read_with_content_length_header() {
    // The Content-Length header does not change what is read: the whole body comes back.
    let body = "Hello World";
    let bytes = body.as_bytes();
    assert_eq!(bytes.len(), body.len());
    let result: String = read_value(&StringCodec, bytes, Some(&text_plain_utf8())).unwrap();
    assert_eq!(result, body);
}

#[test]
fn string_http_message_converter_tests__read_json() {
    let body = "{\"result\":\"\u{0414}\u{0410}\"}";
    let result: String = read_value(
        &StringCodec,
        body.as_bytes(),
        Some(&MediaType::application_json()),
    )
    .unwrap();
    assert_eq!(result, body);
}

#[test]
fn string_http_message_converter_tests__read_json_api() {
    let body = "{\"result\":\"\u{0414}\u{0410}\"}";
    let ct = MediaType::new("application", "vnd.api.v1+json").unwrap();
    let result: String = read_value(&StringCodec, body.as_bytes(), Some(&ct)).unwrap();
    assert_eq!(result, body);
}

#[test]
fn string_http_message_converter_tests__write_json() {
    let body = "{\"føø\":\"bår\"}";
    let json = MediaType::application_json();
    let bytes = write_value(&StringCodec, body, &json).unwrap();
    assert_eq!(String::from_utf8(bytes.clone()).unwrap(), body);
    assert_eq!(StringCodec.content_type_for(&json), json);
    assert_eq!(bytes.len(), body.len());
}

#[test]
fn string_http_message_converter_tests__write_json_api() {
    let body = "{\"føø\":\"bår\"}";
    let content_type = MediaType::new("application", "vnd.api.v1+json").unwrap();
    let bytes = write_value(&StringCodec, body, &content_type).unwrap();
    assert_eq!(String::from_utf8(bytes.clone()).unwrap(), body);
    assert_eq!(StringCodec.content_type_for(&content_type), content_type);
    assert_eq!(bytes.len(), body.len());
}

#[test]
fn string_http_message_converter_tests__write_utf8() {
    let body = "H\u{00e9}llo W\u{00f6}rld";
    let ct = text_plain_utf8();
    let bytes = write_value(&StringCodec, body, &ct).unwrap();
    assert_eq!(String::from_utf8(bytes.clone()).unwrap(), body);
    assert_eq!(StringCodec.content_type_for(&ct), ct);
    assert_eq!(bytes.len(), body.len());
}

#[test]
fn form_http_message_converter_tests__can_read() {
    let form = MediaType::application_form_urlencoded();
    assert!(FormCodec.can_read(BodyKind::Object, None));
    assert!(FormCodec.can_read(BodyKind::Object, Some(&form)));
    assert!(!FormCodec.can_read(BodyKind::Text, None));
    assert!(!FormCodec.can_read(BodyKind::Text, Some(&form)));
}

#[test]
fn form_http_message_converter_tests__cannot_read_multipart() {
    for subtype in ["form-data", "mixed", "related"] {
        let mt = MediaType::new("multipart", subtype).unwrap();
        assert!(
            !FormCodec.can_read(BodyKind::Object, Some(&mt)),
            "multipart/{subtype}"
        );
    }
}
