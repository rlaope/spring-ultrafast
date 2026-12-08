//! Header accessors. Spring: `MessageHeaderAccessor` and `NativeMessageHeaderAccessor`.
//!
//! An accessor owns a mutable header map. `get_message_headers()` hands out that same map
//! (frozen unless `set_leave_mutable(true)`), and the map remembers its accessor, so
//! `MessageHeaderAccessor::get_accessor(message.get_headers())` returns it again. Accessors
//! are cheap handles: cloning one shares the map (Java reference semantics).

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use bytes::Bytes;
use uuid::Uuid;

use crate::channel::MessageChannel;
use crate::error::{MessagingException, illegal_argument, illegal_state};
use crate::headers::{
    AccessorKind, AccessorState, HeaderValue, IdGenerator, MessageHeaders, MimeType, NativeHeaders,
    now_millis, state_flag,
};
use crate::message::Message;

/// Spring: `NativeMessageHeaderAccessor.NATIVE_HEADERS`.
pub const NATIVE_HEADERS: &str = "nativeHeaders";

/// Spring: `org.springframework.messaging.support.MessageHeaderAccessor` (with the native
/// header operations of `NativeMessageHeaderAccessor`).
#[derive(Clone)]
pub struct MessageHeaderAccessor {
    pub(crate) headers: MessageHeaders,
}

impl Default for MessageHeaderAccessor {
    fn default() -> Self {
        Self::new()
    }
}

fn is_read_only(name: &str) -> bool {
    name == MessageHeaders::ID || name == MessageHeaders::TIMESTAMP
}

/// Spring: `PatternMatchUtils.simpleMatch` (`*` wildcards).
pub fn simple_match(pattern: &str, s: &str) -> bool {
    let Some(first) = pattern.find('*') else {
        return pattern == s;
    };
    if first == 0 {
        if pattern.len() == 1 {
            return true;
        }
        let rest = &pattern[1..];
        let Some(next) = rest.find('*') else {
            return s.ends_with(rest);
        };
        let part = &rest[..next];
        if part.is_empty() {
            return simple_match(rest, s);
        }
        let mut i = 0;
        while let Some(p) = s[i..].find(part) {
            let at = i + p;
            if simple_match(&rest[next..], &s[at + part.len()..]) {
                return true;
            }
            i = at + 1;
        }
        return false;
    }
    s.len() >= first
        && pattern[..first] == s[..first]
        && simple_match(&pattern[first..], &s[first..])
}

impl MessageHeaderAccessor {
    /// Spring: `new MessageHeaderAccessor()`.
    pub fn new() -> Self {
        Self::with_kind(AccessorKind::Plain, HashMap::new())
    }

    /// Spring: `new MessageHeaderAccessor(message)`: a mutable copy of the message's headers
    /// without `id` and `timestamp`.
    pub fn from_headers(headers: &MessageHeaders) -> Self {
        Self::copy_of(AccessorKind::Plain, headers)
    }

    /// Spring: `MessageHeaderAccessor.fromMap(map)`.
    pub fn from_map(map: impl IntoIterator<Item = (String, HeaderValue)>) -> Self {
        let mut map: HashMap<String, HeaderValue> = map.into_iter().collect();
        map.remove(MessageHeaders::ID);
        map.remove(MessageHeaders::TIMESTAMP);
        Self::with_kind(AccessorKind::Plain, map)
    }

    /// Spring: `new NativeMessageHeaderAccessor()`.
    pub fn native() -> Self {
        Self::with_kind(AccessorKind::Native, HashMap::new())
    }

    /// Spring: `new NativeMessageHeaderAccessor(nativeHeaders)` (an empty map adds nothing).
    pub fn native_with(native: NativeHeaders) -> Self {
        let a = Self::native();
        if !native.is_empty() {
            a.put(NATIVE_HEADERS, Some(HeaderValue::Native(native)));
        }
        a
    }

    /// Spring: `new NativeMessageHeaderAccessor(message)`.
    pub fn native_from_headers(headers: &MessageHeaders) -> Self {
        Self::copy_of(AccessorKind::Native, headers)
    }

    pub(crate) fn copy_of(kind: AccessorKind, headers: &MessageHeaders) -> Self {
        let mut map = headers.to_map();
        map.remove(MessageHeaders::ID);
        map.remove(MessageHeaders::TIMESTAMP);
        Self::with_kind(kind, map)
    }

    pub(crate) fn with_kind(kind: AccessorKind, map: HashMap<String, HeaderValue>) -> Self {
        MessageHeaderAccessor {
            headers: MessageHeaders::from_raw(map, Some(AccessorState::new(kind))),
        }
    }

    fn st(&self) -> &AccessorState {
        // Every accessor is created with a state (see `with_kind`).
        self.headers
            .state()
            .unwrap_or_else(|| unreachable!("accessor headers always carry a state"))
    }

    /// The accessor type that created the headers.
    pub fn kind(&self) -> AccessorKind {
        self.st().kind
    }

    /// Spring: `MessageHeaderAccessor.getAccessor(messageHeaders, MessageHeaderAccessor.class)`:
    /// the accessor whose `get_message_headers()` produced these headers.
    pub fn get_accessor(headers: &MessageHeaders) -> Option<MessageHeaderAccessor> {
        headers.state().map(|_| MessageHeaderAccessor {
            headers: headers.clone(),
        })
    }

    /// Spring: `MessageHeaderAccessor.getAccessor(message, MessageHeaderAccessor.class)`.
    pub fn get_accessor_of<T>(message: &Message<T>) -> Option<MessageHeaderAccessor> {
        Self::get_accessor(message.get_headers())
    }

    /// Spring: `MessageHeaderAccessor.getMutableAccessor(message)`: the message's accessor when
    /// it is still mutable, otherwise a new accessor of the same kind that copies the headers.
    pub fn get_mutable_accessor<T>(message: &Message<T>) -> MessageHeaderAccessor {
        if let Some(a) = Self::get_accessor(message.get_headers()) {
            if a.is_mutable() {
                return a;
            }
            return match a.kind() {
                AccessorKind::Plain => Self::from_headers(message.get_headers()),
                AccessorKind::Native => Self::copy_of(AccessorKind::Native, message.get_headers()),
                AccessorKind::Simp => {
                    crate::simp::SimpMessageHeaderAccessor::wrap_headers(message.get_headers())
                        .0
                        .clone()
                }
                AccessorKind::Stomp => {
                    crate::stomp::StompHeaderAccessor::wrap_headers(message.get_headers())
                        .0
                        .0
                        .clone()
                }
            };
        }
        Self::from_headers(message.get_headers())
    }

    /// Whether both accessors share one header map (Java `isSameAs`).
    pub fn is_same(&self, other: &MessageHeaderAccessor) -> bool {
        self.headers.is_same(&other.headers)
    }

    /// Spring: `setLeaveMutable`.
    pub fn set_leave_mutable(&self, leave_mutable: bool) -> Result<(), MessagingException> {
        if !self.is_mutable() {
            return Err(illegal_state("Already immutable"));
        }
        self.st()
            .leave_mutable
            .store(leave_mutable, Ordering::SeqCst);
        Ok(())
    }

    /// Spring: `setImmutable`: fills in `id` (unless the id generator returns
    /// `ID_VALUE_NONE`) and, when enabled, `timestamp`, then freezes the map.
    pub fn set_immutable(&self) {
        let st = self.st();
        if !st.mutable.load(Ordering::SeqCst) {
            return;
        }
        if self.headers.get_id().is_none() {
            let id = match st
                .id_generator
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                Some(g) => g(),
                None => Uuid::new_v4(),
            };
            if id != MessageHeaders::ID_VALUE_NONE {
                self.headers
                    .write()
                    .insert(MessageHeaders::ID.into(), HeaderValue::Uuid(id));
            }
        }
        if self.headers.get_timestamp().is_none() && state_flag(&st.enable_timestamp) {
            self.headers.write().insert(
                MessageHeaders::TIMESTAMP.into(),
                HeaderValue::Long(now_millis()),
            );
        }
        st.mutable.store(false, Ordering::SeqCst);
    }

    /// Spring: `isMutable`.
    pub fn is_mutable(&self) -> bool {
        state_flag(&self.st().mutable)
    }

    /// Spring: `isModified`.
    pub fn is_modified(&self) -> bool {
        state_flag(&self.st().modified)
    }

    pub(crate) fn set_modified(&self, v: bool) {
        self.st().modified.store(v, Ordering::SeqCst);
    }

    /// Spring: `setEnableTimestamp` (used by `IdTimestampMessageHeaderInitializer`).
    pub fn set_enable_timestamp(&self, enable: bool) {
        self.st().enable_timestamp.store(enable, Ordering::SeqCst);
    }

    /// Spring: `setIdGenerator`. A generator returning `MessageHeaders::ID_VALUE_NONE`
    /// disables the `id` header.
    pub fn set_id_generator(&self, generator: IdGenerator) {
        *self
            .st()
            .id_generator
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(generator);
    }

    /// Spring: `getMessageHeaders`: the accessor's own header map, frozen first unless
    /// `set_leave_mutable(true)` was called.
    pub fn get_message_headers(&self) -> MessageHeaders {
        if !state_flag(&self.st().leave_mutable) {
            self.set_immutable();
        }
        self.headers.clone()
    }

    /// Spring: `toMessageHeaders`: an immutable copy with a fresh `id` and `timestamp`.
    pub fn to_message_headers(&self) -> MessageHeaders {
        MessageHeaders::new(self.headers.to_map())
    }

    /// Spring: `toMap`.
    pub fn to_map(&self) -> HashMap<String, HeaderValue> {
        self.headers.to_map()
    }

    /// Spring: `getHeader`.
    pub fn get_header(&self, name: &str) -> Option<HeaderValue> {
        self.headers.get(name)
    }

    fn verify_type(name: &str, value: &HeaderValue) -> Result<(), MessagingException> {
        if (name == MessageHeaders::ERROR_CHANNEL || name == MessageHeaders::REPLY_CHANNEL)
            && !matches!(value, HeaderValue::Channel(_) | HeaderValue::Str(_))
        {
            return Err(illegal_argument(format!(
                "'{name}' header value must be a MessageChannel or String"
            )));
        }
        Ok(())
    }

    /// Spring: `setHeader(name, value)`; `None` removes the header.
    pub fn set_header(
        &self,
        name: &str,
        value: Option<HeaderValue>,
    ) -> Result<(), MessagingException> {
        if is_read_only(name) {
            return Err(illegal_argument(format!("'{name}' header is read-only")));
        }
        match value {
            Some(v) => {
                Self::verify_type(name, &v)?;
                if self.headers.get(name).as_ref() != Some(&v) {
                    self.require_mutable()?;
                    self.set_modified(true);
                    self.headers.write().insert(name.to_string(), v);
                }
            }
            None => {
                if self.headers.contains_key(name) {
                    self.require_mutable()?;
                    self.set_modified(true);
                    self.headers.write().remove(name);
                }
            }
        }
        Ok(())
    }

    /// Sets a header the caller knows to be writable (not read-only, accessor mutable).
    /// Spring throws `IllegalStateException` here too when the accessor is already immutable.
    pub(crate) fn put(&self, name: &str, value: Option<HeaderValue>) {
        if let Err(e) = self.set_header(name, value) {
            panic!("{e}");
        }
    }

    fn require_mutable(&self) -> Result<(), MessagingException> {
        if self.is_mutable() {
            Ok(())
        } else {
            Err(illegal_state("Already immutable"))
        }
    }

    /// Spring: `setHeaderIfAbsent`.
    pub fn set_header_if_absent(
        &self,
        name: &str,
        value: HeaderValue,
    ) -> Result<(), MessagingException> {
        if self.get_header(name).is_none() {
            self.set_header(name, Some(value))?;
        }
        Ok(())
    }

    /// Spring: `removeHeader` (read-only headers are ignored).
    pub fn remove_header(&self, name: &str) {
        if !name.is_empty() && !is_read_only(name) {
            let _ = self.set_header(name, None);
        }
    }

    /// Spring: `removeHeaders(patterns...)`.
    pub fn remove_headers(&self, patterns: &[&str]) {
        let mut names = Vec::new();
        for p in patterns.iter().filter(|p| !p.is_empty()) {
            if p.contains('*') {
                names.extend(
                    self.headers
                        .keys()
                        .into_iter()
                        .filter(|k| simple_match(p, k)),
                );
            } else {
                names.push((*p).to_string());
            }
        }
        for n in names {
            self.remove_header(&n);
        }
    }

    /// Spring: `copyHeaders` (read-only headers are skipped).
    pub fn copy_headers<I, K>(&self, headers: I) -> Result<(), MessagingException>
    where
        I: IntoIterator<Item = (K, HeaderValue)>,
        K: AsRef<str>,
    {
        for (k, v) in headers {
            if !is_read_only(k.as_ref()) {
                self.set_header(k.as_ref(), Some(v))?;
            }
        }
        Ok(())
    }

    /// Spring: `copyHeadersIfAbsent`.
    pub fn copy_headers_if_absent<I, K>(&self, headers: I) -> Result<(), MessagingException>
    where
        I: IntoIterator<Item = (K, HeaderValue)>,
        K: AsRef<str>,
    {
        for (k, v) in headers {
            if !is_read_only(k.as_ref()) {
                self.set_header_if_absent(k.as_ref(), v)?;
            }
        }
        Ok(())
    }

    /// Spring: `getId`.
    pub fn get_id(&self) -> Option<Uuid> {
        self.headers.get_id()
    }

    /// Spring: `getTimestamp`.
    pub fn get_timestamp(&self) -> Option<i64> {
        self.headers.get_timestamp()
    }

    /// Spring: `setContentType`.
    pub fn set_content_type(&self, content_type: MimeType) {
        self.put(MessageHeaders::CONTENT_TYPE, Some(content_type.into()));
    }

    /// Spring: `getContentType` (a string value is parsed).
    pub fn get_content_type(&self) -> Option<MimeType> {
        match self.get_header(MessageHeaders::CONTENT_TYPE)? {
            HeaderValue::MimeType(m) => Some(m),
            HeaderValue::Str(s) => MimeType::parse_media_type(&s).ok(),
            _ => None,
        }
    }

    /// Spring: `setReplyChannelName`.
    pub fn set_reply_channel_name(&self, name: &str) {
        self.put(MessageHeaders::REPLY_CHANNEL, Some(name.into()));
    }

    /// Spring: `setReplyChannel`.
    pub fn set_reply_channel(&self, channel: Arc<dyn MessageChannel>) {
        self.put(MessageHeaders::REPLY_CHANNEL, Some(channel.into()));
    }

    /// Spring: `getReplyChannel`.
    pub fn get_reply_channel(&self) -> Option<HeaderValue> {
        self.get_header(MessageHeaders::REPLY_CHANNEL)
    }

    /// Spring: `setErrorChannelName`.
    pub fn set_error_channel_name(&self, name: &str) {
        self.put(MessageHeaders::ERROR_CHANNEL, Some(name.into()));
    }

    /// Spring: `getErrorChannel`.
    pub fn get_error_channel(&self) -> Option<HeaderValue> {
        self.get_header(MessageHeaders::ERROR_CHANNEL)
    }

    /// Spring: `isReadableContentType`: JSON, XML, `text/*`, `*+json`, `*+xml`.
    pub fn is_readable_content_type(&self) -> bool {
        let Some(ct) = self.get_content_type() else {
            return false;
        };
        let t = ct.get_type();
        let s = ct.get_subtype();
        t == "text"
            || (t == "application"
                && (s == "json" || s == "xml" || s.ends_with("+json") || s.ends_with("+xml")))
    }

    // ------------------------------------------------------------------ native headers

    /// Spring: `getNativeHeaders`.
    pub fn get_native_headers(&self) -> Option<NativeHeaders> {
        match self.get_header(NATIVE_HEADERS)? {
            HeaderValue::Native(m) => Some(m),
            _ => None,
        }
    }

    /// Spring: `toNativeHeaderMap`: a copy (empty when there are none).
    pub fn to_native_header_map(&self) -> NativeHeaders {
        self.get_native_headers().unwrap_or_default()
    }

    fn with_native_mut<R>(&self, f: impl FnOnce(&mut NativeHeaders) -> R) -> R {
        let mut map = self.headers.write();
        let entry = map
            .entry(NATIVE_HEADERS.to_string())
            .or_insert_with(|| HeaderValue::Native(NativeHeaders::new()));
        if !matches!(entry, HeaderValue::Native(_)) {
            *entry = HeaderValue::Native(NativeHeaders::new());
        }
        match entry {
            HeaderValue::Native(m) => f(m),
            _ => unreachable!("native headers entry was just set"),
        }
    }

    fn assert_mutable(&self) {
        if !self.is_mutable() {
            panic!("IllegalStateException: Already immutable");
        }
    }

    /// Spring: `containsNativeHeader`.
    pub fn contains_native_header(&self, name: &str) -> bool {
        self.get_native_headers()
            .is_some_and(|m| m.contains_key(name))
    }

    /// Spring: `getNativeHeader`.
    pub fn get_native_header(&self, name: &str) -> Option<Vec<String>> {
        self.get_native_headers()?.get(name).cloned()
    }

    /// Spring: `getFirstNativeHeader`.
    pub fn get_first_native_header(&self, name: &str) -> Option<String> {
        self.get_native_headers()?
            .get(name)
            .and_then(|v| v.first().cloned())
    }

    /// Spring: `setNativeHeader`; `None` removes it. Panics like Spring's
    /// `IllegalStateException` when the accessor is immutable.
    pub fn set_native_header(&self, name: &str, value: Option<&str>) {
        self.assert_mutable();
        match value {
            None => {
                if self.contains_native_header(name) {
                    self.set_modified(true);
                    self.with_native_mut(|m| m.shift_remove(name));
                }
            }
            Some(v) => {
                self.set_modified(true);
                self.with_native_mut(|m| {
                    m.insert(name.to_string(), vec![v.to_string()]);
                });
            }
        }
    }

    /// Spring: `setNativeHeaderValues`.
    pub fn set_native_header_values(&self, name: &str, values: Option<Vec<String>>) {
        self.assert_mutable();
        match values {
            None => {
                if self.contains_native_header(name) {
                    self.set_modified(true);
                    self.with_native_mut(|m| m.shift_remove(name));
                }
            }
            Some(v) => {
                self.set_modified(true);
                self.with_native_mut(|m| {
                    m.insert(name.to_string(), v);
                });
            }
        }
    }

    /// Spring: `addNativeHeader`.
    pub fn add_native_header(&self, name: &str, value: Option<&str>) {
        self.assert_mutable();
        let Some(v) = value else { return };
        self.with_native_mut(|m| {
            m.entry(name.to_string()).or_default().push(v.to_string());
        });
        self.set_modified(true);
    }

    /// Spring: `addNativeHeaders`.
    pub fn add_native_headers(&self, headers: &NativeHeaders) {
        for (k, vs) in headers {
            for v in vs {
                self.add_native_header(k, Some(v));
            }
        }
    }

    /// Spring: `removeNativeHeader`.
    pub fn remove_native_header(&self, name: &str) -> Option<Vec<String>> {
        self.assert_mutable();
        if !self.contains_native_header(name) {
            return None;
        }
        self.set_modified(true);
        self.with_native_mut(|m| m.shift_remove(name))
    }

    /// Spring: `getShortLogMessage` of the plain accessor.
    pub fn get_short_log_message(&self, payload: &Bytes) -> String {
        format!("headers={}{}", self.headers, self.short_payload(payload))
    }

    /// Spring: `getDetailedLogMessage` of the plain accessor (the payload is not truncated).
    pub fn get_detailed_log_message_plain(&self, payload: &Bytes) -> String {
        if payload.is_empty() || !self.is_readable_content_type() {
            return format!("headers={} payload=byte[{}]", self.headers, payload.len());
        }
        format!(
            "headers={} payload={}",
            self.headers,
            String::from_utf8_lossy(payload)
        )
    }

    pub(crate) fn short_payload(&self, payload: &Bytes) -> String {
        if payload.is_empty() || !self.is_readable_content_type() {
            return format!(" payload=byte[{}]", payload.len());
        }
        if payload.len() < 80 {
            format!(" payload={}", String::from_utf8_lossy(payload))
        } else {
            format!(
                " payload={}...(truncated)",
                String::from_utf8_lossy(&payload[..80])
            )
        }
    }
}

impl fmt::Display for MessageHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MessageHeaderAccessor [headers={}]", self.headers)
    }
}

impl fmt::Debug for MessageHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Spring: `org.springframework.messaging.support.MessageHeaderInitializer`.
pub trait MessageHeaderInitializer: Send + Sync {
    /// Spring: `initHeaders`.
    fn init_headers(&self, accessor: &MessageHeaderAccessor);
}

/// Spring: `IdTimestampMessageHeaderInitializer`: sets the id generator and timestamp policy.
#[derive(Clone, Default)]
pub struct IdTimestampMessageHeaderInitializer {
    id_generator: Option<IdGenerator>,
    enable_timestamp: bool,
}

impl IdTimestampMessageHeaderInitializer {
    /// A new initializer (default id generation, no timestamp).
    pub fn new() -> Self {
        Self::default()
    }
    /// Spring: `setIdGenerator`.
    pub fn set_id_generator(&mut self, generator: IdGenerator) {
        self.id_generator = Some(generator);
    }
    /// Spring: `setDisableIdGeneration`.
    pub fn set_disable_id_generation(&mut self) {
        self.id_generator = Some(Arc::new(|| MessageHeaders::ID_VALUE_NONE));
    }
    /// Spring: `setEnableTimestamp`.
    pub fn set_enable_timestamp(&mut self, enable: bool) {
        self.enable_timestamp = enable;
    }
    /// Spring: `isEnableTimestamp`.
    pub fn is_enable_timestamp(&self) -> bool {
        self.enable_timestamp
    }
}

impl MessageHeaderInitializer for IdTimestampMessageHeaderInitializer {
    fn init_headers(&self, accessor: &MessageHeaderAccessor) {
        if let Some(g) = &self.id_generator {
            accessor.set_id_generator(g.clone());
        }
        accessor.set_enable_timestamp(self.enable_timestamp);
    }
}

/// Spring: `org.springframework.messaging.support.ErrorMessage`: a message whose payload is
/// an error, optionally carrying the message that failed.
#[derive(Clone, Debug)]
pub struct ErrorMessage {
    /// The failure.
    pub payload: Arc<MessagingException>,
    /// Headers.
    pub headers: MessageHeaders,
    /// Spring: `getOriginalMessage`.
    pub original_message: Option<Message<Bytes>>,
}

impl ErrorMessage {
    /// Spring: `new ErrorMessage(payload, headers, originalMessage)`.
    pub fn new(
        payload: Arc<MessagingException>,
        headers: HashMap<String, HeaderValue>,
        original_message: Option<Message<Bytes>>,
    ) -> Self {
        ErrorMessage {
            payload,
            headers: MessageHeaders::new(headers),
            original_message,
        }
    }
}
