//! Ports of the non-streaming parts of Spring's reactive JSON codec tests —
//! `JacksonJsonDecoderTests`, `Jackson2JsonDecoderTests`, `JacksonJsonEncoderTests` and
//! `Jackson2JsonEncoderTests` — against ultrafast's `JsonCodec`. A `Flux` of decoded elements is a
//! JSON array read into a `Vec`, a `Mono<List<T>>` is the same `Vec`, and a non-streaming encode
//! of a `Flux` is the whole JSON array (Spring emits it as `[`, elements and `]` chunks; the
//! assertions below compare the joined chunks).
#![allow(non_snake_case)]

use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ultrafast_web::codec::{read_value, write_value};
use ultrafast_web::{BodyKind, HttpMessageCodec, JsonCodec, MediaType};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Pojo {
    foo: String,
    bar: String,
}

fn pojo(foo_value: &str, bar_value: &str) -> Pojo {
    Pojo {
        foo: foo_value.into(),
        bar: bar_value.into(),
    }
}

fn json_ct() -> MediaType {
    MediaType::application_json()
}

fn decode<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, String> {
    read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).map_err(|e| e.to_string())
}

fn encode<T: Serialize + ?Sized>(value: &T, mt: &MediaType) -> String {
    String::from_utf8(write_value(&JsonCodec, value, mt).unwrap()).unwrap()
}

// ------------------------------------------------------------------ decoder behaviour

fn check_decode() {
    let input = "[{\"bar\":\"b1\",\"foo\":\"f1\"},{\"bar\":\"b2\",\"foo\":\"f2\"}]";
    let result: Vec<Pojo> = decode(input).unwrap();
    assert_eq!(result, vec![pojo("f1", "b1"), pojo("f2", "b2")]);
}

fn check_decode_empty_array() {
    let result: Vec<Pojo> = decode("[]").unwrap();
    assert!(result.is_empty());
}

fn check_invalid_data() {
    let err = decode::<Pojo>("{\"foofoo\": \"foofoo\", \"barbar\": \"barbar\"").unwrap_err();
    assert!(err.starts_with("HttpMessageNotReadableException"), "{err}");
}

fn check_decode_with_null_literal() {
    let result: Option<Pojo> = decode("null").unwrap();
    assert!(result.is_none());
}

#[derive(Debug, Deserialize)]
struct BeanWithNoDefaultConstructor {
    property1: String,
    property2: String,
}

fn check_no_default_constructor() {
    let o: BeanWithNoDefaultConstructor =
        decode("{\"property1\":\"foo\",\"property2\":\"bar\"}").unwrap();
    assert_eq!(o.property1, "foo");
    assert_eq!(o.property2, "bar");
}

fn check_codec_exception() {
    assert!(decode::<Vec<BeanWithNoDefaultConstructor>>("[").is_err());
}

/// Spring registers a custom `StdDeserializer<TestObject>` that reads `test` from the tree.
#[derive(Debug)]
struct TestObject {
    test: i32,
}

impl<'de> Deserialize<'de> for TestObject {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = TestObject;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object with `test`")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TestObject, A::Error> {
                let mut test = None;
                while let Some(k) = map.next_key::<String>()? {
                    let v: Value = map.next_value()?;
                    if k == "test" {
                        test = v.as_i64().map(|n| n as i32);
                    }
                }
                test.map(|test| TestObject { test })
                    .ok_or_else(|| de::Error::missing_field("test"))
            }
        }
        d.deserialize_map(V)
    }
}

fn check_custom_deserializer() {
    let o: TestObject = decode("{\"test\": 1}").unwrap();
    assert_eq!(o.test, 1);
}

fn check_decode_ascii() {
    let ct = MediaType::parse_media_type("application/json; charset=us-ascii").unwrap();
    let result: Map<String, Value> =
        read_value(&JsonCodec, b"{\"foo\":\"bar\"}", Some(&ct)).unwrap();
    assert_eq!(result.get("foo"), Some(&Value::from("bar")));
}

#[test]
fn jackson_json_decoder_tests__decode() {
    check_decode();
}

#[test]
fn jackson_json_decoder_tests__decode_to_mono() {
    check_decode();
}

#[test]
fn jackson_json_decoder_tests__decode_empty_array_to_flux() {
    check_decode_empty_array();
}

#[test]
fn jackson_json_decoder_tests__invalid_data() {
    check_invalid_data();
}

#[test]
fn jackson_json_decoder_tests__decode_with_null_literal() {
    check_decode_with_null_literal();
}

#[test]
fn jackson_json_decoder_tests__no_default_constructor() {
    check_no_default_constructor();
}

#[test]
fn jackson_json_decoder_tests__codec_exception() {
    check_codec_exception();
}

#[test]
fn jackson_json_decoder_tests__custom_deserializer() {
    check_custom_deserializer();
}

#[test]
fn jackson_json_decoder_tests__decode_ascii() {
    check_decode_ascii();
}

#[test]
fn jackson2_json_decoder_tests__decode() {
    check_decode();
}

#[test]
fn jackson2_json_decoder_tests__decode_to_mono() {
    check_decode();
}

#[test]
fn jackson2_json_decoder_tests__decode_empty_array_to_flux() {
    check_decode_empty_array();
}

#[test]
fn jackson2_json_decoder_tests__invalid_data() {
    check_invalid_data();
}

#[test]
fn jackson2_json_decoder_tests__decode_with_null_literal() {
    check_decode_with_null_literal();
}

#[test]
fn jackson2_json_decoder_tests__no_default_constructor() {
    check_no_default_constructor();
}

#[test]
fn jackson2_json_decoder_tests__codec_exception() {
    check_codec_exception();
}

#[test]
fn jackson2_json_decoder_tests__custom_deserializer() {
    check_custom_deserializer();
}

#[test]
fn jackson2_json_decoder_tests__decode_ascii() {
    check_decode_ascii();
}

// ------------------------------------------------------------------ encoder behaviour

fn check_encode_non_stream() {
    let input = vec![
        pojo("foo", "bar"),
        pojo("foofoo", "barbar"),
        pojo("foofoofoo", "barbarbar"),
    ];
    let expected = [
        "[{\"foo\":\"foo\",\"bar\":\"bar\"}",
        ",{\"foo\":\"foofoo\",\"bar\":\"barbar\"}",
        ",{\"foo\":\"foofoofoo\",\"bar\":\"barbarbar\"}",
        "]",
    ]
    .concat();
    assert_eq!(encode(&input, &json_ct()), expected);
}

fn check_encode_non_stream_empty() {
    let input: Vec<Pojo> = Vec::new();
    assert_eq!(encode(&input, &json_ct()), ["[", "]"].concat());
}

/// Spring: `@JsonTypeInfo(use = NAME, property = "type")` on `ParentClass` with subtypes
/// `Foo` / `Bar`; serde's internally tagged enum gives the same JSON.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ParentClass {
    Foo,
    Bar,
}

fn check_encode_with_type() {
    let input = vec![ParentClass::Foo, ParentClass::Bar];
    assert_eq!(
        encode(&input, &json_ct()),
        ["[{\"type\":\"foo\"}", ",{\"type\":\"bar\"}", "]"].concat()
    );
}

fn check_encode_ascii() {
    let mt = MediaType::with_charset("application", "json", "US-ASCII").unwrap();
    assert_eq!(
        encode(&pojo("foo", "bar"), &mt),
        "{\"foo\":\"foo\",\"bar\":\"bar\"}"
    );
    assert!(JsonCodec.can_write(BodyKind::Object, Some(&mt)));
}

#[test]
fn jackson_json_encoder_tests__encode_non_stream() {
    check_encode_non_stream();
}

#[test]
fn jackson_json_encoder_tests__encode_non_stream_empty() {
    check_encode_non_stream_empty();
}

#[test]
fn jackson_json_encoder_tests__encode_with_type() {
    check_encode_with_type();
}

#[test]
fn jackson_json_encoder_tests__encode_ascii() {
    check_encode_ascii();
}

#[test]
fn jackson2_json_encoder_tests__encode_non_stream() {
    check_encode_non_stream();
}

#[test]
fn jackson2_json_encoder_tests__encode_non_stream_empty() {
    check_encode_non_stream_empty();
}

#[test]
fn jackson2_json_encoder_tests__encode_with_type() {
    check_encode_with_type();
}

#[test]
fn jackson2_json_encoder_tests__encode_ascii() {
    check_encode_ascii();
}
