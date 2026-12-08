//! Simple messaging protocol headers. Spring: `org.springframework.messaging.simp`
//! (`SimpMessageType`, `SimpMessageHeaderAccessor`).

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use bytes::Bytes;

use crate::accessor::{
    IdTimestampMessageHeaderInitializer, MessageHeaderAccessor, MessageHeaderInitializer,
};
use crate::headers::{
    AccessorKind, HeaderValue, MessageHeaders, NativeHeaders, Principal, SessionAttributes,
};
use crate::message::Message;

/// Spring: `org.springframework.messaging.simp.SimpMessageType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub enum SimpMessageType {
    /// `CONNECT`.
    CONNECT,
    /// `CONNECT_ACK`.
    CONNECT_ACK,
    /// `MESSAGE`.
    MESSAGE,
    /// `SUBSCRIBE`.
    SUBSCRIBE,
    /// `UNSUBSCRIBE`.
    UNSUBSCRIBE,
    /// `HEARTBEAT`.
    HEARTBEAT,
    /// `DISCONNECT`.
    DISCONNECT,
    /// `DISCONNECT_ACK`.
    DISCONNECT_ACK,
    /// `OTHER`.
    OTHER,
}

impl fmt::Display for SimpMessageType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Spring: `org.springframework.messaging.simp.SimpMessageHeaderAccessor`: typed access to the
/// `simp*` headers on top of [`MessageHeaderAccessor`] (which it derefs to).
#[derive(Clone)]
pub struct SimpMessageHeaderAccessor(pub MessageHeaderAccessor);

impl Deref for SimpMessageHeaderAccessor {
    type Target = MessageHeaderAccessor;
    fn deref(&self) -> &MessageHeaderAccessor {
        &self.0
    }
}

fn simp_initializer() -> IdTimestampMessageHeaderInitializer {
    // Spring: ids are disabled and timestamps off for simp messages.
    let mut i = IdTimestampMessageHeaderInitializer::new();
    i.set_disable_id_generation();
    i.set_enable_timestamp(false);
    i
}

impl SimpMessageHeaderAccessor {
    /// Spring: `SimpMessageHeaderAccessor.DESTINATION_HEADER`.
    pub const DESTINATION_HEADER: &'static str = "simpDestination";
    /// Spring: `MESSAGE_TYPE_HEADER`.
    pub const MESSAGE_TYPE_HEADER: &'static str = "simpMessageType";
    /// Spring: `SESSION_ID_HEADER`.
    pub const SESSION_ID_HEADER: &'static str = "simpSessionId";
    /// Spring: `SESSION_ATTRIBUTES`.
    pub const SESSION_ATTRIBUTES: &'static str = "simpSessionAttributes";
    /// Spring: `SUBSCRIPTION_ID_HEADER`.
    pub const SUBSCRIPTION_ID_HEADER: &'static str = "simpSubscriptionId";
    /// Spring: `USER_HEADER`.
    pub const USER_HEADER: &'static str = "simpUser";
    /// Spring: `CONNECT_MESSAGE_HEADER`.
    pub const CONNECT_MESSAGE_HEADER: &'static str = "simpConnectMessage";
    /// Spring: `DISCONNECT_MESSAGE_HEADER`.
    pub const DISCONNECT_MESSAGE_HEADER: &'static str = "simpDisconnectMessage";
    /// Spring: `HEART_BEAT_HEADER`.
    pub const HEART_BEAT_HEADER: &'static str = "simpHeartbeat";
    /// Spring: `ORIGINAL_DESTINATION`.
    pub const ORIGINAL_DESTINATION: &'static str = "simpOrigDestination";
    /// Spring: `IGNORE_ERROR`.
    pub const IGNORE_ERROR: &'static str = "simpIgnoreError";

    pub(crate) fn new_typed(
        kind: AccessorKind,
        message_type: SimpMessageType,
        native: Option<NativeHeaders>,
    ) -> Self {
        let a = MessageHeaderAccessor::with_kind(kind, Default::default());
        if let Some(n) = native.filter(|n| !n.is_empty()) {
            a.put(
                crate::accessor::NATIVE_HEADERS,
                Some(HeaderValue::Native(n)),
            );
        }
        a.put(Self::MESSAGE_TYPE_HEADER, Some(message_type.into()));
        simp_initializer().init_headers(&a);
        SimpMessageHeaderAccessor(a)
    }

    /// Spring: `SimpMessageHeaderAccessor.create()` (type `MESSAGE`).
    pub fn create() -> Self {
        Self::create_with(SimpMessageType::MESSAGE)
    }

    /// Spring: `SimpMessageHeaderAccessor.create(messageType)`.
    pub fn create_with(message_type: SimpMessageType) -> Self {
        Self::new_typed(AccessorKind::Simp, message_type, None)
    }

    pub(crate) fn wrap_headers_kind(kind: AccessorKind, headers: &MessageHeaders) -> Self {
        let a = MessageHeaderAccessor::copy_of(kind, headers);
        simp_initializer().init_headers(&a);
        SimpMessageHeaderAccessor(a)
    }

    /// Spring: `SimpMessageHeaderAccessor.wrap(message)`: a mutable copy of the headers.
    pub fn wrap<T>(message: &Message<T>) -> Self {
        Self::wrap_headers(message.get_headers())
    }

    /// [`Self::wrap`] for a header map.
    pub fn wrap_headers(headers: &MessageHeaders) -> Self {
        Self::wrap_headers_kind(AccessorKind::Simp, headers)
    }

    /// Spring: `MessageHeaderAccessor.getAccessor(headers, SimpMessageHeaderAccessor.class)`:
    /// the simp (or STOMP) accessor that created these headers.
    pub fn get_accessor(headers: &MessageHeaders) -> Option<Self> {
        let a = MessageHeaderAccessor::get_accessor(headers)?;
        matches!(a.kind(), AccessorKind::Simp | AccessorKind::Stomp)
            .then_some(SimpMessageHeaderAccessor(a))
    }

    /// Spring: `setMessageTypeIfNotSet`.
    pub fn set_message_type_if_not_set(&self, message_type: SimpMessageType) {
        if self.get_message_type().is_none() {
            self.put(Self::MESSAGE_TYPE_HEADER, Some(message_type.into()));
        }
    }

    /// Spring: `getMessageType`.
    pub fn get_message_type(&self) -> Option<SimpMessageType> {
        Self::message_type_of(&self.headers)
    }

    /// Spring: `setDestination` (`None` removes it).
    pub fn set_destination(&self, destination: Option<&str>) {
        self.put(Self::DESTINATION_HEADER, destination.map(Into::into));
    }

    /// Spring: `getDestination`.
    pub fn get_destination(&self) -> Option<String> {
        Self::destination_of(&self.headers)
    }

    /// Spring: `setSubscriptionId`.
    pub fn set_subscription_id(&self, id: Option<&str>) {
        self.put(Self::SUBSCRIPTION_ID_HEADER, id.map(Into::into));
    }

    /// Spring: `getSubscriptionId`.
    pub fn get_subscription_id(&self) -> Option<String> {
        Self::subscription_id_of(&self.headers)
    }

    /// Spring: `setSessionId`.
    pub fn set_session_id(&self, id: Option<&str>) {
        self.put(Self::SESSION_ID_HEADER, id.map(Into::into));
    }

    /// Spring: `getSessionId`.
    pub fn get_session_id(&self) -> Option<String> {
        Self::session_id_of(&self.headers)
    }

    /// Spring: `setSessionAttributes`.
    pub fn set_session_attributes(&self, attributes: Option<SessionAttributes>) {
        self.put(Self::SESSION_ATTRIBUTES, attributes.map(Into::into));
    }

    /// Spring: `getSessionAttributes`.
    pub fn get_session_attributes(&self) -> Option<SessionAttributes> {
        Self::session_attributes_of(&self.headers)
    }

    /// Spring: `setUser`.
    pub fn set_user(&self, user: Option<Arc<dyn Principal>>) {
        self.put(Self::USER_HEADER, user.map(Into::into));
    }

    /// Spring: `getUser`.
    pub fn get_user(&self) -> Option<Arc<dyn Principal>> {
        Self::user_of(&self.headers)
    }

    /// Sets `simpHeartbeat`.
    pub fn set_heartbeat_header(&self, heartbeat: Option<[i64; 2]>) {
        self.put(Self::HEART_BEAT_HEADER, heartbeat.map(Into::into));
    }

    /// Sets a nested message header (`simpConnectMessage`, `simpDisconnectMessage`).
    pub fn set_message_header(&self, name: &str, message: Message<Bytes>) {
        self.put(name, Some(message.into()));
    }

    /// Spring: `getDetailedLogMessage` for non-STOMP accessors.
    pub fn get_detailed_log_message(&self, payload: Option<&Bytes>) -> String {
        format!(
            "{} {}",
            self.get_message_type()
                .map(|t| t.to_string())
                .unwrap_or_default(),
            match payload {
                Some(p) => self.get_short_log_message(p),
                None => format!("headers={}", self.headers),
            }
        )
    }

    // ----------------------------------------------------------- static header getters

    /// Spring: `SimpMessageHeaderAccessor.getMessageType(headers)`.
    pub fn message_type_of(headers: &MessageHeaders) -> Option<SimpMessageType> {
        match headers.get(Self::MESSAGE_TYPE_HEADER)? {
            HeaderValue::MessageType(t) => Some(t),
            _ => None,
        }
    }

    /// Spring: `getDestination(headers)`.
    pub fn destination_of(headers: &MessageHeaders) -> Option<String> {
        headers
            .get(Self::DESTINATION_HEADER)?
            .as_str()
            .map(str::to_string)
    }

    /// Spring: `getSubscriptionId(headers)`.
    pub fn subscription_id_of(headers: &MessageHeaders) -> Option<String> {
        headers
            .get(Self::SUBSCRIPTION_ID_HEADER)?
            .as_str()
            .map(str::to_string)
    }

    /// Spring: `getSessionId(headers)`.
    pub fn session_id_of(headers: &MessageHeaders) -> Option<String> {
        headers
            .get(Self::SESSION_ID_HEADER)?
            .as_str()
            .map(str::to_string)
    }

    /// Spring: `getSessionAttributes(headers)`.
    pub fn session_attributes_of(headers: &MessageHeaders) -> Option<SessionAttributes> {
        match headers.get(Self::SESSION_ATTRIBUTES)? {
            HeaderValue::Attributes(a) => Some(a),
            _ => None,
        }
    }

    /// Spring: `getUser(headers)`.
    pub fn user_of(headers: &MessageHeaders) -> Option<Arc<dyn Principal>> {
        match headers.get(Self::USER_HEADER)? {
            HeaderValue::User(u) => Some(u),
            _ => None,
        }
    }

    /// Spring: `getHeartbeat(headers)`.
    pub fn heartbeat_of(headers: &MessageHeaders) -> Option<[i64; 2]> {
        match headers.get(Self::HEART_BEAT_HEADER)? {
            HeaderValue::Heartbeat(h) => Some(h),
            _ => None,
        }
    }

    /// A nested message header (`simpConnectMessage`, `simpDisconnectMessage`).
    pub fn message_header_of(headers: &MessageHeaders, name: &str) -> Option<Arc<Message<Bytes>>> {
        match headers.get(name)? {
            HeaderValue::Message(m) => Some(m),
            _ => None,
        }
    }
}

impl fmt::Display for SimpMessageHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SimpMessageHeaderAccessor [headers={}]", self.headers)
    }
}

impl fmt::Debug for SimpMessageHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
