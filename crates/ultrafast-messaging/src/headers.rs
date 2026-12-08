//! Message headers. Spring: `org.springframework.messaging.MessageHeaders`.
//!
//! Header values are typed ([`HeaderValue`]) instead of `Object`. A header map created by an
//! accessor ([`crate::MessageHeaderAccessor`]) stays linked to it, so
//! `MessageHeaderAccessor::get_accessor(message.get_headers())` returns the same accessor,
//! as Spring's `MutableMessageHeaders` does.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use indexmap::IndexMap;
use uuid::Uuid;

use crate::channel::MessageChannel;
use crate::error::MessagingException;
use crate::message::Message;
use crate::simp::SimpMessageType;
use crate::stomp::StompCommand;

/// Spring: `org.springframework.util.MimeType` (the `ultrafast-web` media type, which parses
/// and validates the same syntax).
pub type MimeType = ultrafast_web::MediaType;

/// Native (protocol) headers in insertion order. Spring: `LinkedMultiValueMap<String, String>`
/// stored under `nativeHeaders`.
pub type NativeHeaders = IndexMap<String, Vec<String>>;

/// The authenticated user of a session. Spring: `java.security.Principal`.
pub trait Principal: Send + Sync + fmt::Debug {
    /// Spring: `Principal#getName`.
    fn get_name(&self) -> String;
}

/// A principal that is just a name. Spring: a test `Principal` / `UsernamePasswordAuthenticationToken`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimplePrincipal(pub String);

impl SimplePrincipal {
    /// A principal named `name`.
    pub fn named(name: impl Into<String>) -> Arc<dyn Principal> {
        Arc::new(SimplePrincipal(name.into()))
    }
}

impl Principal for SimplePrincipal {
    fn get_name(&self) -> String {
        self.0.clone()
    }
}

/// Session attributes shared between the handshake, the session and every message of it.
/// Spring: the `Map<String, Object>` under `simpSessionAttributes`.
#[derive(Clone, Default)]
pub struct SessionAttributes(Arc<RwLock<HashMap<String, Arc<dyn Any + Send + Sync>>>>);

impl SessionAttributes {
    /// An empty attribute map.
    pub fn new() -> Self {
        Self::default()
    }
    /// Stores `value` under `name`.
    pub fn put<T: Any + Send + Sync>(&self, name: &str, value: T) {
        self.0
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), Arc::new(value));
    }
    /// The value under `name` if it is a `T`.
    pub fn get<T: Any + Send + Sync>(&self, name: &str) -> Option<Arc<T>> {
        let v = self
            .0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()?;
        v.downcast::<T>().ok()
    }
    /// Removes `name`; returns whether it was present.
    pub fn remove(&self, name: &str) -> bool {
        self.0
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(name)
            .is_some()
    }
    /// Whether `name` is present.
    pub fn contains(&self, name: &str) -> bool {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(name)
    }
    /// The attribute names.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        v.sort();
        v
    }
    fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for SessionAttributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.names())
    }
}

/// A header value. Spring stores `Object`s; these are the types the messaging stack uses.
#[derive(Clone)]
pub enum HeaderValue {
    /// `String`.
    Str(String),
    /// `Integer`.
    Int(i32),
    /// `Long`.
    Long(i64),
    /// `Boolean`.
    Bool(bool),
    /// `UUID` (the `id` header).
    Uuid(Uuid),
    /// `MimeType` (the `contentType` header).
    MimeType(MimeType),
    /// `SimpMessageType` (the `simpMessageType` header).
    MessageType(SimpMessageType),
    /// `StompCommand` (the `stompCommand` header).
    Command(StompCommand),
    /// `long[2]` (the `simpHeartbeat` header).
    Heartbeat([i64; 2]),
    /// The native header multi-map (the `nativeHeaders` header).
    Native(NativeHeaders),
    /// A nested message (`simpConnectMessage`, `simpDisconnectMessage`).
    Message(Arc<Message<Bytes>>),
    /// A `Principal` (`simpUser`).
    User(Arc<dyn Principal>),
    /// A `MessageChannel` (`replyChannel`, `errorChannel`).
    Channel(Arc<dyn MessageChannel>),
    /// Session attributes (`simpSessionAttributes`).
    Attributes(SessionAttributes),
    /// A secret that prints as `[PROTECTED]` (Spring: `StompPasscode`).
    Secret(String),
    /// Anything else.
    Any(Arc<dyn Any + Send + Sync>),
}

impl HeaderValue {
    /// The value as text, when it is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            HeaderValue::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The Java-like type name used in error messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            HeaderValue::Str(_) => "String",
            HeaderValue::Int(_) => "Integer",
            HeaderValue::Long(_) => "Long",
            HeaderValue::Bool(_) => "Boolean",
            HeaderValue::Uuid(_) => "UUID",
            HeaderValue::MimeType(_) => "MimeType",
            HeaderValue::MessageType(_) => "SimpMessageType",
            HeaderValue::Command(_) => "StompCommand",
            HeaderValue::Heartbeat(_) => "long[]",
            HeaderValue::Native(_) => "MultiValueMap",
            HeaderValue::Message(_) => "Message",
            HeaderValue::User(_) => "Principal",
            HeaderValue::Channel(_) => "MessageChannel",
            HeaderValue::Attributes(_) => "Map",
            HeaderValue::Secret(_) => "StompPasscode",
            HeaderValue::Any(_) => "Object",
        }
    }
}

/// Java `toString` of a native header map: `{a=[1, 2], b=[3]}`.
pub fn native_headers_to_string(map: &NativeHeaders) -> String {
    let body: Vec<String> = map
        .iter()
        .map(|(k, v)| format!("{k}=[{}]", v.join(", ")))
        .collect();
    format!("{{{}}}", body.join(", "))
}

impl fmt::Display for HeaderValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeaderValue::Str(s) => f.write_str(s),
            HeaderValue::Int(v) => write!(f, "{v}"),
            HeaderValue::Long(v) => write!(f, "{v}"),
            HeaderValue::Bool(v) => write!(f, "{v}"),
            HeaderValue::Uuid(v) => write!(f, "{v}"),
            HeaderValue::MimeType(v) => write!(f, "{v}"),
            HeaderValue::MessageType(v) => write!(f, "{v:?}"),
            HeaderValue::Command(v) => write!(f, "{v:?}"),
            HeaderValue::Heartbeat([a, b]) => write!(f, "[{a}, {b}]"),
            HeaderValue::Native(m) => f.write_str(&native_headers_to_string(m)),
            HeaderValue::Message(m) => write!(f, "{m:?}"),
            HeaderValue::User(p) => write!(f, "{}", p.get_name()),
            HeaderValue::Channel(_) => f.write_str("MessageChannel"),
            HeaderValue::Attributes(a) => write!(f, "{a:?}"),
            HeaderValue::Secret(_) => f.write_str("[PROTECTED]"),
            HeaderValue::Any(_) => f.write_str("Object"),
        }
    }
}

impl fmt::Debug for HeaderValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

fn data_ptr<T: ?Sized>(a: &Arc<T>) -> *const () {
    Arc::as_ptr(a) as *const ()
}

impl PartialEq for HeaderValue {
    fn eq(&self, other: &Self) -> bool {
        use HeaderValue::*;
        match (self, other) {
            (Str(a), Str(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Long(a), Long(b)) => a == b,
            (Bool(a), Bool(b)) => a == b,
            (Uuid(a), Uuid(b)) => a == b,
            (MimeType(a), MimeType(b)) => a == b,
            (MessageType(a), MessageType(b)) => a == b,
            (Command(a), Command(b)) => a == b,
            (Heartbeat(a), Heartbeat(b)) => a == b,
            (Native(a), Native(b)) => a == b,
            (Message(a), Message(b)) => Arc::ptr_eq(a, b) || a == b,
            (User(a), User(b)) => data_ptr(a) == data_ptr(b) || a.get_name() == b.get_name(),
            (Channel(a), Channel(b)) => data_ptr(a) == data_ptr(b),
            (Attributes(a), Attributes(b)) => a.ptr_eq(b),
            (Secret(a), Secret(b)) => a == b,
            (Any(a), Any(b)) => data_ptr(a) == data_ptr(b),
            _ => false,
        }
    }
}

macro_rules! header_from {
    ($($t:ty => $v:ident),* $(,)?) => {$(
        impl From<$t> for HeaderValue {
            fn from(v: $t) -> Self { HeaderValue::$v(v) }
        }
    )*};
}

header_from! {
    String => Str, i32 => Int, i64 => Long, bool => Bool, Uuid => Uuid, MimeType => MimeType,
    SimpMessageType => MessageType, StompCommand => Command, NativeHeaders => Native,
    Arc<Message<Bytes>> => Message, Arc<dyn Principal> => User,
    Arc<dyn MessageChannel> => Channel, SessionAttributes => Attributes,
}

impl From<&str> for HeaderValue {
    fn from(v: &str) -> Self {
        HeaderValue::Str(v.to_string())
    }
}

impl From<&String> for HeaderValue {
    fn from(v: &String) -> Self {
        HeaderValue::Str(v.clone())
    }
}

impl From<[i64; 2]> for HeaderValue {
    fn from(v: [i64; 2]) -> Self {
        HeaderValue::Heartbeat(v)
    }
}

impl From<Message<Bytes>> for HeaderValue {
    fn from(v: Message<Bytes>) -> Self {
        HeaderValue::Message(Arc::new(v))
    }
}

/// Typed access to a header value. Spring: `MessageHeaders#get(key, Class)`.
pub trait FromHeaderValue: Sized {
    /// The type name used in the "Incorrect type" error.
    const TYPE_NAME: &'static str;
    /// The value when it has this type.
    fn from_header(v: &HeaderValue) -> Option<Self>;
}

macro_rules! from_header {
    ($($t:ty => $v:ident as $name:literal),* $(,)?) => {$(
        impl FromHeaderValue for $t {
            const TYPE_NAME: &'static str = $name;
            fn from_header(v: &HeaderValue) -> Option<Self> {
                match v { HeaderValue::$v(x) => Some(x.clone()), _ => None }
            }
        }
    )*};
}

from_header! {
    String => Str as "String", i32 => Int as "Integer", i64 => Long as "Long",
    bool => Bool as "Boolean", Uuid => Uuid as "UUID", MimeType => MimeType as "MimeType",
    SimpMessageType => MessageType as "SimpMessageType", StompCommand => Command as "StompCommand",
    [i64; 2] => Heartbeat as "long[]", NativeHeaders => Native as "MultiValueMap",
    Arc<Message<Bytes>> => Message as "Message", Arc<dyn Principal> => User as "Principal",
    Arc<dyn MessageChannel> => Channel as "MessageChannel", SessionAttributes => Attributes as "Map",
}

/// Which accessor created a header map (Spring: the accessor class kept by
/// `MutableMessageHeaders`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessorKind {
    /// `MessageHeaderAccessor`.
    Plain,
    /// `NativeMessageHeaderAccessor`.
    Native,
    /// `SimpMessageHeaderAccessor`.
    Simp,
    /// `StompHeaderAccessor`.
    Stomp,
}

/// Generates message ids. Spring: `org.springframework.util.IdGenerator`.
pub type IdGenerator = Arc<dyn Fn() -> Uuid + Send + Sync>;

pub(crate) struct AccessorState {
    pub(crate) kind: AccessorKind,
    pub(crate) mutable: AtomicBool,
    pub(crate) leave_mutable: AtomicBool,
    pub(crate) modified: AtomicBool,
    pub(crate) enable_timestamp: AtomicBool,
    pub(crate) id_generator: RwLock<Option<IdGenerator>>,
}

impl AccessorState {
    pub(crate) fn new(kind: AccessorKind) -> Self {
        AccessorState {
            kind,
            mutable: AtomicBool::new(true),
            leave_mutable: AtomicBool::new(false),
            modified: AtomicBool::new(false),
            enable_timestamp: AtomicBool::new(false),
            id_generator: RwLock::new(None),
        }
    }
}

pub(crate) struct HeadersInner {
    pub(crate) map: RwLock<HashMap<String, HeaderValue>>,
    pub(crate) state: Option<AccessorState>,
}

/// Spring: `org.springframework.messaging.MessageHeaders` — an immutable header map with the
/// generated `id` and `timestamp`. Cloning shares the map (`is_same` stays true).
#[derive(Clone)]
pub struct MessageHeaders {
    pub(crate) inner: Arc<HeadersInner>,
}

/// Milliseconds since the epoch. Spring: `System.currentTimeMillis()`.
pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl MessageHeaders {
    /// Spring: `MessageHeaders.ID`.
    pub const ID: &'static str = "id";
    /// Spring: `MessageHeaders.TIMESTAMP`.
    pub const TIMESTAMP: &'static str = "timestamp";
    /// Spring: `MessageHeaders.CONTENT_TYPE`.
    pub const CONTENT_TYPE: &'static str = "contentType";
    /// Spring: `MessageHeaders.REPLY_CHANNEL`.
    pub const REPLY_CHANNEL: &'static str = "replyChannel";
    /// Spring: `MessageHeaders.ERROR_CHANNEL`.
    pub const ERROR_CHANNEL: &'static str = "errorChannel";
    /// Spring: `MessageHeaders.ID_VALUE_NONE` — pass it as the id to create headers without one.
    pub const ID_VALUE_NONE: Uuid = Uuid::nil();

    /// Spring: `new MessageHeaders(headers)`: a copy with a new `id` and the current `timestamp`.
    pub fn new(headers: impl IntoIterator<Item = (String, HeaderValue)>) -> Self {
        Self::with(headers, None, None)
    }

    /// Headers with only `id` and `timestamp`. Spring: `new MessageHeaders(null)`.
    pub fn empty() -> Self {
        Self::new(std::iter::empty())
    }

    /// Spring: `new MessageHeaders(headers, id, timestamp)`: `id` `None` generates one,
    /// [`Self::ID_VALUE_NONE`] leaves it out; `timestamp` `None` is now, negative leaves it out.
    pub fn with(
        headers: impl IntoIterator<Item = (String, HeaderValue)>,
        id: Option<Uuid>,
        timestamp: Option<i64>,
    ) -> Self {
        let mut map: HashMap<String, HeaderValue> = headers.into_iter().collect();
        match id {
            None => {
                map.insert(Self::ID.into(), HeaderValue::Uuid(Uuid::new_v4()));
            }
            Some(id) if id == Self::ID_VALUE_NONE => {
                map.remove(Self::ID);
            }
            Some(id) => {
                map.insert(Self::ID.into(), HeaderValue::Uuid(id));
            }
        }
        match timestamp {
            None => {
                map.insert(Self::TIMESTAMP.into(), HeaderValue::Long(now_millis()));
            }
            Some(t) if t < 0 => {
                map.remove(Self::TIMESTAMP);
            }
            Some(t) => {
                map.insert(Self::TIMESTAMP.into(), HeaderValue::Long(t));
            }
        }
        Self::from_raw(map, None)
    }

    /// Spring: `new MessageHeaders(other)`: copies the values with a new id and timestamp.
    pub fn copy_of(other: &MessageHeaders) -> Self {
        Self::new(other.to_map())
    }

    pub(crate) fn from_raw(
        map: HashMap<String, HeaderValue>,
        state: Option<AccessorState>,
    ) -> Self {
        MessageHeaders {
            inner: Arc::new(HeadersInner {
                map: RwLock::new(map),
                state,
            }),
        }
    }

    pub(crate) fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<String, HeaderValue>> {
        self.inner.map.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<String, HeaderValue>> {
        self.inner.map.write().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn state(&self) -> Option<&AccessorState> {
        self.inner.state.as_ref()
    }

    /// Spring: `get(key)`.
    pub fn get(&self, key: &str) -> Option<HeaderValue> {
        self.read().get(key).cloned()
    }

    /// Spring: `get(key, type)`: `Err` (IllegalArgumentException) when the value has another type.
    pub fn get_as<T: FromHeaderValue>(&self, key: &str) -> Result<Option<T>, MessagingException> {
        match self.get(key) {
            None => Ok(None),
            Some(v) => T::from_header(&v).map(Some).ok_or_else(|| {
                MessagingException::IllegalArgument(format!(
                    "Incorrect type specified for header '{key}'. Expected [{}] but actual type is [{}]",
                    T::TYPE_NAME,
                    v.type_name()
                ))
            }),
        }
    }

    /// Spring: `containsKey`.
    pub fn contains_key(&self, key: &str) -> bool {
        self.read().contains_key(key)
    }

    /// Spring: `size`.
    pub fn len(&self) -> usize {
        self.read().len()
    }

    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Spring: `keySet` (sorted for determinism).
    pub fn keys(&self) -> Vec<String> {
        let mut k: Vec<String> = self.read().keys().cloned().collect();
        k.sort();
        k
    }

    /// A copy of all headers.
    pub fn to_map(&self) -> HashMap<String, HeaderValue> {
        self.read().clone()
    }

    /// Spring: `getId`.
    pub fn get_id(&self) -> Option<Uuid> {
        match self.get(Self::ID) {
            Some(HeaderValue::Uuid(u)) => Some(u),
            Some(HeaderValue::Str(s)) => Uuid::parse_str(&s).ok(),
            _ => None,
        }
    }

    /// Spring: `getTimestamp`.
    pub fn get_timestamp(&self) -> Option<i64> {
        match self.get(Self::TIMESTAMP) {
            Some(HeaderValue::Long(t)) => Some(t),
            Some(HeaderValue::Str(s)) => s.parse().ok(),
            _ => None,
        }
    }

    /// Spring: `getReplyChannel`.
    pub fn get_reply_channel(&self) -> Option<HeaderValue> {
        self.get(Self::REPLY_CHANNEL)
    }

    /// Spring: `getErrorChannel`.
    pub fn get_error_channel(&self) -> Option<HeaderValue> {
        self.get(Self::ERROR_CHANNEL)
    }

    /// Whether both handles share one map (Java reference identity, `isSameAs`).
    pub fn is_same(&self, other: &MessageHeaders) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// The first native header value (Spring:
    /// `NativeMessageHeaderAccessor.getFirstNativeHeader(name, headers)`).
    pub fn first_native_header(&self, name: &str) -> Option<String> {
        match self.read().get(crate::accessor::NATIVE_HEADERS) {
            Some(HeaderValue::Native(m)) => m.get(name).and_then(|v| v.first().cloned()),
            _ => None,
        }
    }
}

impl PartialEq for MessageHeaders {
    fn eq(&self, other: &Self) -> bool {
        if self.is_same(other) {
            return true;
        }
        *self.read() == *other.read()
    }
}

impl fmt::Display for MessageHeaders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let map = self.read();
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        let body: Vec<String> = keys.iter().map(|k| format!("{k}={}", map[*k])).collect();
        write!(f, "{{{}}}", body.join(", "))
    }
}

impl fmt::Debug for MessageHeaders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

pub(crate) fn state_flag(flag: &AtomicBool) -> bool {
    flag.load(Ordering::SeqCst)
}
