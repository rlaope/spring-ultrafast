//! Port of Spring's `org.springframework.http.converter.json.JacksonJsonHttpMessageConverterTests`
//! against ultrafast's `JsonCodec` (serde_json). A Java bean is a serde struct, `Map`/`HashMap`
//! is `serde_json::Map`, and an unresolvable/generic type is `serde_json::Value`. Java writes a
//! `byte[]` as base64; serde has no base64 codec here, so the `bytes` property stays the base64
//! string `"AQI="` (the JSON text is the same either way).
#![allow(non_snake_case)]

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ultrafast_web::codec::{read_value, write_value};
use ultrafast_web::{BodyKind, HttpMessageCodec, JsonCodec, MediaType};

const BODY: &str = "{\"bytes\":\"AQI=\",\"array\":[\"Foo\",\"Bar\"],\"number\":42,\"string\":\"Foo\",\"bool\":true,\"fraction\":42.0}";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct MyBean {
    string: Option<String>,
    number: i32,
    fraction: f32,
    array: Vec<String>,
    bool: bool,
    bytes: Option<String>,
}

fn my_bean() -> MyBean {
    MyBean {
        string: Some("Foo".into()),
        number: 42,
        fraction: 42.0,
        array: vec!["Foo".into(), "Bar".into()],
        bool: true,
        bytes: Some("AQI=".into()),
    }
}

fn assert_my_bean(result: &MyBean) {
    assert_eq!(result.string.as_deref(), Some("Foo"));
    assert_eq!(result.number, 42);
    assert_eq!(result.fraction, 42.0);
    assert_eq!(result.array, ["Foo", "Bar"]);
    assert!(result.bool);
    assert_eq!(result.bytes.as_deref(), Some("AQI="));
}

fn json_ct() -> MediaType {
    MediaType::application_json()
}

fn write_str<T: Serialize + ?Sized>(value: &T) -> String {
    String::from_utf8(write_value(&JsonCodec, value, &json_ct()).unwrap()).unwrap()
}

fn assert_written_bean(result: &str) {
    assert!(result.contains("\"string\":\"Foo\""), "{result}");
    assert!(result.contains("\"number\":42"), "{result}");
    assert!(result.contains("fraction\":42.0"), "{result}");
    assert!(result.contains("\"array\":[\"Foo\",\"Bar\"]"), "{result}");
    assert!(result.contains("\"bool\":true"), "{result}");
    assert!(result.contains("\"bytes\":\"AQI=\""), "{result}");
}

#[test]
fn jackson_json_http_message_converter_tests__can_read() {
    let c = JsonCodec;
    assert!(c.can_read(BodyKind::Object, Some(&json_ct())));
    for cs in ["UTF-8", "US-ASCII", "ISO-8859-1"] {
        let mt = MediaType::with_charset("application", "json", cs).unwrap();
        assert!(c.can_read(BodyKind::Object, Some(&mt)), "charset {cs}");
    }
}

#[test]
fn jackson_json_http_message_converter_tests__can_read_and_write_microformats() {
    let mt = MediaType::new("application", "vnd.test-micro-type+json").unwrap();
    assert!(JsonCodec.can_read(BodyKind::Object, Some(&mt)));
    assert!(JsonCodec.can_write(BodyKind::Object, Some(&mt)));
}

#[test]
fn jackson_json_http_message_converter_tests__read_typed() {
    let result: MyBean = read_value(&JsonCodec, BODY.as_bytes(), Some(&json_ct())).unwrap();
    assert_my_bean(&result);
}

#[test]
fn jackson_json_http_message_converter_tests__read_untyped() {
    let result: Map<String, Value> =
        read_value(&JsonCodec, BODY.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(result.get("string"), Some(&json!("Foo")));
    assert_eq!(result.get("number"), Some(&json!(42)));
    assert_eq!(result.get("fraction").and_then(Value::as_f64), Some(42.0));
    assert_eq!(result.get("array"), Some(&json!(["Foo", "Bar"])));
    assert_eq!(result.get("bool"), Some(&json!(true)));
    assert_eq!(result.get("bytes"), Some(&json!("AQI=")));
}

#[test]
fn jackson_json_http_message_converter_tests__read_unresolable() {
    let result: Value = read_value(&JsonCodec, BODY.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(result["string"], json!("Foo"));
    assert_eq!(result["number"], json!(42));
    assert_eq!(result["fraction"].as_f64(), Some(42.0));
    assert_eq!(result["array"], json!(["Foo", "Bar"]));
    assert_eq!(result["bool"], json!(true));
    assert_eq!(result["bytes"], json!("AQI="));
}

#[test]
fn jackson_json_http_message_converter_tests__write() {
    let result = write_str(&my_bean());
    assert_written_bean(&result);
    assert_eq!(JsonCodec.content_type_for(&json_ct()), json_ct());
}

#[test]
fn jackson_json_http_message_converter_tests__write_with_base_type() {
    // Spring writes through the base type `MyBase`; the serialized properties are the bean's.
    let base: &dyn erased_serde::Serialize = &my_bean();
    let result = String::from_utf8(JsonCodec.write(base, &json_ct()).unwrap()).unwrap();
    assert_written_bean(&result);
}

#[test]
fn jackson_json_http_message_converter_tests__read_invalid_json() {
    let r: Result<MyBean, _> = read_value(&JsonCodec, b"FooBar", Some(&json_ct()));
    let err = r.unwrap_err();
    assert!(
        err.to_string()
            .starts_with("HttpMessageNotReadableException"),
        "{err}"
    );
}

#[test]
fn jackson_json_http_message_converter_tests__read_valid_json_with_unknown_property() {
    let body = "{\"string\":\"string\",\"unknownProperty\":\"value\"}";
    let result: MyBean = read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(result.string.as_deref(), Some("string"));
}

fn list_body() -> String {
    format!("[{BODY}]")
}

#[test]
fn jackson_json_http_message_converter_tests__read_and_write_generics() {
    let body = list_body();
    let results: Vec<MyBean> = read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(results.len(), 1);
    assert_my_bean(&results[0]);
    let written: Value = serde_json::from_str(&write_str(&results)).unwrap();
    assert_eq!(written, serde_json::from_str::<Value>(&body).unwrap());
}

#[test]
fn jackson_json_http_message_converter_tests__read_and_write_parameterized_type() {
    let body = list_body();
    let results: Vec<MyBean> = read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(results.len(), 1);
    assert_my_bean(&results[0]);
    let written: Value = serde_json::from_str(&write_str(&results)).unwrap();
    assert_eq!(written, serde_json::from_str::<Value>(&body).unwrap());
}

#[test]
fn jackson_json_http_message_converter_tests__write_parameterized_base_type() {
    let body = list_body();
    let results: Vec<MyBean> = read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(results.len(), 1);
    assert_my_bean(&results[0]);
    let as_base: Vec<&dyn erased_serde::Serialize> = results
        .iter()
        .map(|b| b as &dyn erased_serde::Serialize)
        .collect();
    let written: Value = serde_json::from_str(&write_str(&as_base)).unwrap();
    assert_eq!(written, serde_json::from_str::<Value>(&body).unwrap());
}

#[test]
fn jackson_json_http_message_converter_tests__write_sub_type() {
    let bean = MyBean {
        string: Some("Foo".into()),
        number: 42,
        ..MyBean::default()
    };
    let result = write_str(&bean);
    assert!(result.contains("\"string\":\"Foo\""), "{result}");
    assert!(result.contains("\"number\":42"), "{result}");
}

#[test]
fn jackson_json_http_message_converter_tests__write_sub_type_list() {
    let beans = vec![
        MyBean {
            string: Some("Foo".into()),
            number: 42,
            ..MyBean::default()
        },
        MyBean {
            string: Some("Bar".into()),
            number: 123,
            ..MyBean::default()
        },
    ];
    let result = write_str(&beans);
    assert!(result.contains("\"string\":\"Foo\""), "{result}");
    assert!(result.contains("\"number\":42"), "{result}");
    assert!(result.contains("\"string\":\"Bar\""), "{result}");
    assert!(result.contains("\"number\":123"), "{result}");
}

#[derive(Debug, Deserialize)]
struct BeanWithNoDefaultConstructor {
    property1: String,
    property2: String,
}

#[test]
fn jackson_json_http_message_converter_tests__read_with_no_default_constructor() {
    let body = "{\"property1\":\"foo\",\"property2\":\"bar\"}";
    let bean: BeanWithNoDefaultConstructor =
        read_value(&JsonCodec, body.as_bytes(), Some(&json_ct())).unwrap();
    assert_eq!(bean.property1, "foo");
    assert_eq!(bean.property2, "bar");
}

#[test]
fn jackson_json_http_message_converter_tests__read_ascii() {
    let body = "{\"foo\":\"bar\"}";
    let ct = MediaType::with_charset("application", "json", "US-ASCII").unwrap();
    let result: Map<String, Value> = read_value(&JsonCodec, body.as_bytes(), Some(&ct)).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result.get("foo"), Some(&json!("bar")));
}

#[test]
fn jackson_json_http_message_converter_tests__write_ascii() {
    let mut body = Map::new();
    body.insert("foo".into(), json!("bar"));
    let content_type = MediaType::with_charset("application", "json", "US-ASCII").unwrap();
    let bytes = write_value(&JsonCodec, &body, &content_type).unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), "{\"foo\":\"bar\"}");
    assert_eq!(JsonCodec.content_type_for(&content_type), content_type);
}
