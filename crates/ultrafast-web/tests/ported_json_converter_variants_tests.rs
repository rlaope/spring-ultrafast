//! Ports of Spring's other JSON converter test classes — `MappingJackson2HttpMessageConverterTests`,
//! `GsonHttpMessageConverterTests` and `JsonbHttpMessageConverterTests` — against ultrafast's one
//! JSON codec, `JsonCodec` (serde_json), which replaces all three converters. Jackson writes
//! `byte[]` as base64 (kept here as the `"AQI="` string); Gson and JSON-B write it as a number
//! array, which is serde's encoding of `Vec<u8>`.
#![allow(non_snake_case)]

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ultrafast_web::codec::{read_value, write_value};
use ultrafast_web::{BodyKind, HttpMessageCodec, JsonCodec, MediaType};

fn json_ct() -> MediaType {
    MediaType::application_json()
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> T {
    read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap()
}

fn write_str<T: Serialize + ?Sized>(value: &T) -> String {
    String::from_utf8(write_value(&JsonCodec, value, &json_ct()).unwrap()).unwrap()
}

fn assert_contains_all(result: &str, parts: &[&str]) {
    for p in parts {
        assert!(result.contains(p), "{result} should contain {p}");
    }
}

fn assert_same_json(written: &str, expected: &str) {
    assert_eq!(
        serde_json::from_str::<Value>(written).unwrap(),
        serde_json::from_str::<Value>(expected).unwrap()
    );
}

fn assert_can_read_and_write_microformats() {
    let mt = MediaType::new("application", "vnd.test-micro-type+json").unwrap();
    assert!(JsonCodec.can_read(BodyKind::Object, Some(&mt)));
    assert!(JsonCodec.can_write(BodyKind::Object, Some(&mt)));
}

fn assert_read_invalid_json() {
    let r: Result<Value, _> = read_value(&JsonCodec, b"FooBar", Some(&json_ct()));
    let err = r.unwrap_err();
    assert!(
        err.to_string()
            .starts_with("HttpMessageNotReadableException"),
        "{err}"
    );
}

// ---------------------------------------------------------------- Jackson 2 (base64 bytes)

const JACKSON_BODY: &str = "{\"bytes\":\"AQI=\",\"array\":[\"Foo\",\"Bar\"],\"number\":42,\"string\":\"Foo\",\"bool\":true,\"fraction\":42.0}";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct JacksonBean {
    string: Option<String>,
    number: i32,
    fraction: f32,
    array: Vec<String>,
    bool: bool,
    bytes: Option<String>,
}

fn jackson_bean() -> JacksonBean {
    JacksonBean {
        string: Some("Foo".into()),
        number: 42,
        fraction: 42.0,
        array: vec!["Foo".into(), "Bar".into()],
        bool: true,
        bytes: Some("AQI=".into()),
    }
}

const JACKSON_WRITTEN: &[&str] = &[
    "\"string\":\"Foo\"",
    "\"number\":42",
    "fraction\":42.0",
    "\"array\":[\"Foo\",\"Bar\"]",
    "\"bool\":true",
    "\"bytes\":\"AQI=\"",
];

#[test]
fn mapping_jackson2_http_message_converter_tests__can_read() {
    assert!(JsonCodec.can_read(
        BodyKind::Object,
        Some(&MediaType::new("application", "json").unwrap())
    ));
    for cs in ["UTF-8", "US-ASCII", "ISO-8859-1"] {
        let mt = MediaType::with_charset("application", "json", cs).unwrap();
        assert!(
            JsonCodec.can_read(BodyKind::Object, Some(&mt)),
            "charset {cs}"
        );
    }
}

#[test]
fn mapping_jackson2_http_message_converter_tests__can_read_and_write_microformats() {
    assert_can_read_and_write_microformats();
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_typed() {
    let result: JacksonBean = read(JACKSON_BODY);
    assert_eq!(result, jackson_bean());
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_untyped() {
    let result: Map<String, Value> = read(JACKSON_BODY);
    assert_eq!(result.get("string"), Some(&json!("Foo")));
    assert_eq!(result.get("number"), Some(&json!(42)));
    assert_eq!(result.get("fraction").and_then(Value::as_f64), Some(42.0));
    assert_eq!(result.get("array"), Some(&json!(["Foo", "Bar"])));
    assert_eq!(result.get("bool"), Some(&json!(true)));
    assert_eq!(result.get("bytes"), Some(&json!("AQI=")));
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write() {
    assert_contains_all(&write_str(&jackson_bean()), JACKSON_WRITTEN);
    assert_eq!(JsonCodec.content_type_for(&json_ct()), json_ct());
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write_with_base_type() {
    let base: &dyn erased_serde::Serialize = &jackson_bean();
    let result = String::from_utf8(JsonCodec.write(base, &json_ct()).unwrap()).unwrap();
    assert_contains_all(&result, JACKSON_WRITTEN);
    assert_eq!(JsonCodec.content_type_for(&json_ct()), json_ct());
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_invalid_json() {
    assert_read_invalid_json();
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_valid_json_with_unknown_property() {
    let result: JacksonBean = read("{\"string\":\"string\",\"unknownProperty\":\"value\"}");
    assert_eq!(result.string.as_deref(), Some("string"));
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_and_write_generics() {
    let body = format!("[{JACKSON_BODY}]");
    let results: Vec<JacksonBean> = read(&body);
    assert_eq!(results, vec![jackson_bean()]);
    assert_same_json(&write_str(&results), &body);
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_and_write_parameterized_type() {
    let body = format!("[{JACKSON_BODY}]");
    let results: Vec<JacksonBean> = read(&body);
    assert_eq!(results, vec![jackson_bean()]);
    assert_same_json(&write_str(&results), &body);
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write_parameterized_base_type() {
    let body = format!("[{JACKSON_BODY}]");
    let results: Vec<JacksonBean> = read(&body);
    assert_eq!(results, vec![jackson_bean()]);
    let as_base: Vec<&dyn erased_serde::Serialize> = results
        .iter()
        .map(|b| b as &dyn erased_serde::Serialize)
        .collect();
    assert_same_json(&write_str(&as_base), &body);
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write_sub_type() {
    let bean = JacksonBean {
        string: Some("Foo".into()),
        number: 42,
        ..JacksonBean::default()
    };
    assert_contains_all(&write_str(&bean), &["\"string\":\"Foo\"", "\"number\":42"]);
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write_sub_type_list() {
    let beans = vec![
        JacksonBean {
            string: Some("Foo".into()),
            number: 42,
            ..JacksonBean::default()
        },
        JacksonBean {
            string: Some("Bar".into()),
            number: 123,
            ..JacksonBean::default()
        },
    ];
    assert_contains_all(
        &write_str(&beans),
        &[
            "\"string\":\"Foo\"",
            "\"number\":42",
            "\"string\":\"Bar\"",
            "\"number\":123",
        ],
    );
}

#[derive(Debug, Deserialize)]
struct BeanWithNoDefaultConstructor {
    property1: String,
    property2: String,
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_with_no_default_constructor() {
    let bean: BeanWithNoDefaultConstructor = read("{\"property1\":\"foo\",\"property2\":\"bar\"}");
    assert_eq!(bean.property1, "foo");
    assert_eq!(bean.property2, "bar");
}

#[test]
fn mapping_jackson2_http_message_converter_tests__read_ascii() {
    let ct = MediaType::with_charset("application", "json", "US-ASCII").unwrap();
    let result: Map<String, Value> =
        read_value(&JsonCodec, b"{\"foo\":\"bar\"}", Some(&ct)).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result.get("foo"), Some(&json!("bar")));
}

#[test]
fn mapping_jackson2_http_message_converter_tests__write_ascii() {
    let mut body = Map::new();
    body.insert("foo".into(), json!("bar"));
    let content_type = MediaType::with_charset("application", "json", "US-ASCII").unwrap();
    let bytes = write_value(&JsonCodec, &body, &content_type).unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), "{\"foo\":\"bar\"}");
    assert_eq!(JsonCodec.content_type_for(&content_type), content_type);
}

// ---------------------------------------------------------------- Gson / JSON-B (array bytes)

const ARRAY_BODY: &str = "{\"bytes\":[1,2],\"array\":[\"Foo\",\"Bar\"],\"number\":42,\"string\":\"Foo\",\"bool\":true,\"fraction\":42.0}";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ArrayBytesBean {
    string: Option<String>,
    number: i32,
    fraction: f32,
    array: Vec<String>,
    bool: bool,
    bytes: Vec<u8>,
}

fn array_bean() -> ArrayBytesBean {
    ArrayBytesBean {
        string: Some("Foo".into()),
        number: 42,
        fraction: 42.0,
        array: vec!["Foo".into(), "Bar".into()],
        bool: true,
        bytes: vec![1, 2],
    }
}

fn check_can_read() {
    let mt = MediaType::new("application", "json").unwrap();
    assert!(JsonCodec.can_read(BodyKind::Object, Some(&mt)));
}

fn check_can_write() {
    let mt = MediaType::new("application", "json").unwrap();
    assert!(JsonCodec.can_write(BodyKind::Object, Some(&mt)));
}

fn check_read_typed() {
    let result: ArrayBytesBean = read(ARRAY_BODY);
    assert_eq!(result, array_bean());
}

fn check_read_untyped() {
    let result: Map<String, Value> = read(ARRAY_BODY);
    assert_eq!(result.get("string"), Some(&json!("Foo")));
    assert_eq!(result.get("number").and_then(Value::as_i64), Some(42));
    assert_eq!(result.get("fraction").and_then(Value::as_f64), Some(42.0));
    assert_eq!(result.get("array"), Some(&json!(["Foo", "Bar"])));
    assert_eq!(result.get("bool"), Some(&json!(true)));
    let bytes: Vec<u8> = result["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_u64().unwrap() as u8)
        .collect();
    assert_eq!(bytes, [1, 2]);
}

fn check_read_and_write_list() {
    let body = format!("[{ARRAY_BODY}]");
    let results: Vec<ArrayBytesBean> = read(&body);
    assert_eq!(results, vec![array_bean()]);
    assert_same_json(&write_str(&results), &body);
}

fn check_write_parameterized_base_type() {
    let body = format!("[{ARRAY_BODY}]");
    let results: Vec<ArrayBytesBean> = read(&body);
    assert_eq!(results, vec![array_bean()]);
    let as_base: Vec<&dyn erased_serde::Serialize> = results
        .iter()
        .map(|b| b as &dyn erased_serde::Serialize)
        .collect();
    assert_same_json(&write_str(&as_base), &body);
}

#[test]
fn gson_http_message_converter_tests__can_read() {
    check_can_read();
    // `Map.class` is an untyped object read: the same media type check applies.
    assert!(read::<Map<String, Value>>("{}").is_empty());
}

#[test]
fn gson_http_message_converter_tests__can_write() {
    check_can_write();
}

#[test]
fn gson_http_message_converter_tests__can_read_and_write_microformats() {
    assert_can_read_and_write_microformats();
}

#[test]
fn gson_http_message_converter_tests__read_typed() {
    check_read_typed();
}

#[test]
fn gson_http_message_converter_tests__read_untyped() {
    check_read_untyped();
}

#[test]
fn gson_http_message_converter_tests__read_invalid_json() {
    assert_read_invalid_json();
}

#[test]
fn gson_http_message_converter_tests__read_and_write_generics() {
    check_read_and_write_list();
}

#[test]
fn gson_http_message_converter_tests__read_and_write_parameterized_type() {
    check_read_and_write_list();
}

#[test]
fn gson_http_message_converter_tests__write_parameterized_base_type() {
    check_write_parameterized_base_type();
}

#[test]
fn jsonb_http_message_converter_tests__can_read() {
    check_can_read();
    assert!(read::<Map<String, Value>>("{}").is_empty());
}

#[test]
fn jsonb_http_message_converter_tests__can_write() {
    check_can_write();
}

#[test]
fn jsonb_http_message_converter_tests__can_read_and_write_microformats() {
    assert_can_read_and_write_microformats();
}

#[test]
fn jsonb_http_message_converter_tests__read_typed() {
    check_read_typed();
}

#[test]
fn jsonb_http_message_converter_tests__read_untyped() {
    check_read_untyped();
}

#[test]
fn jsonb_http_message_converter_tests__read_invalid_json() {
    assert_read_invalid_json();
}

#[test]
fn jsonb_http_message_converter_tests__read_and_write_generics() {
    check_read_and_write_list();
}

#[test]
fn jsonb_http_message_converter_tests__read_and_write_parameterized_type() {
    check_read_and_write_list();
}

#[test]
fn jsonb_http_message_converter_tests__write_parameterized_base_type() {
    check_write_parameterized_base_type();
}
