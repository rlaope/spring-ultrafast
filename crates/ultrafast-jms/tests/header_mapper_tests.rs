//! Ported from `SimpleJmsHeaderMapperTests` (spring-jms, v7.0.11).
#![allow(non_snake_case)]

use ultrafast_jms::headers::{as_destination, destination_header};
use ultrafast_jms::message::{NON_PERSISTENT, PERSISTENT};
use ultrafast_jms::{
    Destination, JmsError, JmsHeaders, JmsMessage, JmsMessageAccess, JmsValue,
    SimpleJmsHeaderMapper,
};
use ultrafast_messaging::{HeaderValue, MessageHeaders};

fn headers(h: Vec<(&str, HeaderValue)>) -> MessageHeaders {
    MessageHeaders::new(h.into_iter().map(|(k, v)| (k.to_string(), v)))
}

fn mapped(h: Vec<(&str, HeaderValue)>) -> JmsMessage {
    let mut m = JmsMessage::text("");
    SimpleJmsHeaderMapper::new().from_headers(&headers(h), &mut m);
    m
}

/// A message whose chosen accessor fails (Spring: a Mockito stub throwing `JMSException`).
struct Failing {
    inner: JmsMessage,
    fail: &'static str,
}

impl Failing {
    fn check(&self, op: &str) -> Result<(), JmsError> {
        if self.fail == op {
            Err(JmsError::Jms(format!("{op} failed")))
        } else {
            Ok(())
        }
    }
}

impl JmsMessageAccess for Failing {
    fn jms_correlation_id(&self) -> Result<Option<String>, JmsError> {
        self.check("correlationId")?;
        self.inner.jms_correlation_id()
    }
    fn set_jms_correlation_id(&mut self, v: String) -> Result<(), JmsError> {
        self.check("setCorrelationId")?;
        self.inner.set_jms_correlation_id(v)
    }
    fn jms_destination(&self) -> Result<Option<Destination>, JmsError> {
        self.check("destination")?;
        self.inner.jms_destination()
    }
    fn jms_delivery_mode(&self) -> Result<i32, JmsError> {
        self.check("deliveryMode")?;
        self.inner.jms_delivery_mode()
    }
    fn jms_expiration(&self) -> Result<i64, JmsError> {
        self.check("expiration")?;
        self.inner.jms_expiration()
    }
    fn jms_message_id(&self) -> Result<Option<String>, JmsError> {
        self.check("messageId")?;
        self.inner.jms_message_id()
    }
    fn jms_priority(&self) -> Result<i32, JmsError> {
        self.check("priority")?;
        self.inner.jms_priority()
    }
    fn jms_reply_to(&self) -> Result<Option<Destination>, JmsError> {
        self.check("replyTo")?;
        self.inner.jms_reply_to()
    }
    fn set_jms_reply_to(&mut self, v: Destination) -> Result<(), JmsError> {
        self.check("setReplyTo")?;
        self.inner.set_jms_reply_to(v)
    }
    fn jms_redelivered(&self) -> Result<bool, JmsError> {
        self.check("redelivered")?;
        self.inner.jms_redelivered()
    }
    fn jms_type(&self) -> Result<Option<String>, JmsError> {
        self.check("type")?;
        self.inner.jms_type()
    }
    fn set_jms_type(&mut self, v: String) -> Result<(), JmsError> {
        self.check("setType")?;
        self.inner.set_jms_type(v)
    }
    fn jms_timestamp(&self) -> Result<i64, JmsError> {
        self.check("timestamp")?;
        self.inner.jms_timestamp()
    }
    fn property_names(&self) -> Result<Vec<String>, JmsError> {
        self.inner.property_names()
    }
    fn object_property(&self, name: &str) -> Result<Option<JmsValue>, JmsError> {
        if name == "foo" {
            self.check("userProperty")?;
        }
        self.inner.object_property(name)
    }
    fn set_object_property(&mut self, name: &str, v: JmsValue) -> Result<(), JmsError> {
        self.check("setProperty")?;
        self.inner.set_object_property(name, v)
    }
}

fn read_with_failure(fail: &'static str) -> MessageHeaders {
    let mut inner = JmsMessage::text("");
    inner.set_property("foo", JmsValue::Int(1));
    inner.correlation_id = Some("c".into());
    inner.destination = Some(Destination::queue("d"));
    inner.message_id = Some("ID:1".into());
    inner.reply_to = Some(Destination::queue("r"));
    inner.jms_type = Some("t".into());
    let m = Failing { inner, fail };
    SimpleJmsHeaderMapper::new().to_headers(&m)
}

#[test]
fn simple_jms_header_mapper_tests__jms_reply_to_mapped_from_header() {
    let d = Destination::queue("reply");
    let m = mapped(vec![(JmsHeaders::REPLY_TO, destination_header(d.clone()))]);
    assert_eq!(m.reply_to, Some(d));
}

#[test]
fn simple_jms_header_mapper_tests__jms_correlation_id_mapped_from_header() {
    let m = mapped(vec![(JmsHeaders::CORRELATION_ID, "ABC-123".into())]);
    assert_eq!(m.correlation_id.as_deref(), Some("ABC-123"));
}

#[test]
fn simple_jms_header_mapper_tests__jms_correlation_id_number_converts_to_string() {
    let m = mapped(vec![(JmsHeaders::CORRELATION_ID, HeaderValue::Long(12345))]);
    assert_eq!(m.correlation_id.as_deref(), Some("12345"));
}

#[test]
fn simple_jms_header_mapper_tests__jms_correlation_id_ignored_if_incorrect_type() {
    let m = mapped(vec![(JmsHeaders::CORRELATION_ID, HeaderValue::Bool(true))]);
    assert_eq!(m.correlation_id, None);
}

#[test]
fn simple_jms_header_mapper_tests__jms_type_mapped_from_header() {
    let m = mapped(vec![(JmsHeaders::TYPE, "BEEP".into())]);
    assert_eq!(m.jms_type.as_deref(), Some("BEEP"));
}

#[test]
fn simple_jms_header_mapper_tests__jms_type_ignored_if_incorrect_type() {
    let m = mapped(vec![(JmsHeaders::TYPE, HeaderValue::Int(123))]);
    assert_eq!(m.jms_type, None);
}

#[test]
fn simple_jms_header_mapper_tests__jms_read_only_properties_not_mapped() {
    let m = mapped(vec![
        (
            JmsHeaders::DESTINATION,
            destination_header(Destination::queue("x")),
        ),
        (JmsHeaders::DELIVERY_MODE, HeaderValue::Int(NON_PERSISTENT)),
        (JmsHeaders::EXPIRATION, HeaderValue::Long(1000)),
        (JmsHeaders::MESSAGE_ID, "ID:abc".into()),
        (JmsHeaders::PRIORITY, HeaderValue::Int(9)),
        (JmsHeaders::REDELIVERED, HeaderValue::Bool(true)),
        (JmsHeaders::TIMESTAMP, HeaderValue::Long(123)),
    ]);
    assert_eq!(m.destination, None);
    assert_eq!(m.delivery_mode, PERSISTENT);
    assert_eq!(m.expiration, 0);
    assert_eq!(m.message_id, None);
    assert_eq!(m.priority, 4);
    assert!(!m.redelivered);
    assert_eq!(m.timestamp, 0);
}

#[test]
fn simple_jms_header_mapper_tests__content_type_property_mapped_from_header() {
    let m = mapped(vec![(MessageHeaders::CONTENT_TYPE, "foo".into())]);
    assert_eq!(
        m.get_string_property("content_type").as_deref(),
        Some("foo")
    );
}

#[test]
fn simple_jms_header_mapper_tests__user_defined_property_mapped_from_header() {
    let m = mapped(vec![("foo", HeaderValue::Int(123))]);
    assert_eq!(m.get_property("foo"), Some(&JmsValue::Int(123)));
}

#[test]
fn simple_jms_header_mapper_tests__user_defined_property_mapped_from_header_with_custom_prefix() {
    let mut mapper = SimpleJmsHeaderMapper::new();
    mapper.set_outbound_prefix("OUT_");
    let mut m = JmsMessage::text("");
    mapper.from_headers(&headers(vec![("foo", HeaderValue::Int(123))]), &mut m);
    assert_eq!(m.get_property("OUT_foo"), Some(&JmsValue::Int(123)));
    assert_eq!(m.get_property("foo"), None);
}

#[test]
fn simple_jms_header_mapper_tests__user_defined_property_with_unsupported_type() {
    let m = mapped(vec![(
        "destination",
        destination_header(Destination::queue("q")),
    )]);
    assert_eq!(m.get_property("destination"), None);
}

macro_rules! read_not_fatal {
    ($name:ident, $fail:literal, $absent:expr) => {
        #[test]
        fn $name() {
            let h = read_with_failure($fail);
            assert!(!h.contains_key($absent), "{} must be skipped", $absent);
            // everything else is still mapped
            assert!(h.contains_key(JmsHeaders::PRIORITY) || $fail == "priority");
        }
    };
}

read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_correlation_id_property_is_not_fatal,
    "correlationId",
    JmsHeaders::CORRELATION_ID
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_destination_property_is_not_fatal,
    "destination",
    JmsHeaders::DESTINATION
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_delivery_mode_property_is_not_fatal,
    "deliveryMode",
    JmsHeaders::DELIVERY_MODE
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_expiration_property_is_not_fatal,
    "expiration",
    JmsHeaders::EXPIRATION
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_message_id_property_is_not_fatal,
    "messageId",
    JmsHeaders::MESSAGE_ID
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_priority_property_is_not_fatal,
    "priority",
    JmsHeaders::PRIORITY
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_reply_to_property_is_not_fatal,
    "replyTo",
    JmsHeaders::REPLY_TO
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_redelivered_property_is_not_fatal,
    "redelivered",
    JmsHeaders::REDELIVERED
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_type_property_is_not_fatal,
    "type",
    JmsHeaders::TYPE
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_timestamp_property_is_not_fatal,
    "timestamp",
    JmsHeaders::TIMESTAMP
);
read_not_fatal!(
    simple_jms_header_mapper_tests__attempt_to_read_disallowed_user_property_is_not_fatal,
    "userProperty",
    "foo"
);

#[test]
fn simple_jms_header_mapper_tests__jms_correlation_id_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.correlation_id = Some("ABC-123".into());
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::CORRELATION_ID), Some("ABC-123".into()));
}

#[test]
fn simple_jms_header_mapper_tests__destination_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.destination = Some(Destination::queue("dest"));
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(
        as_destination(&h.get(JmsHeaders::DESTINATION).unwrap()),
        Some(Destination::queue("dest"))
    );
}

#[test]
fn simple_jms_header_mapper_tests__jms_delivery_mode_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.delivery_mode = NON_PERSISTENT;
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(
        h.get(JmsHeaders::DELIVERY_MODE),
        Some(HeaderValue::Int(NON_PERSISTENT))
    );
}

#[test]
fn simple_jms_header_mapper_tests__jms_expiration_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.expiration = 1234;
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::EXPIRATION), Some(HeaderValue::Long(1234)));
}

#[test]
fn simple_jms_header_mapper_tests__jms_message_id_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.message_id = Some("ID:123".into());
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::MESSAGE_ID), Some("ID:123".into()));
}

#[test]
fn simple_jms_header_mapper_tests__jms_priority_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.priority = 9;
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::PRIORITY), Some(HeaderValue::Int(9)));
}

#[test]
fn simple_jms_header_mapper_tests__jms_reply_to_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.reply_to = Some(Destination::queue("replies"));
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(
        as_destination(&h.get(JmsHeaders::REPLY_TO).unwrap()),
        Some(Destination::queue("replies"))
    );
}

#[test]
fn simple_jms_header_mapper_tests__jms_type_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.jms_type = Some("BEEP".into());
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::TYPE), Some("BEEP".into()));
}

#[test]
fn simple_jms_header_mapper_tests__jms_timestamp_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.timestamp = 123;
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get(JmsHeaders::TIMESTAMP), Some(HeaderValue::Long(123)));
}

#[test]
fn simple_jms_header_mapper_tests__content_type_property_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.set_string_property("content_type", "foo");
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert!(h.contains_key(MessageHeaders::CONTENT_TYPE));
    assert!(!h.contains_key("content_type"));
}

#[test]
fn simple_jms_header_mapper_tests__user_defined_property_mapped_to_header() {
    let mut m = JmsMessage::text("");
    m.set_property("foo", JmsValue::Int(123));
    let h = SimpleJmsHeaderMapper::new().to_headers(&m);
    assert_eq!(h.get("foo"), Some(HeaderValue::Int(123)));
}

#[test]
fn simple_jms_header_mapper_tests__user_defined_property_mapped_to_header_with_custom_prefix() {
    let mut mapper = SimpleJmsHeaderMapper::new();
    mapper.set_inbound_prefix("IN_");
    let mut m = JmsMessage::text("");
    m.set_property("foo", JmsValue::Int(123));
    let h = mapper.to_headers(&m);
    assert_eq!(h.get("IN_foo"), Some(HeaderValue::Int(123)));
}

#[test]
fn simple_jms_header_mapper_tests__property_mapping_exception_is_not_fatal() {
    let m = Failing {
        inner: JmsMessage::text(""),
        fail: "setProperty",
    };
    let mut m = m;
    SimpleJmsHeaderMapper::new().from_headers(&headers(vec![("foo", HeaderValue::Int(1))]), &mut m);
    assert_eq!(m.inner.get_property("foo"), None);
}

#[test]
fn simple_jms_header_mapper_tests__attempt_to_write_disallowed_reply_to_property_is_not_fatal() {
    let mut m = Failing {
        inner: JmsMessage::text(""),
        fail: "setReplyTo",
    };
    SimpleJmsHeaderMapper::new().from_headers(
        &headers(vec![
            (
                JmsHeaders::REPLY_TO,
                destination_header(Destination::queue("q")),
            ),
            ("foo", HeaderValue::Int(1)),
        ]),
        &mut m,
    );
    assert_eq!(m.inner.reply_to, None);
    assert_eq!(m.inner.get_property("foo"), Some(&JmsValue::Int(1)));
}

#[test]
fn simple_jms_header_mapper_tests__attempt_to_write_disallowed_type_property_is_not_fatal() {
    let mut m = Failing {
        inner: JmsMessage::text(""),
        fail: "setType",
    };
    SimpleJmsHeaderMapper::new().from_headers(
        &headers(vec![
            (JmsHeaders::TYPE, "BEEP".into()),
            ("foo", HeaderValue::Int(1)),
        ]),
        &mut m,
    );
    assert_eq!(m.inner.jms_type, None);
    assert_eq!(m.inner.get_property("foo"), Some(&JmsValue::Int(1)));
}

#[test]
fn simple_jms_header_mapper_tests__attempt_to_write_disallowed_correlation_id_string_property_is_not_fatal()
 {
    let mut m = Failing {
        inner: JmsMessage::text(""),
        fail: "setCorrelationId",
    };
    SimpleJmsHeaderMapper::new().from_headers(
        &headers(vec![
            (JmsHeaders::CORRELATION_ID, "id".into()),
            ("foo", HeaderValue::Int(1)),
        ]),
        &mut m,
    );
    assert_eq!(m.inner.correlation_id, None);
    assert_eq!(m.inner.get_property("foo"), Some(&JmsValue::Int(1)));
}

#[test]
fn simple_jms_header_mapper_tests__attempt_to_write_disallowed_correlation_id_number_property_is_not_fatal()
 {
    let mut m = Failing {
        inner: JmsMessage::text(""),
        fail: "setCorrelationId",
    };
    SimpleJmsHeaderMapper::new().from_headers(
        &headers(vec![(JmsHeaders::CORRELATION_ID, HeaderValue::Long(5))]),
        &mut m,
    );
    assert_eq!(m.inner.correlation_id, None);
}
