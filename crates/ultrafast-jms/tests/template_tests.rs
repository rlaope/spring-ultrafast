//! Ported from `JmsMessagingTemplateTests` and `MappingJackson2MessageConverterTests`
//! (spring-jms, v7.0.11). Every template test runs on the in-memory broker; the
//! `*_rabbitmq` tests run the same flow against RabbitMQ (`AMQP_ADDR`, default localhost).
#![allow(non_snake_case)]

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ultrafast_jms::{
    AmqpBroker, Broker, Destination, InMemoryBroker, JmsError, JmsMessage, JsonJmsMessageConverter,
    MessagingTemplate,
};
use ultrafast_messaging::{HeaderValue, Message, MessageHeaders};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Person {
    name: String,
    age: u32,
}

fn q() -> Destination {
    Destination::queue(format!("t-{}", uuid_like()))
}

fn uuid_like() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

fn template() -> MessagingTemplate {
    let mut t = MessagingTemplate::new(Arc::new(InMemoryBroker::new()));
    t.set_receive_timeout(Duration::from_millis(200));
    t
}

fn text(s: &str) -> Message<bytes::Bytes> {
    Message::new(bytes::Bytes::from(s.to_string()), MessageHeaders::empty())
}

#[tokio::test]
async fn jms_messaging_template_tests__send() {
    let t = template();
    let d = q();
    t.send(&d, &text("hello")).await.unwrap();
    let got = t.receive(&d).await.unwrap().unwrap();
    assert_eq!(got.payload_str(), "hello");
}

#[tokio::test]
async fn jms_messaging_template_tests__send_name() {
    let t = template();
    let n = format!("n-{}", uuid_like());
    t.send_to(&n, &text("hello")).await.unwrap();
    assert!(t.receive_from(&n).await.unwrap().is_some());
}

#[tokio::test]
async fn jms_messaging_template_tests__send_default_destination() {
    let mut t = template();
    t.set_default_destination(q());
    t.send_default(&text("x")).await.unwrap();
    assert!(t.receive_default().await.unwrap().is_some());
}

#[tokio::test]
async fn jms_messaging_template_tests__send_default_destination_name() {
    let mut t = template();
    t.set_default_destination_name(&format!("dn-{}", uuid_like()))
        .unwrap();
    t.send_default(&text("x")).await.unwrap();
    assert!(t.receive_default().await.unwrap().is_some());
}

#[tokio::test]
async fn jms_messaging_template_tests__send_no_default_set() {
    let t = template();
    let e = t.send_default(&text("x")).await.unwrap_err();
    assert!(matches!(e, JmsError::IllegalState(_)), "{e:?}");
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_and_send_payload() {
    let t = template();
    let d = q();
    t.convert_and_send(&d, &"my Payload").await.unwrap();
    let got: Option<String> = t.receive_and_convert(&d).await.unwrap();
    assert_eq!(got.as_deref(), Some("my Payload"));
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_and_send_payload_name() {
    let t = template();
    let n = format!("cn-{}", uuid_like());
    t.convert_and_send_to(
        &n,
        &Person {
            name: "a".into(),
            age: 3,
        },
    )
    .await
    .unwrap();
    let got: Option<Person> = t
        .receive_and_convert(&Destination::queue(&n))
        .await
        .unwrap();
    assert_eq!(
        got,
        Some(Person {
            name: "a".into(),
            age: 3
        })
    );
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_and_send_default_destination() {
    let mut t = template();
    t.set_default_destination(q());
    t.convert_and_send_default(&"p").await.unwrap();
    let got: Option<String> = t.receive_and_convert_default().await.unwrap();
    assert_eq!(got.as_deref(), Some("p"));
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_and_send_no_default_set() {
    let t = template();
    let e = t.convert_and_send_default(&"p").await.unwrap_err();
    assert!(matches!(e, JmsError::IllegalState(_)), "{e:?}");
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_and_send_payload_and_headers() {
    let t = template();
    let d = q();
    t.convert_and_send_with_headers(
        &d,
        &"p",
        vec![("foo".into(), HeaderValue::Str("bar".into()))],
    )
    .await
    .unwrap();
    let got = t.receive(&d).await.unwrap().unwrap();
    assert_eq!(
        got.get_headers().get("foo"),
        Some(HeaderValue::Str("bar".into()))
    );
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_no_default_set() {
    let t = template();
    let e = t.receive_default().await.unwrap_err();
    assert!(matches!(e, JmsError::IllegalState(_)), "{e:?}");
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_selected() {
    let t = template();
    let d = q();
    t.convert_and_send_with_headers(&d, &"a", vec![("k".into(), HeaderValue::Int(1))])
        .await
        .unwrap();
    t.convert_and_send_with_headers(&d, &"b", vec![("k".into(), HeaderValue::Int(2))])
        .await
        .unwrap();
    let got = t.receive_selected(&d, "k = 2").await.unwrap().unwrap();
    assert!(got.payload_str().contains('b'));
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_selected_name() {
    let t = template();
    let n = format!("sn-{}", uuid_like());
    t.convert_and_send_with_headers(
        &Destination::queue(&n),
        &"a",
        vec![("k".into(), HeaderValue::Int(1))],
    )
    .await
    .unwrap();
    assert!(
        t.receive_selected_from(&n, "k = 9")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        t.receive_selected_from(&n, "k = 1")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_and_convert_with_conversion() {
    let t = template();
    let d = q();
    t.convert_and_send(
        &d,
        &Person {
            name: "z".into(),
            age: 9,
        },
    )
    .await
    .unwrap();
    let got: Person = t.receive_and_convert(&d).await.unwrap().unwrap();
    assert_eq!(got.age, 9);
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_and_convert_no_input() {
    let t = template();
    let got: Option<String> = t.receive_and_convert(&q()).await.unwrap();
    assert!(got.is_none());
}

#[tokio::test]
async fn jms_messaging_template_tests__receive_selected_and_convert_no_input() {
    let t = template();
    let got: Option<String> = t.receive_selected_and_convert(&q(), "k = 1").await.unwrap();
    assert!(got.is_none());
}

#[tokio::test]
async fn jms_messaging_template_tests__send_and_receive() {
    let broker = Arc::new(InMemoryBroker::new());
    let mut t = MessagingTemplate::new(broker.clone());
    t.set_receive_timeout(Duration::from_secs(3));
    let d = q();
    let echo = {
        let broker = broker.clone();
        let d = d.clone();
        tokio::spawn(async move {
            let req = broker
                .receive(&d, None, Duration::from_secs(3))
                .await
                .unwrap()
                .unwrap();
            broker.ack(&req).await.unwrap();
            let mut reply = JmsMessage::text("pong");
            reply.correlation_id = req.message.correlation_id.clone();
            broker
                .send(req.message.reply_to.as_ref().unwrap(), &reply)
                .await
                .unwrap();
        })
    };
    let got = t
        .send_and_receive(&d, &text("ping"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.payload_str(), "pong");
    echo.await.unwrap();
}

#[tokio::test]
async fn jms_messaging_template_tests__send_and_receive_no_default_set() {
    let t = template();
    let e = t.send_and_receive_default(&text("x")).await.unwrap_err();
    assert!(matches!(e, JmsError::IllegalState(_)), "{e:?}");
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_send_and_receive_payload_with_destination() {
    let broker = Arc::new(InMemoryBroker::new());
    let mut t = MessagingTemplate::new(broker.clone());
    t.set_receive_timeout(Duration::from_secs(3));
    let d = q();
    let responder = {
        let broker = broker.clone();
        let d = d.clone();
        tokio::spawn(async move {
            let req = broker
                .receive(&d, None, Duration::from_secs(3))
                .await
                .unwrap()
                .unwrap();
            let mut reply = JmsMessage::text("\"reply\"");
            reply.correlation_id = req.message.correlation_id.clone();
            reply.set_string_property("contentType", "application/json");
            broker
                .send(req.message.reply_to.as_ref().unwrap(), &reply)
                .await
                .unwrap();
        })
    };
    let got: Option<String> = t.convert_send_and_receive(&d, &"request").await.unwrap();
    assert_eq!(got.as_deref(), Some("reply"));
    responder.await.unwrap();
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_destination_resolution_exception_on_send() {
    let t = template();
    let e = t.send_to("", &text("x")).await.unwrap_err();
    assert!(matches!(e, JmsError::DestinationResolution(_)), "{e:?}");
}

#[tokio::test]
async fn jms_messaging_template_tests__convert_destination_resolution_exception_on_receive() {
    let t = template();
    let e = t.receive_from("").await.unwrap_err();
    assert!(matches!(e, JmsError::DestinationResolution(_)), "{e:?}");
}

// ---- MappingJackson2MessageConverterTests (serde JSON) ----

#[test]
fn mapping_jackson2_message_converter_tests__to_bytes_message() {
    let mut c = JsonJmsMessageConverter::new();
    c.set_target_type(ultrafast_jms::JmsMessageType::Bytes);
    let m = c
        .to_message(&Person {
            name: "n".into(),
            age: 1,
        })
        .unwrap();
    assert!(matches!(m.body, ultrafast_jms::JmsBody::Bytes(_)));
    let back: Person = c.from_message(&m).unwrap();
    assert_eq!(back.name, "n");
}

#[test]
fn mapping_jackson2_message_converter_tests__from_bytes_message() {
    let c = JsonJmsMessageConverter::new();
    let m = JmsMessage::bytes(br#"{"name":"x","age":2}"#.to_vec());
    assert_eq!(c.from_message::<Person>(&m).unwrap().age, 2);
}

#[test]
fn mapping_jackson2_message_converter_tests__to_text_message_with_object() {
    let c = JsonJmsMessageConverter::new();
    let m = c
        .to_message(&Person {
            name: "n".into(),
            age: 1,
        })
        .unwrap();
    assert_eq!(m.get_text(), Some(r#"{"name":"n","age":1}"#));
}

#[test]
fn mapping_jackson2_message_converter_tests__to_text_message_with_map() {
    let c = JsonJmsMessageConverter::new();
    let mut map = std::collections::BTreeMap::new();
    map.insert("foo", "bar");
    let m = c.to_message(&map).unwrap();
    assert_eq!(m.get_text(), Some(r#"{"foo":"bar"}"#));
}

#[test]
fn mapping_jackson2_message_converter_tests__from_text_message() {
    let c = JsonJmsMessageConverter::new();
    let m = JmsMessage::text(r#"{"name":"x","age":5}"#);
    assert_eq!(
        c.from_message::<Person>(&m).unwrap(),
        Person {
            name: "x".into(),
            age: 5
        }
    );
}

#[test]
fn mapping_jackson2_message_converter_tests__from_text_message_with_unknown_property() {
    let c = JsonJmsMessageConverter::new();
    let m = JmsMessage::text(r#"{"name":"x","age":5,"unknown":true}"#);
    assert_eq!(c.from_message::<Person>(&m).unwrap().age, 5);
}

#[test]
fn mapping_jackson2_message_converter_tests__from_text_message_as_object() {
    let c = JsonJmsMessageConverter::new();
    let m = JmsMessage::text(r#"{"name":"x","age":5}"#);
    let v: serde_json::Value = c.from_message(&m).unwrap();
    assert_eq!(v["name"], "x");
}

#[test]
fn mapping_jackson2_message_converter_tests__from_text_message_as_map() {
    let c = JsonJmsMessageConverter::new();
    let m = JmsMessage::text(r#"{"a":"b"}"#);
    let v: std::collections::HashMap<String, String> = c.from_message(&m).unwrap();
    assert_eq!(v["a"], "b");
}

#[test]
fn mapping_jackson2_message_converter_tests__from_text_message_trusted() {
    let mut c = JsonJmsMessageConverter::new();
    c.set_type_id_property_name("typeId");
    c.set_type_id::<Person>("person");
    let m = c
        .to_message(&Person {
            name: "n".into(),
            age: 1,
        })
        .unwrap();
    assert_eq!(c.type_id_of(&m).as_deref(), Some("person"));
}

// ---- RabbitMQ ----

fn amqp_addr() -> String {
    std::env::var("AMQP_ADDR").unwrap_or_else(|_| "amqp://127.0.0.1:5672/%2f".into())
}

#[tokio::test]
#[ignore = "needs RabbitMQ: set AMQP_ADDR, run with --include-ignored"]
async fn rabbitmq_send_receive_convert() {
    let b = AmqpBroker::connect(&amqp_addr())
        .await
        .expect("RabbitMQ must be running (AMQP_ADDR)");
    let mut t = MessagingTemplate::new(Arc::new(b));
    t.set_receive_timeout(Duration::from_secs(3));
    let d = q();
    t.convert_and_send_with_headers(
        &d,
        &Person {
            name: "r".into(),
            age: 7,
        },
        vec![("k".into(), HeaderValue::Int(2))],
    )
    .await
    .unwrap();
    assert!(t.receive_selected(&d, "k = 1").await.unwrap().is_none());
    let got = t.receive_selected(&d, "k = 2").await.unwrap().unwrap();
    assert_eq!(got.get_headers().get("k"), Some(HeaderValue::Int(2)));
}

#[tokio::test]
#[ignore = "needs RabbitMQ: set AMQP_ADDR, run with --include-ignored"]
async fn rabbitmq_send_and_receive_with_temp_reply_queue() {
    let b = Arc::new(
        AmqpBroker::connect(&amqp_addr())
            .await
            .expect("RabbitMQ must be running"),
    );
    let mut t = MessagingTemplate::new(b.clone());
    t.set_receive_timeout(Duration::from_secs(5));
    let d = q();
    let echo = {
        let b = b.clone();
        let d = d.clone();
        tokio::spawn(async move {
            let req = b
                .receive(&d, None, Duration::from_secs(5))
                .await
                .unwrap()
                .unwrap();
            b.ack(&req).await.unwrap();
            let mut reply = JmsMessage::text("pong");
            reply.correlation_id = req.message.correlation_id.clone();
            b.send(req.message.reply_to.as_ref().unwrap(), &reply)
                .await
                .unwrap();
        })
    };
    let got = t
        .send_and_receive(&d, &text("ping"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got.payload_str(), "pong");
    echo.await.unwrap();
}
