#![allow(non_snake_case)]
//! Ports of Spring's `StompHeaderAccessorTests`, `DefaultSubscriptionRegistryTests`,
//! `SimpleBrokerMessageHandlerTests`, `ExecutorSubscribableChannelTests`,
//! `SimpMessagingTemplateTests`, `StringMessageConverterTests` and
//! `DestinationPatternsMessageConditionTests`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use ultrafast_messaging::broker::{ScheduledFuture, TaskScheduler};
use ultrafast_messaging::channel::{Task, TaskExecutor};
use ultrafast_messaging::converter::from_message;
use ultrafast_messaging::handler::LOOKUP_DESTINATION_HEADER;
use ultrafast_messaging::{
    AntPathMatcher, ChannelInterceptor, DefaultSubscriptionRegistry,
    DestinationPatternsMessageCondition, ExecutorSubscribableChannel, HeaderValue,
    IdTimestampMessageHeaderInitializer, Message, MessageBuilder, MessageChannel, MessageConverter,
    MessageHandler, MessageHeaderInitializer, MessageHeaders, MessagingException, MimeType,
    NATIVE_HEADERS, NativeHeaders, Payload, SendHeaders, SimpMessageHeaderAccessor,
    SimpMessageType, SimpMessagingTemplate, SimpleBrokerMessageHandler, SimplePrincipal,
    StompCommand, StompEncoder, StompHeaderAccessor, StringMessageConverter, StubMessageChannel,
    SubscribableChannel, SubscriptionRegistry,
};

fn native(entries: &[(&str, &str)]) -> NativeHeaders {
    let mut n = NativeHeaders::new();
    for (k, v) in entries {
        n.entry(k.to_string()).or_default().push(v.to_string());
    }
    n
}

fn vs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ------------------------------------------------------------- StompHeaderAccessorTests

#[test]
fn stomp_header_accessor_tests__create_with_command() {
    let a = StompHeaderAccessor::create(StompCommand::CONNECTED);
    assert_eq!(a.get_command(), Some(StompCommand::CONNECTED));
    let a = StompHeaderAccessor::create_with(StompCommand::CONNECTED, NativeHeaders::new());
    assert_eq!(a.get_command(), Some(StompCommand::CONNECTED));
}

#[test]
fn stomp_header_accessor_tests__create_with_subscribe_native_headers() {
    let a = StompHeaderAccessor::create_with(
        StompCommand::SUBSCRIBE,
        native(&[("id", "s1"), ("destination", "/d")]),
    );
    assert_eq!(a.get_command(), Some(StompCommand::SUBSCRIBE));
    assert_eq!(a.get_message_type(), Some(SimpMessageType::SUBSCRIBE));
    assert_eq!(a.get_destination().as_deref(), Some("/d"));
    assert_eq!(a.get_subscription_id().as_deref(), Some("s1"));
}

#[test]
fn stomp_header_accessor_tests__create_with_unsubscribe_native_headers() {
    let a = StompHeaderAccessor::create_with(StompCommand::UNSUBSCRIBE, native(&[("id", "s1")]));
    assert_eq!(a.get_command(), Some(StompCommand::UNSUBSCRIBE));
    assert_eq!(a.get_message_type(), Some(SimpMessageType::UNSUBSCRIBE));
    assert_eq!(a.get_subscription_id().as_deref(), Some("s1"));
}

#[test]
fn stomp_header_accessor_tests__create_with_message_frame_native_headers() {
    let a = StompHeaderAccessor::create_with(
        StompCommand::MESSAGE,
        native(&[
            (SimpMessageHeaderAccessor::DESTINATION_HEADER, "/d"),
            ("subscription", "s1"),
            ("content-type", "application/json"),
        ]),
    );
    assert_eq!(a.get_command(), Some(StompCommand::MESSAGE));
    assert_eq!(a.get_message_type(), Some(SimpMessageType::MESSAGE));
    assert_eq!(a.get_subscription_id().as_deref(), Some("s1"));
}

#[test]
fn stomp_header_accessor_tests__create_with_connect_native_headers() {
    let a = StompHeaderAccessor::create_with(
        StompCommand::STOMP,
        native(&[("login", "joe"), ("passcode", "joe123")]),
    );
    assert_eq!(a.get_command(), Some(StompCommand::STOMP));
    assert_eq!(a.get_message_type(), Some(SimpMessageType::CONNECT));
    assert!(a.get_header("stompCredentials").is_some());
    assert_eq!(a.get_login().as_deref(), Some("joe"));
    assert_eq!(a.get_passcode().as_deref(), Some("joe123"));
    assert!(
        a.get_message_headers()
            .to_string()
            .contains("passcode=[PROTECTED]")
    );
    let out = a.to_native_header_map();
    assert_eq!(out["login"], vs(&["joe"]));
    assert_eq!(out["passcode"], vs(&["PROTECTED"]));
}

#[test]
fn stomp_header_accessor_tests__to_native_headers_subscribe() {
    let a = StompHeaderAccessor::create(StompCommand::SUBSCRIBE);
    a.set_subscription_id(Some("s1"));
    a.set_destination(Some("/d"));
    let actual = a.to_native_header_map();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual["id"], vs(&["s1"]));
    assert_eq!(actual["destination"], vs(&["/d"]));
}

#[test]
fn stomp_header_accessor_tests__to_native_headers_unsubscribe() {
    let a = StompHeaderAccessor::create(StompCommand::UNSUBSCRIBE);
    a.set_subscription_id(Some("s1"));
    let actual = a.to_native_header_map();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["id"], vs(&["s1"]));
}

#[test]
fn stomp_header_accessor_tests__to_native_headers_message_frame() {
    let a = StompHeaderAccessor::create(StompCommand::MESSAGE);
    a.set_subscription_id(Some("s1"));
    a.set_destination(Some("/d"));
    a.set_content_type(MimeType::application_json());
    a.update_stomp_command_as_server_message().unwrap();
    let actual = a.to_native_header_map();
    assert_eq!(actual.len(), 4, "{actual:?}");
    assert_eq!(actual["subscription"], vs(&["s1"]));
    assert_eq!(actual["destination"], vs(&["/d"]));
    assert_eq!(actual["content-type"], vs(&["application/json"]));
    assert_eq!(actual["message-id"].len(), 1, "message-id was not created");
}

#[test]
fn stomp_header_accessor_tests__to_native_headers_content_type() {
    let simp = SimpMessageHeaderAccessor::create();
    simp.set_content_type(MimeType::parse_media_type("application/atom+xml").unwrap());
    let message = MessageBuilder::create_message(Bytes::new(), simp.get_message_headers());
    let stomp = StompHeaderAccessor::wrap(&message);
    assert_eq!(
        stomp.to_native_header_map()["content-type"],
        vs(&["application/atom+xml"])
    );
}

#[test]
fn stomp_header_accessor_tests__encode_connect_with_login_and_passcode() {
    let a = StompHeaderAccessor::create_with(
        StompCommand::CONNECT,
        native(&[("login", "joe"), ("passcode", "joe123")]),
    );
    let message = MessageBuilder::create_message(Bytes::new(), a.get_message_headers());
    let bytes = StompEncoder::new().encode(&message).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "CONNECT\nlogin:joe\npasscode:joe123\n\n\0"
    );
}

#[test]
fn stomp_header_accessor_tests__modify_custom_native_header() {
    let a = StompHeaderAccessor::create_with(
        StompCommand::SUBSCRIBE,
        native(&[("id", "s1"), ("destination", "/d"), ("accountId", "ABC123")]),
    );
    let account = a.get_first_native_header("accountId").unwrap();
    a.set_native_header("accountId", Some(&account.to_lowercase()));
    let actual = a.to_native_header_map();
    assert_eq!(actual.len(), 3);
    assert_eq!(actual["id"], vs(&["s1"]));
    assert_eq!(actual["destination"], vs(&["/d"]));
    assert_eq!(actual["accountId"], vs(&["abc123"]));
}

#[test]
fn stomp_header_accessor_tests__message_id_and_timestamp_default_behavior() {
    let a = StompHeaderAccessor::create(StompCommand::SEND);
    let h = a.get_message_headers();
    assert_eq!(h.get_id(), None);
    assert_eq!(h.get_timestamp(), None);
}

#[test]
fn stomp_header_accessor_tests__message_id_and_timestamp_enabled() {
    let mut init = IdTimestampMessageHeaderInitializer::new();
    init.set_id_generator(Arc::new(uuid::Uuid::new_v4));
    init.set_enable_timestamp(true);
    let a = StompHeaderAccessor::create(StompCommand::SEND);
    init.init_headers(&a);
    assert!(a.get_message_headers().get_id().is_some());
    assert!(a.get_message_headers().get_timestamp().is_some());
}

#[test]
fn stomp_header_accessor_tests__get_accessor() {
    let a = StompHeaderAccessor::create(StompCommand::CONNECT);
    let message = MessageBuilder::create_message(Bytes::new(), a.get_message_headers());
    let found = StompHeaderAccessor::get_accessor(message.get_headers()).unwrap();
    assert!(found.is_same(&a));
}

#[test]
fn stomp_header_accessor_tests__get_short_log_message() {
    let a = StompHeaderAccessor::create(StompCommand::SEND);
    a.set_destination(Some("/foo"));
    a.set_content_type(MimeType::application_json());
    a.set_session_id(Some("123"));
    assert_eq!(
        a.get_short_log_message(&Bytes::from_static(b"payload")),
        "SEND /foo session=123 application/json payload=payload"
    );
    let s = "a".repeat(80);
    let payload = format!("{s} > 80");
    assert_eq!(
        a.get_short_log_message(&Bytes::from(payload)),
        format!("SEND /foo session=123 application/json payload={s}...(truncated)")
    );
}

// ------------------------------------------------------ DefaultSubscriptionRegistryTests

fn create_message(destination: &str) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create();
    a.set_destination(Some(destination));
    MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
}

fn subscribe_message(
    session: Option<&str>,
    sub: Option<&str>,
    dest: Option<&str>,
    selector: Option<&str>,
) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::SUBSCRIBE);
    a.set_session_id(session);
    a.set_subscription_id(sub);
    if let Some(d) = dest {
        a.set_destination(Some(d));
    }
    if let Some(s) = selector {
        a.set_native_header("selector", Some(s));
    }
    MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
}

fn sub(session: &str, id: &str, dest: &str) -> Message<Bytes> {
    subscribe_message(Some(session), Some(id), Some(dest), None)
}

fn unsubscribe_message(session: &str, id: &str) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::UNSUBSCRIBE);
    a.set_session_id(Some(session));
    a.set_subscription_id(Some(id));
    MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn in_any_order(v: &[String], expected: &[&str]) -> bool {
    sorted(v.to_vec()) == sorted(vs(expected))
}

#[test]
fn default_subscription_registry_tests__register_subscription_invalid_input() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&subscribe_message(None, Some("subs01"), Some("/foo"), None))
        .unwrap();
    assert!(
        r.find_subscriptions(&create_message("/foo"))
            .unwrap()
            .is_empty()
    );
    r.register_subscription(&subscribe_message(Some("sess01"), None, Some("/foo"), None))
        .unwrap();
    assert!(
        r.find_subscriptions(&create_message("/foo"))
            .unwrap()
            .is_empty()
    );
    r.register_subscription(&subscribe_message(
        Some("sess01"),
        Some("subs01"),
        None,
        None,
    ))
    .unwrap();
    assert!(
        r.find_subscriptions(&create_message("/foo"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn default_subscription_registry_tests__register_subscription() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
}

#[test]
fn default_subscription_registry_tests__register_subscription_one_session() {
    let r = DefaultSubscriptionRegistry::new();
    let ids = ["subs01", "subs02", "subs03"];
    for id in ids {
        r.register_subscription(&sub("sess01", id, "/foo")).unwrap();
    }
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(sorted(actual["sess01"].clone()), vs(&ids));
}

#[test]
fn default_subscription_registry_tests__register_same_subscription_twice() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
}

#[test]
fn default_subscription_registry_tests__register_subscription_multiple_sessions() {
    let r = DefaultSubscriptionRegistry::new();
    let sessions = ["sess01", "sess02", "sess03"];
    let ids = ["subs01", "subs02", "subs03"];
    for s in sessions {
        for id in ids {
            r.register_subscription(&sub(s, id, "/foo")).unwrap();
        }
    }
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 3);
    for s in sessions {
        assert_eq!(sorted(actual[s].clone()), vs(&ids));
    }
}

#[test]
fn default_subscription_registry_tests__register_subscription_with_destination_pattern() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess01", "subs01", "/topic/PRICE.STOCK.*.IBM"))
        .unwrap();
    let actual = r
        .find_subscriptions(&create_message("/topic/PRICE.STOCK.NASDAQ.IBM"))
        .unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
}

#[test]
fn default_subscription_registry_tests__register_subscriptions_with_simple_and_pattern_destinations()
 {
    let r = DefaultSubscriptionRegistry::new();
    let ibm = "/topic/PRICE.STOCK.NASDAQ.IBM";
    let msg = create_message(ibm);
    r.register_subscription(&sub("sess01", "subs02", ibm))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs01", "/topic/PRICE.STOCK.*.IBM"))
        .unwrap();
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 1);
    assert!(in_any_order(&actual["sess01"], &["subs02", "subs01"]));

    r.register_subscription(&sub("sess02", "subs01", ibm))
        .unwrap();
    r.register_subscription(&sub("sess02", "subs02", "/topic/PRICE.STOCK.NYSE.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess02", "subs03", "/topic/PRICE.STOCK.NASDAQ.GOOG"))
        .unwrap();
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 2);
    assert!(in_any_order(&actual["sess01"], &["subs02", "subs01"]));
    assert_eq!(actual["sess02"], vs(&["subs01"]));

    r.unregister_all_subscriptions("sess01");
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess02"], vs(&["subs01"]));

    r.register_subscription(&sub("sess01", "subs01", "/topic/PRICE.STOCK.*.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs02", ibm))
        .unwrap();
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 2);
    assert!(in_any_order(&actual["sess01"], &["subs01", "subs02"]));
    assert_eq!(actual["sess02"], vs(&["subs01"]));

    r.unregister_subscription(&unsubscribe_message("sess01", "subs02"))
        .unwrap();
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 2);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
    assert_eq!(actual["sess02"], vs(&["subs01"]));

    r.unregister_subscription(&unsubscribe_message("sess01", "subs01"))
        .unwrap();
    let actual = r.find_subscriptions(&msg).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess02"], vs(&["subs01"]));

    r.unregister_subscription(&unsubscribe_message("sess02", "subs01"))
        .unwrap();
    assert!(r.find_subscriptions(&msg).unwrap().is_empty());
}

#[test]
fn default_subscription_registry_tests__register_and_unregister_multiple_destinations() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess01", "subs01", "/topic/PRICE.STOCK.NASDAQ.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs02", "/topic/PRICE.STOCK.NYSE.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs03", "/topic/PRICE.STOCK.NASDAQ.GOOG"))
        .unwrap();
    for d in [
        "/topic/PRICE.STOCK.NYSE.IBM",
        "/topic/PRICE.STOCK.NASDAQ.GOOG",
        "/topic/PRICE.STOCK.NASDAQ.IBM",
    ] {
        r.find_subscriptions(&create_message(d)).unwrap();
    }
    for id in ["subs01", "subs02", "subs03"] {
        r.unregister_subscription(&unsubscribe_message("sess01", id))
            .unwrap();
    }
    r.register_subscription(&sub("sess01", "subs01", "/topic/PRICE.STOCK.NASDAQ.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs02", "/topic/PRICE.STOCK.NYSE.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs03", "/topic/PRICE.STOCK.NASDAQ.GOOG"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs04", "/topic/PRICE.STOCK.NYSE.IBM"))
        .unwrap();
    r.register_subscription(&sub("sess02", "subs05", "/topic/PRICE.STOCK.NASDAQ.GOOG"))
        .unwrap();
    r.unregister_all_subscriptions("sess01");
    r.unregister_all_subscriptions("sess02");
    assert!(
        r.find_subscriptions(&create_message("/topic/PRICE.STOCK.NYSE.IBM"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn default_subscription_registry_tests__register_subscription_with_destination_pattern_regex() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub(
        "sess01",
        "subs01",
        "/topic/PRICE.STOCK.*.{ticker:(IBM|MSFT)}",
    ))
    .unwrap();
    let actual = r
        .find_subscriptions(&create_message("/topic/PRICE.STOCK.NASDAQ.IBM"))
        .unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
    let actual = r
        .find_subscriptions(&create_message("/topic/PRICE.STOCK.NASDAQ.MSFT"))
        .unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01"]));
    assert!(
        r.find_subscriptions(&create_message("/topic/PRICE.STOCK.NASDAQ.VMW"))
            .unwrap()
            .is_empty()
    );
}

fn selector_message(destination: &str) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create();
    a.set_destination(Some(destination));
    a.set_native_header("foo", Some("bar"));
    MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
}

#[test]
fn default_subscription_registry_tests__register_subscription_with_selector_header_enabled() {
    let r = DefaultSubscriptionRegistry::new();
    r.set_selector_header_name(Some("selector"));
    r.register_subscription(&subscribe_message(
        Some("sess01"),
        Some("subs01"),
        Some("/foo"),
        Some("headers.foo == 'bar'"),
    ))
    .unwrap();
    r.register_subscription(&subscribe_message(
        Some("sess02"),
        Some("subs02"),
        Some("/foo"),
        Some("headers.foo == 'enigma'"),
    ))
    .unwrap();
    r.register_subscription(&subscribe_message(
        Some("sess03"),
        Some("subs02"),
        Some("/foo"),
        None,
    ))
    .unwrap();
    let subs = r.find_subscriptions(&selector_message("/foo")).unwrap();
    assert_eq!(subs.len(), 2);
    assert_eq!(subs["sess01"], vs(&["subs01"]));
    assert!(subs.get("sess02").is_none());
    assert_eq!(subs["sess03"], vs(&["subs02"]));
    let subs = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(subs.len(), 1);
    assert_eq!(subs["sess03"], vs(&["subs02"]));
}

#[test]
fn default_subscription_registry_tests__register_subscription_with_selector_header_disabled_by_default()
 {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&subscribe_message(
        Some("sess01"),
        Some("subs01"),
        Some("/foo"),
        Some("headers.foo == 'bar'"),
    ))
    .unwrap();
    r.register_subscription(&subscribe_message(
        Some("sess02"),
        Some("subs02"),
        Some("/foo"),
        Some("headers.foo == 'enigma'"),
    ))
    .unwrap();
    r.register_subscription(&subscribe_message(
        Some("sess03"),
        Some("subs02"),
        Some("/foo"),
        None,
    ))
    .unwrap();
    for m in [selector_message("/foo"), create_message("/foo")] {
        let subs = r.find_subscriptions(&m).unwrap();
        assert_eq!(subs.len(), 3);
        assert_eq!(subs["sess01"], vs(&["subs01"]));
        assert_eq!(subs["sess02"], vs(&["subs02"]));
        assert_eq!(subs["sess03"], vs(&["subs02"]));
    }
}

#[test]
fn default_subscription_registry_tests__register_subscription_twice_and_unregister() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess01", "subs01", "/foo"))
        .unwrap();
    r.register_subscription(&sub("sess01", "subs02", "/foo"))
        .unwrap();
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs01", "subs02"]));
    r.unregister_subscription(&unsubscribe_message("sess01", "subs01"))
        .unwrap();
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(actual["sess01"], vs(&["subs02"]));
    r.unregister_subscription(&unsubscribe_message("sess01", "subs02"))
        .unwrap();
    assert!(
        r.find_subscriptions(&create_message("/foo"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn default_subscription_registry_tests__unregister_subscription() {
    let r = DefaultSubscriptionRegistry::new();
    let sessions = ["sess01", "sess02", "sess03"];
    let ids = ["subs01", "subs02", "subs03"];
    for s in sessions {
        for id in ids {
            r.register_subscription(&sub(s, id, "/foo")).unwrap();
        }
    }
    for id in ids {
        r.unregister_subscription(&unsubscribe_message("sess01", id))
            .unwrap();
    }
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 2);
    assert_eq!(sorted(actual["sess02"].clone()), vs(&ids));
    assert_eq!(sorted(actual["sess03"].clone()), vs(&ids));
}

#[test]
fn default_subscription_registry_tests__unregister_all_subscriptions() {
    let r = DefaultSubscriptionRegistry::new();
    let sessions = ["sess01", "sess02", "sess03"];
    let ids = ["subs01", "subs02", "subs03"];
    for s in sessions {
        for id in ids {
            r.register_subscription(&sub(s, id, "/foo")).unwrap();
        }
    }
    r.unregister_all_subscriptions("sess01");
    r.unregister_all_subscriptions("sess02");
    let actual = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(actual.len(), 1);
    assert_eq!(sorted(actual["sess03"].clone()), vs(&ids));
}

#[test]
fn default_subscription_registry_tests__unregister_all_subscriptions_no_match() {
    DefaultSubscriptionRegistry::new().unregister_all_subscriptions("bogus");
}

#[test]
fn default_subscription_registry_tests__find_subscriptions_no_matches() {
    let r = DefaultSubscriptionRegistry::new();
    assert!(
        r.find_subscriptions(&create_message("/foo"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn default_subscription_registry_tests__find_subscriptions_returns_map_safe_to_iterate() {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess1", "1", "/foo")).unwrap();
    r.register_subscription(&sub("sess2", "1", "/foo")).unwrap();
    let subs = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(subs.len(), 2);
    let mut it = subs.iter();
    it.next();
    r.register_subscription(&sub("sess3", "1", "/foo")).unwrap();
    assert!(it.next().is_some());
}

#[test]
fn default_subscription_registry_tests__find_subscriptions_returns_map_safe_to_iterate_including_values()
 {
    let r = DefaultSubscriptionRegistry::new();
    r.register_subscription(&sub("sess1", "1", "/foo")).unwrap();
    r.register_subscription(&sub("sess1", "2", "/foo")).unwrap();
    let all = r.find_subscriptions(&create_message("/foo")).unwrap();
    assert_eq!(all.len(), 1);
    let mut values = all["sess1"].iter();
    values.next();
    r.unregister_subscription(&unsubscribe_message("sess1", "2"))
        .unwrap();
    assert!(values.next().is_some());
}

#[test]
fn default_subscription_registry_tests__cache_limit_exceeded() {
    let r = DefaultSubscriptionRegistry::new();
    r.set_cache_limit(1);
    r.register_subscription(&sub("sess1", "1", "/foo")).unwrap();
    r.register_subscription(&sub("sess1", "2", "/bar")).unwrap();
    assert_eq!(
        r.find_subscriptions(&create_message("/foo")).unwrap().len(),
        1
    );
    assert_eq!(
        r.find_subscriptions(&create_message("/bar")).unwrap().len(),
        1
    );
    r.register_subscription(&sub("sess2", "1", "/foo")).unwrap();
    r.register_subscription(&sub("sess2", "2", "/bar")).unwrap();
    assert_eq!(
        r.find_subscriptions(&create_message("/foo")).unwrap().len(),
        2
    );
    assert_eq!(
        r.find_subscriptions(&create_message("/bar")).unwrap().len(),
        2
    );
}

// ----------------------------------------------------- SimpleBrokerMessageHandlerTests

type ScheduledTask = (Arc<dyn Fn() + Send + Sync>, Duration);

#[derive(Default)]
struct FakeScheduler {
    calls: Mutex<Vec<ScheduledTask>>,
    cancelled: Arc<AtomicBool>,
}

struct FakeFuture(Arc<AtomicBool>);

impl ScheduledFuture for FakeFuture {
    fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl TaskScheduler for FakeScheduler {
    fn schedule_with_fixed_delay(
        &self,
        task: Arc<dyn Fn() + Send + Sync>,
        delay: Duration,
    ) -> Box<dyn ScheduledFuture> {
        self.calls.lock().unwrap().push((task, delay));
        Box::new(FakeFuture(self.cancelled.clone()))
    }
}

struct Broker {
    handler: SimpleBrokerMessageHandler,
    out: StubMessageChannel,
    scheduler: Arc<FakeScheduler>,
}

fn broker() -> Broker {
    let out = StubMessageChannel::new();
    Broker {
        handler: SimpleBrokerMessageHandler::new(Arc::new(out.clone()), Vec::new()),
        out,
        scheduler: Arc::new(FakeScheduler::default()),
    }
}

fn connect_message(session: &str, user: &str, heartbeat: Option<[i64; 2]>) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::CONNECT);
    a.set_session_id(Some(session));
    a.set_user(Some(SimplePrincipal::named(user)));
    a.set_heartbeat_header(heartbeat);
    MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
}

fn send_message(destination: &str, payload: &str) -> Message<Bytes> {
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::MESSAGE);
    a.set_destination(Some(destination));
    MessageBuilder::create_message(
        Bytes::copy_from_slice(payload.as_bytes()),
        a.get_message_headers(),
    )
}

impl Broker {
    fn start_session(&self, id: &str) -> Message<Bytes> {
        self.handler.start().unwrap();
        let connect = connect_message(id, "joe", None);
        self.handler
            .set_task_scheduler(Some(self.scheduler.clone() as Arc<dyn TaskScheduler>));
        self.handler.handle(connect.clone()).unwrap();
        assert_eq!(self.out.get_messages().len(), 1);
        self.out.reset();
        connect
    }

    fn captured(&self, session: &str, sub: &str, dest: &str) -> bool {
        self.out.get_messages().iter().any(|m| {
            let h = m.get_headers();
            SimpMessageHeaderAccessor::session_id_of(h).as_deref() == Some(session)
                && SimpMessageHeaderAccessor::subscription_id_of(h).as_deref() == Some(sub)
                && SimpMessageHeaderAccessor::destination_of(h).as_deref() == Some(dest)
        })
    }
}

fn message_type(m: &Message<Bytes>) -> Option<SimpMessageType> {
    SimpMessageHeaderAccessor::message_type_of(m.get_headers())
}

#[test]
fn simple_broker_message_handler_tests__subscribe_publish() {
    let b = broker();
    b.start_session("sess1");
    b.start_session("sess2");
    for (s, id, d) in [
        ("sess1", "sub1", "/foo"),
        ("sess1", "sub2", "/foo"),
        ("sess1", "sub3", "/bar"),
        ("sess2", "sub1", "/foo"),
        ("sess2", "sub2", "/foo"),
        ("sess2", "sub3", "/bar"),
    ] {
        b.handler.handle(sub(s, id, d)).unwrap();
    }
    b.handler.handle(send_message("/foo", "message1")).unwrap();
    b.handler.handle(send_message("/bar", "message2")).unwrap();
    assert_eq!(b.out.get_messages().len(), 6);
    assert!(b.captured("sess1", "sub1", "/foo"));
    assert!(b.captured("sess1", "sub2", "/foo"));
    assert!(b.captured("sess2", "sub1", "/foo"));
    assert!(b.captured("sess2", "sub2", "/foo"));
    assert!(b.captured("sess1", "sub3", "/bar"));
    assert!(b.captured("sess2", "sub3", "/bar"));
}

#[test]
fn simple_broker_message_handler_tests__subscribe_disconnect_publish() {
    let b = broker();
    b.start_session("sess1");
    b.start_session("sess2");
    for (s, id, d) in [
        ("sess1", "sub1", "/foo"),
        ("sess1", "sub2", "/foo"),
        ("sess1", "sub3", "/bar"),
        ("sess2", "sub1", "/foo"),
        ("sess2", "sub2", "/foo"),
        ("sess2", "sub3", "/bar"),
    ] {
        b.handler.handle(sub(s, id, d)).unwrap();
    }
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::DISCONNECT);
    a.set_session_id(Some("sess1"));
    a.set_user(Some(SimplePrincipal::named("joe")));
    let disconnect = MessageBuilder::create_message(Bytes::new(), a.get_message_headers());
    b.handler.handle(disconnect.clone()).unwrap();
    b.handler.handle(send_message("/foo", "message1")).unwrap();
    b.handler.handle(send_message("/bar", "message2")).unwrap();
    let all = b.out.get_messages();
    assert_eq!(all.len(), 4);
    let captured = &all[0];
    assert_eq!(
        message_type(captured),
        Some(SimpMessageType::DISCONNECT_ACK)
    );
    let nested = SimpMessageHeaderAccessor::message_header_of(
        captured.get_headers(),
        SimpMessageHeaderAccessor::DISCONNECT_MESSAGE_HEADER,
    )
    .unwrap();
    assert!(nested.get_headers().is_same(disconnect.get_headers()));
    assert_eq!(
        SimpMessageHeaderAccessor::session_id_of(captured.get_headers()).as_deref(),
        Some("sess1")
    );
    assert_eq!(
        SimpMessageHeaderAccessor::user_of(captured.get_headers())
            .unwrap()
            .get_name(),
        "joe"
    );
    assert!(b.captured("sess2", "sub1", "/foo"));
    assert!(b.captured("sess2", "sub2", "/foo"));
    assert!(b.captured("sess2", "sub3", "/bar"));
}

#[test]
fn simple_broker_message_handler_tests__connect() {
    let b = broker();
    b.handler.start().unwrap();
    b.handler
        .set_task_scheduler(Some(b.scheduler.clone() as Arc<dyn TaskScheduler>));
    let connect = connect_message("sess1", "joe", None);
    b.handler.handle(connect.clone()).unwrap();
    let ack = b.out.get_messages().pop().unwrap();
    let h = ack.get_headers();
    let nested = SimpMessageHeaderAccessor::message_header_of(
        h,
        SimpMessageHeaderAccessor::CONNECT_MESSAGE_HEADER,
    )
    .unwrap();
    assert_eq!(*nested, connect);
    assert_eq!(
        SimpMessageHeaderAccessor::session_id_of(h).as_deref(),
        Some("sess1")
    );
    assert_eq!(
        SimpMessageHeaderAccessor::user_of(h).unwrap().get_name(),
        "joe"
    );
    assert_eq!(
        SimpMessageHeaderAccessor::heartbeat_of(h),
        Some([10000, 10000])
    );
}

#[test]
fn simple_broker_message_handler_tests__heartbeat_value_with_and_without_task_scheduler() {
    let b = broker();
    assert_eq!(b.handler.get_heartbeat_value(), None);
    b.handler
        .set_task_scheduler(Some(b.scheduler.clone() as Arc<dyn TaskScheduler>));
    assert_eq!(b.handler.get_heartbeat_value(), Some([10000, 10000]));
}

#[test]
fn simple_broker_message_handler_tests__start_with_heartbeat_value_without_task_scheduler() {
    let b = broker();
    b.handler.set_heartbeat_value(Some([10000, 10000])).unwrap();
    let e = b.handler.start().unwrap_err();
    assert!(matches!(e, MessagingException::IllegalArgument(_)), "{e}");
}

#[test]
fn simple_broker_message_handler_tests__start_and_stop_with_heartbeat_value() {
    let b = broker();
    b.handler
        .set_task_scheduler(Some(b.scheduler.clone() as Arc<dyn TaskScheduler>));
    b.handler.set_heartbeat_value(Some([15000, 16000])).unwrap();
    b.handler.start().unwrap();
    {
        let calls = b.scheduler.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, Duration::from_millis(15000));
    }
    assert!(!b.scheduler.cancelled.load(Ordering::SeqCst));
    b.handler.stop();
    assert!(b.scheduler.cancelled.load(Ordering::SeqCst));
}

#[test]
fn simple_broker_message_handler_tests__start_with_one_zero_heartbeat_value() {
    let b = broker();
    b.handler
        .set_task_scheduler(Some(b.scheduler.clone() as Arc<dyn TaskScheduler>));
    b.handler.set_heartbeat_value(Some([0, 10000])).unwrap();
    b.handler.start().unwrap();
    assert_eq!(
        b.scheduler.calls.lock().unwrap()[0].1,
        Duration::from_millis(10000)
    );
}

fn heartbeat_task(b: &Broker, heartbeat: [i64; 2]) -> Arc<dyn Fn() + Send + Sync> {
    b.handler.set_heartbeat_value(Some(heartbeat)).unwrap();
    b.handler
        .set_task_scheduler(Some(b.scheduler.clone() as Arc<dyn TaskScheduler>));
    b.handler.start().unwrap();
    let calls = b.scheduler.calls.lock().unwrap();
    assert_eq!(calls[0].1, Duration::from_millis(1));
    calls[0].0.clone()
}

#[test]
fn simple_broker_message_handler_tests__read_inactivity() {
    let b = broker();
    let task = heartbeat_task(&b, [0, 1]);
    b.handler
        .handle(connect_message("sess1", "joe", Some([1, 0])))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));
    task();
    let messages = b.out.get_messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        message_type(&messages[0]),
        Some(SimpMessageType::CONNECT_ACK)
    );
    assert_eq!(
        message_type(&messages[1]),
        Some(SimpMessageType::DISCONNECT_ACK)
    );
    let h = messages[1].get_headers();
    assert_eq!(
        SimpMessageHeaderAccessor::session_id_of(h).as_deref(),
        Some("sess1")
    );
    assert_eq!(
        SimpMessageHeaderAccessor::user_of(h).unwrap().get_name(),
        "joe"
    );
}

#[test]
fn simple_broker_message_handler_tests__write_inactivity() {
    let b = broker();
    let task = heartbeat_task(&b, [1, 0]);
    b.handler
        .handle(connect_message("sess1", "joe", Some([0, 1])))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));
    task();
    let messages = b.out.get_messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        message_type(&messages[0]),
        Some(SimpMessageType::CONNECT_ACK)
    );
    assert_eq!(message_type(&messages[1]), Some(SimpMessageType::HEARTBEAT));
    let h = messages[1].get_headers();
    assert_eq!(
        SimpMessageHeaderAccessor::session_id_of(h).as_deref(),
        Some("sess1")
    );
    assert_eq!(
        SimpMessageHeaderAccessor::user_of(h).unwrap().get_name(),
        "joe"
    );
}

#[test]
fn simple_broker_message_handler_tests__read_write_interval_calculation() {
    let b = broker();
    let task = heartbeat_task(&b, [1, 1]);
    b.handler
        .handle(connect_message("sess1", "joe", Some([10000, 10000])))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));
    task();
    let messages = b.out.get_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        message_type(&messages[0]),
        Some(SimpMessageType::CONNECT_ACK)
    );
}

// ------------------------------------------------------ ExecutorSubscribableChannelTests

#[derive(Default)]
struct RecordingHandler {
    received: Mutex<Vec<Message<Bytes>>>,
    fail: Option<MessagingException>,
}

impl MessageHandler for RecordingHandler {
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        self.received.lock().unwrap().push(message);
        match &self.fail {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

impl RecordingHandler {
    fn count(&self) -> usize {
        self.received.lock().unwrap().len()
    }
}

#[derive(Default)]
struct BeforeHandleInterceptor {
    counter: AtomicUsize,
    after_handled: AtomicBool,
    message_to_return: Option<Message<Bytes>>,
    return_none: bool,
}

impl ChannelInterceptor for BeforeHandleInterceptor {
    fn before_handle(
        &self,
        message: Message<Bytes>,
        _channel: &dyn MessageChannel,
        _handler: &Arc<dyn MessageHandler>,
    ) -> Option<Message<Bytes>> {
        self.counter.fetch_add(1, Ordering::SeqCst);
        if self.return_none {
            return None;
        }
        Some(self.message_to_return.clone().unwrap_or(message))
    }
    fn after_message_handled(
        &self,
        _message: &Message<Bytes>,
        _channel: &dyn MessageChannel,
        _handler: &Arc<dyn MessageHandler>,
        _ex: Option<&MessagingException>,
    ) {
        self.after_handled.store(true, Ordering::SeqCst);
    }
}

fn payload_message() -> Message<Bytes> {
    MessageBuilder::with_payload(Bytes::from_static(b"payload")).build()
}

#[test]
fn executor_subscribable_channel_tests__send_without_executor() {
    let channel = ExecutorSubscribableChannel::new();
    let interceptor = Arc::new(BeforeHandleInterceptor::default());
    channel.add_interceptor(interceptor.clone());
    let handler = Arc::new(RecordingHandler::default());
    channel.subscribe(handler.clone());
    let m = payload_message();
    channel.send(m.clone()).unwrap();
    assert_eq!(handler.received.lock().unwrap()[0], m);
    assert_eq!(interceptor.counter.load(Ordering::SeqCst), 1);
    assert!(interceptor.after_handled.load(Ordering::SeqCst));
}

#[derive(Default)]
struct CapturingExecutor(Mutex<Vec<Task>>);

impl TaskExecutor for CapturingExecutor {
    fn execute(&self, task: Task) {
        self.0.lock().unwrap().push(task);
    }
}

#[test]
fn executor_subscribable_channel_tests__send_with_executor() {
    let executor = Arc::new(CapturingExecutor::default());
    let channel = ExecutorSubscribableChannel::with_executor(executor.clone());
    let interceptor = Arc::new(BeforeHandleInterceptor::default());
    channel.add_interceptor(interceptor.clone());
    let handler = Arc::new(RecordingHandler::default());
    channel.subscribe(handler.clone());
    channel.send(payload_message()).unwrap();
    let task = executor
        .0
        .lock()
        .unwrap()
        .pop()
        .expect("a task was submitted");
    assert_eq!(handler.count(), 0);
    task();
    assert_eq!(handler.count(), 1);
    assert_eq!(interceptor.counter.load(Ordering::SeqCst), 1);
    assert!(interceptor.after_handled.load(Ordering::SeqCst));
}

#[test]
fn executor_subscribable_channel_tests__subscribe_twice() {
    let channel = ExecutorSubscribableChannel::new();
    let handler: Arc<dyn MessageHandler> = Arc::new(RecordingHandler::default());
    assert!(channel.subscribe(handler.clone()));
    assert!(!channel.subscribe(handler.clone()));
    channel.send(payload_message()).unwrap();
    assert_eq!(channel.subscribers().len(), 1);
}

#[test]
fn executor_subscribable_channel_tests__unsubscribe_twice() {
    let channel = ExecutorSubscribableChannel::new();
    let rec = Arc::new(RecordingHandler::default());
    let handler: Arc<dyn MessageHandler> = rec.clone();
    channel.subscribe(handler.clone());
    assert!(channel.unsubscribe(&handler));
    assert!(!channel.unsubscribe(&handler));
    channel.send(payload_message()).unwrap();
    assert_eq!(rec.count(), 0);
}

#[test]
fn executor_subscribable_channel_tests__failure_propagates() {
    let channel = ExecutorSubscribableChannel::new();
    let failing = Arc::new(RecordingHandler {
        fail: Some(MessagingException::Other("boom".into())),
        ..Default::default()
    });
    let second = Arc::new(RecordingHandler::default());
    channel.subscribe(failing);
    channel.subscribe(second.clone());
    let e = channel.send(payload_message()).unwrap_err();
    assert!(
        matches!(e, MessagingException::MessageDelivery { .. }),
        "{e}"
    );
    assert_eq!(e.cause().unwrap().to_string(), "boom");
    assert_eq!(second.count(), 0);
}

#[test]
fn executor_subscribable_channel_tests__concurrent_modification() {
    let channel = ExecutorSubscribableChannel::new();
    let rec = Arc::new(RecordingHandler::default());
    let handler: Arc<dyn MessageHandler> = rec.clone();
    let ch = channel.clone();
    let h2 = handler.clone();
    channel.subscribe(Arc::new(move |_m: Message<Bytes>| {
        ch.unsubscribe(&h2);
        Ok(())
    }));
    channel.subscribe(handler);
    channel.send(payload_message()).unwrap();
    assert_eq!(rec.count(), 1);
}

#[test]
fn executor_subscribable_channel_tests__interceptor_with_modified_message() {
    let channel = ExecutorSubscribableChannel::new();
    let expected = MessageBuilder::with_payload(Bytes::from_static(b"other")).build();
    let interceptor = Arc::new(BeforeHandleInterceptor {
        message_to_return: Some(expected.clone()),
        ..Default::default()
    });
    channel.add_interceptor(interceptor.clone());
    let handler = Arc::new(RecordingHandler::default());
    channel.subscribe(handler.clone());
    channel.send(payload_message()).unwrap();
    assert_eq!(handler.received.lock().unwrap()[0], expected);
    assert_eq!(interceptor.counter.load(Ordering::SeqCst), 1);
    assert!(interceptor.after_handled.load(Ordering::SeqCst));
}

#[test]
fn executor_subscribable_channel_tests__interceptor_with_null() {
    let channel = ExecutorSubscribableChannel::new();
    let i1 = Arc::new(BeforeHandleInterceptor::default());
    let i2 = Arc::new(BeforeHandleInterceptor {
        return_none: true,
        ..Default::default()
    });
    channel.add_interceptor(i1.clone());
    channel.add_interceptor(i2.clone());
    let handler = Arc::new(RecordingHandler::default());
    channel.subscribe(handler.clone());
    channel.send(payload_message()).unwrap();
    assert_eq!(handler.count(), 0);
    assert_eq!(i1.counter.load(Ordering::SeqCst), 1);
    assert_eq!(i2.counter.load(Ordering::SeqCst), 1);
    assert!(i1.after_handled.load(Ordering::SeqCst));
}

#[test]
fn executor_subscribable_channel_tests__interceptor_with_exception() {
    let channel = ExecutorSubscribableChannel::new();
    let interceptor = Arc::new(BeforeHandleInterceptor::default());
    channel.add_interceptor(interceptor.clone());
    let handler = Arc::new(RecordingHandler {
        fail: Some(MessagingException::IllegalState("Fake exception".into())),
        ..Default::default()
    });
    channel.subscribe(handler.clone());
    let e = channel.send(payload_message()).unwrap_err();
    assert_eq!(
        e.cause().unwrap().to_string(),
        "IllegalStateException: Fake exception"
    );
    assert_eq!(handler.count(), 1);
    assert_eq!(interceptor.counter.load(Ordering::SeqCst), 1);
    assert!(interceptor.after_handled.load(Ordering::SeqCst));
}

// ---------------------------------------------------------- SimpMessagingTemplateTests

fn template() -> (SimpMessagingTemplate, StubMessageChannel) {
    let ch = StubMessageChannel::new();
    (SimpMessagingTemplate::new(Arc::new(ch.clone())), ch)
}

#[test]
fn simp_messaging_template_tests__convert_and_send_to_user() {
    let (t, ch) = template();
    t.convert_and_send_to_user("joe", "/queue/foo", &"data".to_string())
        .unwrap();
    let messages = ch.get_messages();
    assert_eq!(messages.len(), 1);
    let a = SimpMessageHeaderAccessor::get_accessor(messages[0].get_headers()).unwrap();
    assert_eq!(a.get_message_type(), Some(SimpMessageType::MESSAGE));
    assert_eq!(a.get_destination().as_deref(), Some("/user/joe/queue/foo"));
}

#[test]
fn simp_messaging_template_tests__convert_and_send_to_user_with_encoding() {
    let (t, ch) = template();
    t.convert_and_send_to_user(
        "https://joe.openid.example.org/",
        "/queue/foo",
        &"data".to_string(),
    )
    .unwrap();
    let messages = ch.get_messages();
    assert_eq!(messages.len(), 1);
    let a = SimpMessageHeaderAccessor::get_accessor(messages[0].get_headers()).unwrap();
    assert_eq!(
        a.get_destination().as_deref(),
        Some("/user/https:%2F%2Fjoe.openid.example.org%2F/queue/foo")
    );
}

#[test]
fn simp_messaging_template_tests__convert_and_send_to_user_with_invalid_sequence() {
    let (t, _) = template();
    let e = t
        .convert_and_send_to_user("joe%2F", "/queue/foo", &"data".to_string())
        .unwrap_err();
    assert!(matches!(e, MessagingException::IllegalArgument(_)), "{e}");
}

#[test]
fn simp_messaging_template_tests__convert_and_send_with_custom_header() {
    let (t, ch) = template();
    let headers: HashMap<String, HeaderValue> =
        [("key".to_string(), HeaderValue::from("value"))].into();
    t.convert_and_send_with_headers("/foo", &"data".to_string(), headers)
        .unwrap();
    let a = SimpMessageHeaderAccessor::get_accessor(ch.get_messages()[0].get_headers()).unwrap();
    assert_eq!(a.to_map().get("key"), None);
    assert_eq!(a.get_native_header("key"), Some(vs(&["value"])));
}

#[test]
fn simp_messaging_template_tests__convert_and_send_with_custom_header_non_native() {
    let (t, ch) = template();
    let headers: HashMap<String, HeaderValue> = [
        ("key".to_string(), HeaderValue::from("value")),
        (
            NATIVE_HEADERS.to_string(),
            HeaderValue::Native(NativeHeaders::new()),
        ),
    ]
    .into();
    t.convert_and_send_with_headers("/foo", &"data".to_string(), headers)
        .unwrap();
    let a = SimpMessageHeaderAccessor::get_accessor(ch.get_messages()[0].get_headers()).unwrap();
    assert_eq!(a.to_map().get("key"), Some(&HeaderValue::from("value")));
    assert_eq!(a.get_native_header("key"), None);
}

#[test]
fn simp_messaging_template_tests__convert_and_send_with_custom_destination_prefix() {
    let (t, ch) = template();
    t.set_user_destination_prefix("/prefix");
    t.convert_and_send_to_user("joe", "/queue/foo", &"data".to_string())
        .unwrap();
    let messages = ch.get_messages();
    assert_eq!(messages.len(), 1);
    let a = SimpMessageHeaderAccessor::get_accessor(messages[0].get_headers()).unwrap();
    assert_eq!(a.get_message_type(), Some(SimpMessageType::MESSAGE));
    assert_eq!(
        a.get_destination().as_deref(),
        Some("/prefix/joe/queue/foo")
    );
}

#[test]
fn simp_messaging_template_tests__convert_and_send_with_mutable_simp_message_headers() {
    let (t, ch) = template();
    let a = SimpMessageHeaderAccessor::create();
    a.set_header("key", Some(HeaderValue::from("value")))
        .unwrap();
    a.set_native_header("fooNative", Some("barNative"));
    a.set_leave_mutable(true).unwrap();
    let headers = a.get_message_headers();
    t.convert_and_send_with_headers(
        "/foo",
        &"data".to_string(),
        SendHeaders::Headers(headers.clone()),
    )
    .unwrap();
    assert!(ch.get_messages()[0].get_headers().is_same(&headers));
}

#[test]
fn simp_messaging_template_tests__process_headers_to_send() {
    let (t, _) = template();
    let map = t.process_headers_to_send(None);
    let a = SimpMessageHeaderAccessor::get_accessor(&map).unwrap();
    assert!(a.is_mutable());
    assert_eq!(a.get_message_type(), Some(SimpMessageType::MESSAGE));
}

#[test]
fn simp_messaging_template_tests__do_send_with_mutable_headers() {
    let (t, ch) = template();
    let a = SimpMessageHeaderAccessor::create();
    a.set_header("key", Some(HeaderValue::from("value")))
        .unwrap();
    a.set_native_header("fooNative", Some("barNative"));
    a.set_leave_mutable(true).unwrap();
    let message =
        MessageBuilder::create_message(Bytes::from_static(b"payload"), a.get_message_headers());
    t.do_send("/topic/foo", message.clone()).unwrap();
    assert!(
        ch.get_messages()[0]
            .get_headers()
            .is_same(message.get_headers())
    );
}

#[test]
fn simp_messaging_template_tests__do_send_with_stomp_headers() {
    let (t, ch) = template();
    let a = StompHeaderAccessor::create(StompCommand::SUBSCRIBE);
    a.set_destination(Some("/user/queue/foo"));
    let message = MessageBuilder::create_message(Bytes::new(), a.get_message_headers());
    t.do_send("/queue/foo-user123", message).unwrap();
    let sent = &ch.get_messages()[0];
    let sa = StompHeaderAccessor::get_accessor(sent.get_headers()).expect("a STOMP accessor");
    assert_eq!(sa.get_destination().as_deref(), Some("/queue/foo-user123"));
}

// --------------------------------------------------------- StringMessageConverterTests

fn text_message(payload: &[u8], ct: Option<MimeType>) -> Message<Bytes> {
    let b = MessageBuilder::with_payload(Bytes::copy_from_slice(payload));
    match ct {
        Some(ct) => b
            .set_header(MessageHeaders::CONTENT_TYPE, ct)
            .unwrap()
            .build(),
        None => b.build(),
    }
}

#[test]
fn string_message_converter_tests__from_byte_array_message() {
    let m = text_message(b"ABC", Some(MimeType::text_plain()));
    let c = StringMessageConverter::new();
    assert_eq!(
        from_message::<String>(&c, &m).unwrap().as_deref(),
        Some("ABC")
    );
}

#[test]
fn string_message_converter_tests__from_message_no_content_type_header() {
    let m = text_message(b"ABC", None);
    let c = StringMessageConverter::new();
    assert_eq!(
        from_message::<String>(&c, &m).unwrap().as_deref(),
        Some("ABC")
    );
}

#[test]
fn string_message_converter_tests__from_message_charset() {
    let payload = "H\u{e9}llo W\u{f6}rld";
    let latin1: Vec<u8> = payload.chars().map(|c| c as u8).collect();
    let ct = MimeType::with_charset("text", "plain", "ISO-8859-1").unwrap();
    let m = text_message(&latin1, Some(ct));
    let c = StringMessageConverter::new();
    assert_eq!(
        from_message::<String>(&c, &m).unwrap().as_deref(),
        Some(payload)
    );
}

#[test]
fn string_message_converter_tests__from_message_default_charset() {
    let payload = "H\u{e9}llo W\u{f6}rld";
    let m = text_message(payload.as_bytes(), None);
    let c = StringMessageConverter::new();
    assert_eq!(
        from_message::<String>(&c, &m).unwrap().as_deref(),
        Some(payload)
    );
}

#[test]
fn string_message_converter_tests__from_message_target_class_not_supported() {
    let m = text_message(b"ABC", None);
    let c = StringMessageConverter::new();
    assert_eq!(from_message::<i32>(&c, &m).unwrap(), None);
}

#[test]
fn string_message_converter_tests__from_message_byte_array() {
    let m = text_message(b"ABC", Some(MimeType::text_plain()));
    let c = StringMessageConverter::new();
    assert_eq!(
        from_message::<String>(&c, &m).unwrap().as_deref(),
        Some("ABC")
    );
}

#[test]
fn string_message_converter_tests__to_message() {
    let headers = MessageHeaders::new([(
        MessageHeaders::CONTENT_TYPE.to_string(),
        HeaderValue::MimeType(MimeType::text_plain()),
    )]);
    let c = StringMessageConverter::new();
    let m = c
        .to_message(&Payload::Str("ABC"), Some(&headers))
        .unwrap()
        .unwrap();
    assert_eq!(m.payload_str(), "ABC");
}

// -------------------------------------------- DestinationPatternsMessageConditionTests

fn condition(p: &[&str]) -> DestinationPatternsMessageCondition {
    DestinationPatternsMessageCondition::new(p)
}

fn message_to(destination: &str) -> MessageHeaders {
    MessageBuilder::with_payload(Bytes::new())
        .set_header(LOOKUP_DESTINATION_HEADER, destination)
        .unwrap()
        .build()
        .get_headers()
        .clone()
}

#[test]
fn destination_patterns_message_condition_tests__prepend_slash() {
    assert_eq!(condition(&["foo"]).get_patterns(), vs(&["/foo"]));
}

#[test]
fn destination_patterns_message_condition_tests__prepend_slash_with_custom_path_separator() {
    let c = DestinationPatternsMessageCondition::with_matcher(
        &["foo"],
        Arc::new(AntPathMatcher::with_separator(".")),
    );
    assert_eq!(c.get_patterns(), vs(&["foo"]));
}

#[test]
fn destination_patterns_message_condition_tests__prepend_non_empty_patterns_only() {
    assert_eq!(condition(&[""]).get_patterns(), vs(&[""]));
}

#[test]
fn destination_patterns_message_condition_tests__combine_empty_sets() {
    assert_eq!(condition(&[]).combine(&condition(&[])), condition(&[""]));
}

#[test]
fn destination_patterns_message_condition_tests__combine_one_pattern_with_empty_set() {
    assert_eq!(
        condition(&["/type1", "/type2"]).combine(&condition(&[])),
        condition(&["/type1", "/type2"])
    );
    assert_eq!(
        condition(&[]).combine(&condition(&["/method1", "/method2"])),
        condition(&["/method1", "/method2"])
    );
}

#[test]
fn destination_patterns_message_condition_tests__combine_multiple_patterns() {
    assert_eq!(
        condition(&["/t1", "/t2"]).combine(&condition(&["/m1", "/m2"])),
        condition(&["/t1/m1", "/t1/m2", "/t2/m1", "/t2/m2"])
    );
}

#[test]
fn destination_patterns_message_condition_tests__match_direct_path() {
    assert!(
        condition(&["/foo"])
            .get_matching_condition(&message_to("/foo"))
            .is_some()
    );
}

#[test]
fn destination_patterns_message_condition_tests__match_pattern() {
    assert!(
        condition(&["/foo/*"])
            .get_matching_condition(&message_to("/foo/bar"))
            .is_some()
    );
}

#[test]
fn destination_patterns_message_condition_tests__match_sort_patterns() {
    let m = condition(&["/**", "/foo/bar", "/foo/*"])
        .get_matching_condition(&message_to("/foo/bar"))
        .unwrap();
    assert_eq!(m, condition(&["/foo/bar", "/foo/*", "/**"]));
}

#[test]
fn destination_patterns_message_condition_tests__compare_equal_patterns() {
    let c1 = condition(&["/foo*"]);
    let c2 = condition(&["/foo*"]);
    assert_eq!(
        c1.compare_to(&c2, &message_to("/foo")),
        std::cmp::Ordering::Equal
    );
}

#[test]
fn destination_patterns_message_condition_tests__compare_pattern_specificity() {
    let c1 = condition(&["/fo*"]);
    let c2 = condition(&["/foo"]);
    assert_eq!(
        c1.compare_to(&c2, &message_to("/foo")),
        std::cmp::Ordering::Greater
    );
}

#[test]
fn destination_patterns_message_condition_tests__compare_number_of_matching_patterns() {
    let m = message_to("/foo");
    let m1 = condition(&["/foo", "bar"])
        .get_matching_condition(&m)
        .unwrap();
    let m2 = condition(&["/foo", "f*"])
        .get_matching_condition(&m)
        .unwrap();
    assert_eq!(m1.compare_to(&m2, &m), std::cmp::Ordering::Greater);
}
