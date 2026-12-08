//! Port of Spring's `org.springframework.http.codec.EncoderHttpMessageWriterTests` against
//! ultrafast's codec layer: Spring's `EncoderHttpMessageWriter` wraps an `Encoder` and picks the
//! response `Content-Type` (negotiated type, else the encoder's default, plus the default
//! charset). In ultrafast that is a `HttpMessageCodec` — `supported_media_types` (writable types),
//! `can_write`, and `content_type_for` (the `Content-Type` written for the selected type).
#![allow(non_snake_case)]

use ultrafast_web::codec::DeserializeSink;
use ultrafast_web::{
    BodyKind, CodecError, HttpMessageCodec, HttpMessageCodecs, MediaType, StringCodec, codec,
};

/// Spring's mocked `Encoder` configured with fixed encodable mime types.
struct ConfiguredEncoder(Vec<MediaType>);

impl HttpMessageCodec for ConfiguredEncoder {
    fn supported_media_types(&self) -> Vec<MediaType> {
        self.0.clone()
    }
    fn reads(&self, _kind: BodyKind) -> bool {
        false
    }
    fn writes(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Text
    }
    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        StringCodec.write(value, media)
    }
    fn read(
        &self,
        _body: &[u8],
        _ct: Option<&MediaType>,
        _sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        Err(CodecError::NotReadable("write-only".into()))
    }
}

fn text_xml() -> MediaType {
    MediaType::text_xml()
}

#[test]
fn encoder_http_message_writer_tests__get_writable_media_types() {
    let mut codecs = HttpMessageCodecs::empty();
    codecs.add(std::sync::Arc::new(ConfiguredEncoder(vec![
        MediaType::text_html(),
        text_xml(),
    ])));
    assert_eq!(
        codecs.producible_media_types(BodyKind::Text),
        vec![MediaType::text_html(), text_xml()]
    );
}

#[test]
fn encoder_http_message_writer_tests__can_write() {
    let writer = ConfiguredEncoder(vec![MediaType::text_html()]);
    assert!(writer.can_write(BodyKind::Text, Some(&MediaType::text_html())));
    assert!(!writer.can_write(BodyKind::Text, Some(&text_xml())));
}

#[test]
fn encoder_http_message_writer_tests__use_negotiated_media_type() {
    // A codec without default charset handling writes the negotiated type unchanged.
    let writer = ConfiguredEncoder(vec![MediaType::text_plain()]);
    assert_eq!(
        writer.content_type_for(&MediaType::text_plain()),
        MediaType::text_plain()
    );
}

#[test]
fn encoder_http_message_writer_tests__use_negotiated_media_type_charset() {
    let negotiated = MediaType::with_charset("text", "html", "ISO-8859-1").unwrap();
    assert_eq!(StringCodec.content_type_for(&negotiated), negotiated);
}

#[test]
fn encoder_http_message_writer_tests__use_default_media_type_charset() {
    assert_eq!(
        StringCodec.content_type_for(&MediaType::text_html()),
        MediaType::with_charset("text", "html", "UTF-8").unwrap()
    );
}

#[test]
fn encoder_http_message_writer_tests__set_content_length_for_mono_body() {
    let bytes = codec::write_value(&StringCodec, "body", &MediaType::text_plain()).unwrap();
    assert_eq!(bytes.len(), 4);
}

#[test]
fn encoder_http_message_writer_tests__empty_body_written() {
    let bytes = codec::write_value(&StringCodec, "", &MediaType::text_plain()).unwrap();
    assert!(bytes.is_empty());
}
