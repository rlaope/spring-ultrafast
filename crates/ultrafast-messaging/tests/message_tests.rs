#![allow(non_snake_case)]
//! Ports of Spring's `MessageHeadersTests`, `MessageBuilderTests`, `MessageHeaderAccessorTests`
//! and `NativeMessageHeaderAccessorTests`.

use std::collections::HashMap;
use std::sync::Arc;

use bytes::Bytes;
use ultrafast_messaging::{
    HeaderValue, Message, MessageBuilder, MessageHeaderAccessor, MessageHeaders,
    MessagingException, MimeType, NATIVE_HEADERS, NativeHeaders,
};
use uuid::Uuid;

fn map(entries: &[(&str, HeaderValue)]) -> HashMap<String, HeaderValue> {
    entries
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn s(v: &str) -> HeaderValue {
    HeaderValue::from(v)
}

// ------------------------------------------------------------------ MessageHeadersTests

#[test]
fn message_headers_tests__timestamp() {
    assert!(MessageHeaders::empty().get_timestamp().is_some());
}

#[test]
fn message_headers_tests__timestamp_overwritten() {
    let h1 = MessageHeaders::empty();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let h2 = MessageHeaders::copy_of(&h1);
    assert_ne!(h2.get_timestamp(), h1.get_timestamp());
}

#[test]
fn message_headers_tests__timestamp_provided() {
    let h = MessageHeaders::with(Vec::new(), None, Some(10));
    assert_eq!(h.get_timestamp(), Some(10));
}

#[test]
fn message_headers_tests__timestamp_provided_null_value() {
    let input = map(&[(MessageHeaders::TIMESTAMP, HeaderValue::Long(1))]);
    let h = MessageHeaders::with(input, None, None);
    assert!(h.get_timestamp().is_some());
}

#[test]
fn message_headers_tests__timestamp_none() {
    let h = MessageHeaders::with(Vec::new(), None, Some(-1));
    assert_eq!(h.get_timestamp(), None);
}

#[test]
fn message_headers_tests__id_overwritten() {
    let h1 = MessageHeaders::empty();
    let h2 = MessageHeaders::copy_of(&h1);
    assert_ne!(h2.get_id(), h1.get_id());
}

#[test]
fn message_headers_tests__id() {
    assert!(MessageHeaders::empty().get_id().is_some());
}

#[test]
fn message_headers_tests__id_provided() {
    let id = Uuid::from_u64_pair(0, 25);
    let h = MessageHeaders::with(Vec::new(), Some(id), None);
    assert_eq!(h.get_id(), Some(id));
}

#[test]
fn message_headers_tests__id_provided_null_value() {
    let input = map(&[(
        MessageHeaders::ID,
        HeaderValue::Uuid(Uuid::from_u64_pair(0, 25)),
    )]);
    let h = MessageHeaders::with(input, None, None);
    assert!(h.get_id().is_some());
}

#[test]
fn message_headers_tests__id_none() {
    let h = MessageHeaders::with(Vec::new(), Some(MessageHeaders::ID_VALUE_NONE), None);
    assert_eq!(h.get_id(), None);
}

#[test]
fn message_headers_tests__non_typed_access_of_header_value() {
    let h = MessageHeaders::new(map(&[("test", HeaderValue::Int(123))]));
    assert_eq!(h.get("test"), Some(HeaderValue::Int(123)));
}

#[test]
fn message_headers_tests__typed_access_of_header_value() {
    let h = MessageHeaders::new(map(&[("test", HeaderValue::Int(123))]));
    assert_eq!(h.get_as::<i32>("test").unwrap(), Some(123));
}

#[test]
fn message_headers_tests__header_value_access_with_incorrect_type() {
    let h = MessageHeaders::new(map(&[("test", HeaderValue::Int(123))]));
    let e = h.get_as::<String>("test").unwrap_err();
    assert!(matches!(e, MessagingException::IllegalArgument(_)), "{e}");
}

#[test]
fn message_headers_tests__null_header_value() {
    let h = MessageHeaders::new(HashMap::new());
    assert_eq!(h.get("nosuchattribute"), None);
}

#[test]
fn message_headers_tests__null_header_value_with_typed_access() {
    let h = MessageHeaders::new(HashMap::new());
    assert_eq!(h.get_as::<String>("nosuchattribute").unwrap(), None);
}

#[test]
fn message_headers_tests__header_keys() {
    let h = MessageHeaders::new(map(&[("key1", s("val1")), ("key2", HeaderValue::Int(123))]));
    assert!(h.contains_key("key1"));
    assert!(h.contains_key("key2"));
}

#[test]
fn message_headers_tests__subclass_with_custom_id_and_no_timestamp() {
    let id = Uuid::from_u64_pair(0, 1);
    let h = MessageHeaders::with(Vec::new(), Some(id), Some(-1));
    assert_eq!(
        h.get_id().unwrap().to_string(),
        "00000000-0000-0000-0000-000000000001"
    );
    assert_eq!(h.len(), 1);
}

// ------------------------------------------------------------------ MessageBuilderTests

#[test]
fn message_builder_tests__simple_message_creation() {
    let m = MessageBuilder::with_payload("foo".to_string()).build();
    assert_eq!(m.get_payload(), "foo");
}

#[test]
fn message_builder_tests__header_values() {
    let m = MessageBuilder::with_payload("test".to_string())
        .set_header("foo", "bar")
        .unwrap()
        .set_header("count", 123)
        .unwrap()
        .build();
    assert_eq!(
        m.get_headers().get_as::<String>("foo").unwrap().as_deref(),
        Some("bar")
    );
    assert_eq!(m.get_headers().get_as::<i32>("count").unwrap(), Some(123));
}

#[test]
fn message_builder_tests__copied_header_values() {
    let m1 = MessageBuilder::with_payload("test1".to_string())
        .set_header("foo", "1")
        .unwrap()
        .set_header("bar", "2")
        .unwrap()
        .build();
    let m2 = MessageBuilder::with_payload("test2".to_string())
        .copy_headers(m1.get_headers().to_map())
        .unwrap()
        .set_header("foo", "42")
        .unwrap()
        .set_header_if_absent("bar", "99")
        .unwrap()
        .build();
    assert_eq!(m1.get_payload(), "test1");
    assert_eq!(m2.get_payload(), "test2");
    assert_eq!(m1.get_headers().get("foo"), Some(s("1")));
    assert_eq!(m2.get_headers().get("foo"), Some(s("42")));
    assert_eq!(m1.get_headers().get("bar"), Some(s("2")));
    assert_eq!(m2.get_headers().get("bar"), Some(s("2")));
}

#[test]
fn message_builder_tests__id_header_value_read_only() {
    let e = MessageBuilder::with_payload("test".to_string())
        .set_header(MessageHeaders::ID, Uuid::new_v4())
        .err()
        .unwrap();
    assert!(matches!(e, MessagingException::IllegalArgument(_)), "{e}");
}

#[test]
fn message_builder_tests__timestamp_value_read_only() {
    let e = MessageBuilder::with_payload("test".to_string())
        .set_header(MessageHeaders::TIMESTAMP, 12345i64)
        .err()
        .unwrap();
    assert!(matches!(e, MessagingException::IllegalArgument(_)), "{e}");
}

#[test]
fn message_builder_tests__copy_headers_if_absent() {
    let m1 = MessageBuilder::with_payload("test1".to_string())
        .set_header("foo", "bar")
        .unwrap()
        .build();
    let m2 = MessageBuilder::with_payload("test2".to_string())
        .set_header("foo", 123)
        .unwrap()
        .copy_headers_if_absent(m1.get_headers().to_map())
        .unwrap()
        .build();
    assert_eq!(m2.get_payload(), "test2");
    assert_eq!(m2.get_headers().get("foo"), Some(HeaderValue::Int(123)));
}

#[test]
fn message_builder_tests__create_from_message() {
    let m1 = MessageBuilder::with_payload("test".to_string())
        .set_header("foo", "bar")
        .unwrap()
        .build();
    let m2 = MessageBuilder::from_message(&m1).build();
    assert_eq!(m2.get_payload(), "test");
    assert_eq!(m2.get_headers().get("foo"), Some(s("bar")));
}

#[test]
fn message_builder_tests__create_id_regenerated() {
    let m1 = MessageBuilder::with_payload("test".to_string())
        .set_header("foo", "bar")
        .unwrap()
        .build();
    let m2 = MessageBuilder::from_message(&m1)
        .set_header("another", 1)
        .unwrap()
        .build();
    assert_eq!(m2.get_headers().get("foo"), Some(s("bar")));
    assert_ne!(m2.get_headers().get_id(), m1.get_headers().get_id());
}

#[test]
fn message_builder_tests__remove() {
    let m1 = MessageBuilder::with_payload(1)
        .set_header("foo", "bar")
        .unwrap()
        .build();
    let m2 = MessageBuilder::from_message(&m1)
        .remove_header("foo")
        .build();
    assert!(!m2.get_headers().contains_key("foo"));
}

#[test]
fn message_builder_tests__setting_to_null_removes() {
    let m1 = MessageBuilder::with_payload(1)
        .set_header("foo", "bar")
        .unwrap()
        .build();
    let m2 = MessageBuilder::from_message(&m1)
        .set_header_value("foo", None)
        .unwrap()
        .build();
    assert!(!m2.get_headers().contains_key("foo"));
}

#[test]
fn message_builder_tests__not_modified_same_message() {
    let original = MessageBuilder::with_payload("foo".to_string()).build();
    let result = MessageBuilder::from_message(&original).build();
    assert_eq!(result, original);
}

#[test]
fn message_builder_tests__contains_header_not_modified_same_message() {
    let original = MessageBuilder::with_payload("foo".to_string())
        .set_header("bar", 42)
        .unwrap()
        .build();
    let result = MessageBuilder::from_message(&original).build();
    assert_eq!(result, original);
}

#[test]
fn message_builder_tests__same_header_value_added_not_modified_same_message() {
    let original = MessageBuilder::with_payload("foo".to_string())
        .set_header("bar", 42)
        .unwrap()
        .build();
    let result = MessageBuilder::from_message(&original)
        .set_header("bar", 42)
        .unwrap()
        .build();
    assert_eq!(result, original);
}

#[test]
fn message_builder_tests__copy_same_header_values_not_modified_same_message() {
    let now = HeaderValue::Long(1_700_000_000_000);
    let original = MessageBuilder::with_payload("foo".to_string())
        .set_header("a", 123)
        .unwrap()
        .copy_headers(map(&[("b", s("xyz")), ("c", now.clone())]))
        .unwrap()
        .build();
    let result = MessageBuilder::from_message(&original)
        .copy_headers(map(&[
            ("a", HeaderValue::Int(123)),
            ("b", s("xyz")),
            ("c", now),
        ]))
        .unwrap()
        .build();
    assert_eq!(result, original);
}

#[test]
fn message_builder_tests__build_message_with_mutable_headers() {
    let accessor = MessageHeaderAccessor::new();
    accessor.set_leave_mutable(true).unwrap();
    let headers = accessor.get_message_headers();
    let message = MessageBuilder::create_message("payload".to_string(), headers.clone());
    accessor.set_header("foo", Some(s("bar"))).unwrap();
    assert_eq!(headers.get("foo"), Some(s("bar")));
    assert!(
        MessageHeaderAccessor::get_accessor_of(&message)
            .unwrap()
            .is_same(&accessor)
    );
}

#[test]
fn message_builder_tests__build_message_with_default_mutability() {
    let accessor = MessageHeaderAccessor::new();
    let headers = accessor.get_message_headers();
    let message = MessageBuilder::create_message("foo".to_string(), headers);
    let e = accessor.set_header("foo", Some(s("bar"))).unwrap_err();
    assert!(e.to_string().contains("Already immutable"), "{e}");
    assert!(
        MessageHeaderAccessor::get_accessor_of(&message)
            .unwrap()
            .is_same(&accessor)
    );
}

#[test]
fn message_builder_tests__build_message_without_id_and_timestamp() {
    let accessor = MessageHeaderAccessor::new();
    accessor.set_id_generator(Arc::new(|| MessageHeaders::ID_VALUE_NONE));
    let message = MessageBuilder::create_message("foo".to_string(), accessor.get_message_headers());
    assert_eq!(message.get_headers().get_id(), None);
    assert_eq!(message.get_headers().get_timestamp(), None);
}

#[test]
fn message_builder_tests__build_multiple_messages() {
    let accessor = MessageHeaderAccessor::new();
    let builder = MessageBuilder::with_payload("payload".to_string()).set_headers(&accessor);
    accessor.set_header("foo", Some(s("bar1"))).unwrap();
    let m1 = builder.build();
    accessor.set_header("foo", Some(s("bar2"))).unwrap();
    let m2 = builder.build();
    accessor.set_header("foo", Some(s("bar3"))).unwrap();
    let m3 = builder.build();
    assert_eq!(m1.get_headers().get("foo"), Some(s("bar1")));
    assert_eq!(m2.get_headers().get("foo"), Some(s("bar2")));
    assert_eq!(m3.get_headers().get("foo"), Some(s("bar3")));
}

#[test]
fn message_builder_tests__build_message_with_reply_channel_header() {
    let accessor = MessageHeaderAccessor::new();
    let builder = MessageBuilder::with_payload("payload".to_string()).set_headers(&accessor);
    accessor
        .set_header(MessageHeaders::REPLY_CHANNEL, Some(s("foo")))
        .unwrap();
    let m1 = builder.build();
    assert_eq!(
        m1.get_headers().get(MessageHeaders::REPLY_CHANNEL),
        Some(s("foo"))
    );
    accessor
        .set_header("hannel", Some(HeaderValue::Int(0)))
        .unwrap();
    let m2 = builder.build();
    assert_eq!(m2.get_headers().get("hannel"), Some(HeaderValue::Int(0)));
    let e = accessor
        .set_header(MessageHeaders::REPLY_CHANNEL, Some(HeaderValue::Int(0)))
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "IllegalArgumentException: 'replyChannel' header value must be a MessageChannel or String"
    );
}

// ----------------------------------------------------------- MessageHeaderAccessorTests

fn message_with(entries: &[(&str, HeaderValue)]) -> Message<String> {
    Message::new("payload".to_string(), MessageHeaders::new(map(entries)))
}

#[test]
fn message_header_accessor_tests__new_empty_headers() {
    assert!(MessageHeaderAccessor::new().to_map().is_empty());
}

#[test]
fn message_header_accessor_tests__from_empty_map() {
    assert!(
        MessageHeaderAccessor::from_map(HashMap::new())
            .to_map()
            .is_empty()
    );
}

#[test]
fn message_header_accessor_tests__from_empty_message_headers() {
    let a = MessageHeaderAccessor::from_headers(&MessageHeaders::new(HashMap::new()));
    assert!(a.to_map().is_empty());
}

#[test]
fn message_header_accessor_tests__existing_headers() {
    let m = message_with(&[("foo", s("bar")), ("bar", s("baz"))]);
    let actual = MessageHeaderAccessor::from_headers(m.get_headers()).get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual.get("foo"), Some(s("bar")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__from_map_with_existing_headers() {
    let a = MessageHeaderAccessor::from_map(map(&[("foo", s("bar")), ("bar", s("baz"))]));
    let actual = a.get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual.get("foo"), Some(s("bar")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__from_message_header_with_existing_headers() {
    let h = MessageHeaders::new(map(&[("foo", s("bar")), ("bar", s("baz"))]));
    let actual = MessageHeaderAccessor::from_headers(&h).get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual.get("foo"), Some(s("bar")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__existing_headers_modification() {
    let m = message_with(&[("foo", s("bar")), ("bar", s("baz"))]);
    std::thread::sleep(std::time::Duration::from_millis(50));
    let a = MessageHeaderAccessor::from_headers(m.get_headers());
    a.set_header("foo", Some(s("BAR"))).unwrap();
    let actual = a.get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_ne!(actual.get_id(), m.get_headers().get_id());
    assert_eq!(actual.get("foo"), Some(s("BAR")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__remove_header() {
    let m = message_with(&[("foo", s("bar"))]);
    let a = MessageHeaderAccessor::from_headers(m.get_headers());
    a.remove_header("foo");
    assert!(!a.to_map().contains_key("foo"));
}

#[test]
fn message_header_accessor_tests__remove_headers() {
    let m = message_with(&[("foo", s("bar")), ("bar", s("baz"))]);
    let a = MessageHeaderAccessor::from_headers(m.get_headers());
    a.remove_headers(&["fo*"]);
    let actual = a.get_message_headers();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual.get("foo"), None);
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__copy_headers() {
    let m = message_with(&[("foo", s("bar"))]);
    let a = MessageHeaderAccessor::from_headers(m.get_headers());
    a.copy_headers(map(&[("foo", s("BAR")), ("bar", s("baz"))]))
        .unwrap();
    let actual = a.get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual.get("foo"), Some(s("BAR")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__copy_headers_if_absent() {
    let m = message_with(&[("foo", s("bar"))]);
    let a = MessageHeaderAccessor::from_headers(m.get_headers());
    a.copy_headers_if_absent(map(&[("foo", s("BAR")), ("bar", s("baz"))]))
        .unwrap();
    let actual = a.get_message_headers();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual.get("foo"), Some(s("bar")));
    assert_eq!(actual.get("bar"), Some(s("baz")));
}

#[test]
fn message_header_accessor_tests__to_map() {
    let a = MessageHeaderAccessor::new();
    a.set_header("foo", Some(s("bar1"))).unwrap();
    let m1 = a.to_map();
    a.set_header("foo", Some(s("bar2"))).unwrap();
    let m2 = a.to_map();
    a.set_header("foo", Some(s("bar3"))).unwrap();
    let m3 = a.to_map();
    assert_eq!((m1.len(), m2.len(), m3.len()), (1, 1, 1));
    assert_eq!(m1["foo"], s("bar1"));
    assert_eq!(m2["foo"], s("bar2"));
    assert_eq!(m3["foo"], s("bar3"));
}

#[test]
fn message_header_accessor_tests__leave_mutable() {
    let a = MessageHeaderAccessor::new();
    a.set_header("foo", Some(s("bar"))).unwrap();
    a.set_leave_mutable(true).unwrap();
    let headers = a.get_message_headers();
    let message = MessageBuilder::create_message("payload".to_string(), headers.clone());
    a.set_header("foo", Some(s("baz"))).unwrap();
    assert_eq!(headers.get("foo"), Some(s("baz")));
    assert!(
        MessageHeaderAccessor::get_accessor_of(&message)
            .unwrap()
            .is_same(&a)
    );
}

#[test]
fn message_header_accessor_tests__leave_mutable_default_behavior() {
    let a = MessageHeaderAccessor::new();
    a.set_header("foo", Some(s("bar"))).unwrap();
    let headers = a.get_message_headers();
    let message = MessageBuilder::create_message("payload".to_string(), headers.clone());
    let e = a.set_leave_mutable(true).unwrap_err();
    assert!(e.to_string().contains("Already immutable"));
    let e = a.set_header("foo", Some(s("baz"))).unwrap_err();
    assert!(e.to_string().contains("Already immutable"));
    assert_eq!(headers.get("foo"), Some(s("bar")));
    assert!(
        MessageHeaderAccessor::get_accessor_of(&message)
            .unwrap()
            .is_same(&a)
    );
}

#[test]
fn message_header_accessor_tests__get_accessor() {
    let expected = MessageHeaderAccessor::new();
    let message =
        MessageBuilder::create_message("payload".to_string(), expected.get_message_headers());
    assert!(
        MessageHeaderAccessor::get_accessor_of(&message)
            .unwrap()
            .is_same(&expected)
    );
}

#[test]
fn message_header_accessor_tests__get_mutable_accessor_same_instance() {
    let expected = MessageHeaderAccessor::new();
    expected.set_leave_mutable(true).unwrap();
    let message =
        MessageBuilder::create_message("payload".to_string(), expected.get_message_headers());
    let actual = MessageHeaderAccessor::get_mutable_accessor(&message);
    assert!(actual.is_mutable());
    assert!(actual.is_same(&expected));
}

#[test]
fn message_header_accessor_tests__get_mutable_accessor_new_instance() {
    let message = MessageBuilder::with_payload("payload".to_string()).build();
    let actual = MessageHeaderAccessor::get_mutable_accessor(&message);
    assert!(actual.is_mutable());
}

#[test]
fn message_header_accessor_tests__get_mutable_accessor_new_instance_matching_type() {
    let expected = MessageHeaderAccessor::native();
    let message =
        MessageBuilder::create_message("payload".to_string(), expected.get_message_headers());
    let actual = MessageHeaderAccessor::get_mutable_accessor(&message);
    assert!(actual.is_mutable());
    assert_eq!(actual.kind(), expected.kind());
    assert!(!actual.is_same(&expected));
}

#[test]
fn message_header_accessor_tests__timestamp_enabled() {
    let a = MessageHeaderAccessor::new();
    a.set_enable_timestamp(true);
    assert!(a.get_message_headers().get_timestamp().is_some());
}

#[test]
fn message_header_accessor_tests__timestamp_default_behavior() {
    assert_eq!(
        MessageHeaderAccessor::new()
            .get_message_headers()
            .get_timestamp(),
        None
    );
}

#[test]
fn message_header_accessor_tests__id_generator_custom() {
    let id = Uuid::from_u64_pair(0, 23);
    let a = MessageHeaderAccessor::new();
    a.set_id_generator(Arc::new(move || id));
    assert_eq!(a.get_message_headers().get_id(), Some(id));
}

#[test]
fn message_header_accessor_tests__id_generator_default_behavior() {
    assert!(
        MessageHeaderAccessor::new()
            .get_message_headers()
            .get_id()
            .is_some()
    );
}

#[test]
fn message_header_accessor_tests__id_timestamp_with_mutable_headers() {
    let a = MessageHeaderAccessor::new();
    a.set_id_generator(Arc::new(|| MessageHeaders::ID_VALUE_NONE));
    a.set_enable_timestamp(false);
    a.set_leave_mutable(true).unwrap();
    let headers = a.get_message_headers();
    assert_eq!(headers.get_id(), None);
    assert_eq!(headers.get_timestamp(), None);
    let id = Uuid::from_u64_pair(0, 23);
    a.set_id_generator(Arc::new(move || id));
    a.set_enable_timestamp(true);
    a.set_immutable();
    assert_eq!(a.get_message_headers().get_id(), Some(id));
    assert!(headers.get_timestamp().is_some());
}

#[test]
fn message_header_accessor_tests__get_short_log_message_payload() {
    let a = MessageHeaderAccessor::new();
    a.set_content_type(MimeType::text_plain());
    assert_eq!(
        a.get_short_log_message(&Bytes::from_static(b"p")),
        "headers={contentType=text/plain} payload=p"
    );
    let sb = "a".repeat(80);
    let payload = format!("{sb} > 80");
    assert_eq!(
        a.get_short_log_message(&Bytes::from(payload)),
        format!("headers={{contentType=text/plain}} payload={sb}...(truncated)")
    );
}

#[test]
fn message_header_accessor_tests__get_detailed_log_message_payload() {
    let a = MessageHeaderAccessor::new();
    a.set_content_type(MimeType::text_plain());
    assert_eq!(
        a.get_detailed_log_message_plain(&Bytes::from_static(b"p")),
        "headers={contentType=text/plain} payload=p"
    );
    let payload = format!("{} > 80", "a".repeat(80));
    assert_eq!(
        a.get_detailed_log_message_plain(&Bytes::from(payload.clone())),
        format!("headers={{contentType=text/plain}} payload={payload}")
    );
}

// ----------------------------------------------------- NativeMessageHeaderAccessorTests

fn native(entries: &[(&str, &str)]) -> NativeHeaders {
    let mut n = NativeHeaders::new();
    for (k, v) in entries {
        n.entry(k.to_string()).or_default().push(v.to_string());
    }
    n
}

#[test]
fn native_message_header_accessor_tests__create_from_native_header_map() {
    let input = native(&[("foo", "bar"), ("bar", "baz")]);
    let a = MessageHeaderAccessor::native_with(input.clone());
    let actual = a.to_map();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual[NATIVE_HEADERS], HeaderValue::Native(input));
}

#[test]
fn native_message_header_accessor_tests__create_from_message() {
    let input = native(&[("foo", "bar"), ("bar", "baz")]);
    let m = message_with(&[
        ("a", s("b")),
        (NATIVE_HEADERS, HeaderValue::Native(input.clone())),
    ]);
    let actual = MessageHeaderAccessor::native_from_headers(m.get_headers()).to_map();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual["a"], s("b"));
    assert_eq!(actual[NATIVE_HEADERS], HeaderValue::Native(input));
}

#[test]
fn native_message_header_accessor_tests__create_from_message_null() {
    let a = MessageHeaderAccessor::native();
    assert!(a.to_map().is_empty());
    assert!(a.to_native_header_map().is_empty());
}

#[test]
fn native_message_header_accessor_tests__create_from_message_and_modify() {
    let input = native(&[("foo", "bar"), ("bar", "baz")]);
    let m = message_with(&[("a", s("b")), (NATIVE_HEADERS, HeaderValue::Native(input))]);
    let a = MessageHeaderAccessor::native_from_headers(m.get_headers());
    a.set_header("a", Some(s("B"))).unwrap();
    a.set_native_header("foo", Some("BAR"));
    let actual = a.to_map();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual["a"], s("B"));
    let n = a.to_native_header_map();
    assert_eq!(n["foo"], vec!["BAR".to_string()]);
    assert_eq!(n["bar"], vec!["baz".to_string()]);
    // The source message is unchanged.
    assert_eq!(
        m.get_headers().first_native_header("foo").as_deref(),
        Some("bar")
    );
}

#[test]
fn native_message_header_accessor_tests__set_native_header() {
    let a = MessageHeaderAccessor::native_with(native(&[("foo", "bar")]));
    a.set_native_header("foo", Some("baz"));
    assert_eq!(a.get_native_header("foo"), Some(vec!["baz".to_string()]));
}

#[test]
fn native_message_header_accessor_tests__set_native_header_null_value() {
    let a = MessageHeaderAccessor::native_with(native(&[("foo", "bar")]));
    a.set_native_header("foo", None);
    assert_eq!(a.get_native_header("foo"), None);
}

#[test]
fn native_message_header_accessor_tests__set_native_header_lazy_init() {
    let a = MessageHeaderAccessor::native();
    a.set_native_header("foo", Some("baz"));
    assert_eq!(a.get_native_header("foo"), Some(vec!["baz".to_string()]));
}

#[test]
fn native_message_header_accessor_tests__set_native_header_lazy_init_null_value() {
    let a = MessageHeaderAccessor::native();
    a.set_native_header("foo", None);
    assert_eq!(a.get_native_header("foo"), None);
    assert_eq!(a.get_message_headers().get(NATIVE_HEADERS), None);
}

#[test]
fn native_message_header_accessor_tests__set_native_header_immutable() {
    let a = MessageHeaderAccessor::native();
    a.set_native_header("foo", Some("bar"));
    a.set_immutable();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.set_native_header("foo", Some("baz"))
    }));
    let msg = r
        .unwrap_err()
        .downcast::<&str>()
        .map(|s| s.to_string())
        .unwrap_or_default();
    assert!(msg.contains("Already immutable"), "{msg}");
}

#[test]
fn native_message_header_accessor_tests__add_native_header() {
    let a = MessageHeaderAccessor::native_with(native(&[("foo", "bar")]));
    a.add_native_header("foo", Some("baz"));
    assert_eq!(
        a.get_native_header("foo"),
        Some(vec!["bar".to_string(), "baz".to_string()])
    );
}

#[test]
fn native_message_header_accessor_tests__add_native_header_null_value() {
    let a = MessageHeaderAccessor::native_with(native(&[("foo", "bar")]));
    a.add_native_header("foo", None);
    assert_eq!(a.get_native_header("foo"), Some(vec!["bar".to_string()]));
}

#[test]
fn native_message_header_accessor_tests__add_native_header_lazy_init() {
    let a = MessageHeaderAccessor::native();
    a.add_native_header("foo", Some("bar"));
    assert_eq!(a.get_native_header("foo"), Some(vec!["bar".to_string()]));
}

#[test]
fn native_message_header_accessor_tests__add_native_header_lazy_init_null_value() {
    let a = MessageHeaderAccessor::native();
    a.add_native_header("foo", None);
    assert_eq!(a.get_native_header("foo"), None);
    assert_eq!(a.get_message_headers().get(NATIVE_HEADERS), None);
}

#[test]
fn native_message_header_accessor_tests__add_native_header_immutable() {
    let a = MessageHeaderAccessor::native();
    a.add_native_header("foo", Some("bar"));
    a.set_immutable();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.add_native_header("foo", Some("baz"))
    }));
    let msg = r
        .unwrap_err()
        .downcast::<&str>()
        .map(|s| s.to_string())
        .unwrap_or_default();
    assert!(msg.contains("Already immutable"), "{msg}");
}

#[test]
fn native_message_header_accessor_tests__set_immutable_idempotent() {
    let a = MessageHeaderAccessor::native();
    a.add_native_header("foo", Some("bar"));
    a.set_immutable();
    a.set_immutable();
    assert!(!a.is_mutable());
}

#[test]
fn native_message_header_accessor_tests__copy_immutable_to_mutable() {
    let source_accessor = MessageHeaderAccessor::native();
    source_accessor.add_native_header("foo", Some("bar"));
    let source = MessageBuilder::create_message(
        "payload".to_string(),
        source_accessor.get_message_headers(),
    );
    let target_accessor = MessageHeaderAccessor::native();
    target_accessor
        .copy_headers(source.get_headers().to_map())
        .unwrap();
    target_accessor.set_leave_mutable(true).unwrap();
    let target = MessageBuilder::create_message(
        source.get_payload().clone(),
        target_accessor.get_message_headers(),
    );
    let accessor = MessageHeaderAccessor::get_mutable_accessor(&target);
    assert!(accessor.is_mutable());
    accessor.add_native_header("foo", Some("baz"));
    assert_eq!(
        accessor.get_native_header("foo"),
        Some(vec!["bar".to_string(), "baz".to_string()])
    );
}

#[test]
fn native_message_header_accessor_tests__copy_if_absent_immutable_to_mutable() {
    let source_accessor = MessageHeaderAccessor::native();
    source_accessor.add_native_header("foo", Some("bar"));
    let source = MessageBuilder::create_message(
        "payload".to_string(),
        source_accessor.get_message_headers(),
    );
    let target_accessor = MessageHeaderAccessor::native();
    target_accessor
        .copy_headers_if_absent(source.get_headers().to_map())
        .unwrap();
    target_accessor.set_leave_mutable(true).unwrap();
    let target = MessageBuilder::create_message(
        source.get_payload().clone(),
        target_accessor.get_message_headers(),
    );
    let accessor = MessageHeaderAccessor::get_mutable_accessor(&target);
    assert!(accessor.is_mutable());
    accessor.add_native_header("foo", Some("baz"));
    assert_eq!(
        accessor.get_native_header("foo"),
        Some(vec!["bar".to_string(), "baz".to_string()])
    );
}

#[test]
fn native_message_header_accessor_tests__copy_self() {
    let a = MessageHeaderAccessor::native();
    a.add_native_header("foo", Some("bar"));
    a.set_header("otherHeader", Some(s("otherHeaderValue")))
        .unwrap();
    a.set_leave_mutable(true).unwrap();
    a.copy_headers(a.get_message_headers().to_map()).unwrap();
    assert_eq!(a.get_native_header("foo"), Some(vec!["bar".to_string()]));
}
