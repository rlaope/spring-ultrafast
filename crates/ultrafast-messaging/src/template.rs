//! Sending templates. Spring: `AbstractMessageSendingTemplate` and `SimpMessagingTemplate`.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use serde::Serialize;

use crate::accessor::{MessageHeaderAccessor, MessageHeaderInitializer, NATIVE_HEADERS};
use crate::channel::MessageChannel;
use crate::converter::{CompositeMessageConverter, MessageConverter, Payload};
use crate::error::{MessagingException, illegal_argument, illegal_state};
use crate::headers::{AccessorKind, HeaderValue, MessageHeaders};
use crate::message::Message;
use crate::simp::{SimpMessageHeaderAccessor, SimpMessageType};
use crate::stomp::StompHeaderAccessor;

/// Headers passed to `convert_and_send`. Spring passes a `Map<String, Object>` that may also be
/// a `MessageHeaders` instance (whose accessor is then reused).
#[derive(Clone, Debug)]
pub enum SendHeaders {
    /// A plain map: entries become native headers (unless the map has `nativeHeaders`).
    Map(HashMap<String, HeaderValue>),
    /// A header instance, e.g. from a mutable `SimpMessageHeaderAccessor`.
    Headers(MessageHeaders),
}

impl From<HashMap<String, HeaderValue>> for SendHeaders {
    fn from(m: HashMap<String, HeaderValue>) -> Self {
        SendHeaders::Map(m)
    }
}

impl From<MessageHeaders> for SendHeaders {
    fn from(h: MessageHeaders) -> Self {
        SendHeaders::Headers(h)
    }
}

/// Spring: `org.springframework.messaging.simp.SimpMessagingTemplate` (implements
/// `SimpMessageSendingOperations`). Converts payloads with a [`MessageConverter`] (strings,
/// bytes, JSON by default) and sends them to a channel, normally the broker channel.
pub struct SimpMessagingTemplate {
    channel: Arc<dyn MessageChannel>,
    converter: RwLock<Arc<dyn MessageConverter>>,
    destination_prefix: RwLock<String>,
    default_destination: RwLock<Option<String>>,
    send_timeout: RwLock<i64>,
    header_initializer: RwLock<Option<Arc<dyn MessageHeaderInitializer>>>,
}

impl SimpMessagingTemplate {
    /// Spring: `new SimpMessagingTemplate(messageChannel)`.
    pub fn new(channel: Arc<dyn MessageChannel>) -> Self {
        SimpMessagingTemplate {
            channel,
            converter: RwLock::new(Arc::new(CompositeMessageConverter::defaults())),
            destination_prefix: RwLock::new("/user/".into()),
            default_destination: RwLock::new(None),
            send_timeout: RwLock::new(-1),
            header_initializer: RwLock::new(None),
        }
    }

    /// Spring: `getMessageChannel`.
    pub fn get_message_channel(&self) -> Arc<dyn MessageChannel> {
        self.channel.clone()
    }

    /// Spring: `setMessageConverter`.
    pub fn set_message_converter(&self, converter: Arc<dyn MessageConverter>) {
        *self.converter.write().unwrap_or_else(|e| e.into_inner()) = converter;
    }

    /// Spring: `getMessageConverter`.
    pub fn get_message_converter(&self) -> Arc<dyn MessageConverter> {
        self.converter
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Spring: `setUserDestinationPrefix` (a trailing `/` is added).
    pub fn set_user_destination_prefix(&self, prefix: &str) {
        let p = if prefix.ends_with('/') {
            prefix.to_string()
        } else {
            format!("{prefix}/")
        };
        *self
            .destination_prefix
            .write()
            .unwrap_or_else(|e| e.into_inner()) = p;
    }

    /// Spring: `getUserDestinationPrefix`.
    pub fn get_user_destination_prefix(&self) -> String {
        self.destination_prefix
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Spring: `setDefaultDestination`.
    pub fn set_default_destination(&self, d: Option<&str>) {
        *self
            .default_destination
            .write()
            .unwrap_or_else(|e| e.into_inner()) = d.map(str::to_string);
    }

    /// Spring: `setSendTimeout`.
    pub fn set_send_timeout(&self, ms: i64) {
        *self.send_timeout.write().unwrap_or_else(|e| e.into_inner()) = ms;
    }

    /// Spring: `setHeaderInitializer`.
    pub fn set_header_initializer(&self, i: Option<Arc<dyn MessageHeaderInitializer>>) {
        *self
            .header_initializer
            .write()
            .unwrap_or_else(|e| e.into_inner()) = i;
    }

    fn init_headers(&self, a: &MessageHeaderAccessor) {
        if let Some(i) = self
            .header_initializer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            i.init_headers(a);
        }
    }

    /// Spring: `send(message)`: to the message's own destination, else the default one.
    pub fn send(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        if SimpMessageHeaderAccessor::destination_of(message.get_headers()).is_some() {
            return self.send_internal(message);
        }
        let d = self
            .default_destination
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| illegal_state("No 'defaultDestination' configured"))?;
        self.do_send(&d, message)
    }

    /// Spring: `send(destination, message)`.
    pub fn send_to(
        &self,
        destination: &str,
        message: Message<Bytes>,
    ) -> Result<(), MessagingException> {
        self.do_send(destination, message)
    }

    /// Spring: `doSend(destination, message)`: a mutable simp accessor is updated in place
    /// (the same message is sent); otherwise the headers are copied with the destination set.
    pub fn do_send(
        &self,
        destination: &str,
        message: Message<Bytes>,
    ) -> Result<(), MessagingException> {
        if let Some(simp) = SimpMessageHeaderAccessor::get_accessor(message.get_headers()) {
            if simp.is_mutable() {
                set_destination(&simp, destination);
                simp.set_message_type_if_not_set(SimpMessageType::MESSAGE);
                return self.send_internal(message);
            }
            let a =
                SimpMessageHeaderAccessor(MessageHeaderAccessor::get_mutable_accessor(&message));
            self.init_headers(&a);
            set_destination(&a, destination);
            a.set_message_type_if_not_set(SimpMessageType::MESSAGE);
            let (payload, _) = message.into_parts();
            return self.send_internal(Message::new(payload, a.get_message_headers()));
        }
        let a = SimpMessageHeaderAccessor::wrap(&message);
        self.init_headers(&a);
        a.set_destination(Some(destination));
        a.set_message_type_if_not_set(SimpMessageType::MESSAGE);
        let (payload, _) = message.into_parts();
        self.send_internal(Message::new(payload, a.get_message_headers()))
    }

    fn send_internal(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        let destination = SimpMessageHeaderAccessor::destination_of(message.get_headers())
            .ok_or_else(|| illegal_argument("Destination header required"))?;
        let timeout = *self.send_timeout.read().unwrap_or_else(|e| e.into_inner());
        let sent = if timeout >= 0 {
            self.channel.send_with_timeout(message, timeout)?
        } else {
            self.channel.send(message)?
        };
        if !sent {
            return Err(MessagingException::delivery(
                format!(
                    "Failed to send message to destination '{destination}' within timeout: {timeout}"
                ),
                None,
            ));
        }
        Ok(())
    }

    /// Spring: `processHeadersToSend(headers)`.
    pub fn process_headers_to_send(&self, headers: Option<SendHeaders>) -> MessageHeaders {
        match headers {
            None => {
                let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::MESSAGE);
                self.init_headers(&a);
                let _ = a.set_leave_mutable(true);
                a.get_message_headers()
            }
            Some(SendHeaders::Headers(h)) => {
                if h.contains_key(NATIVE_HEADERS)
                    || SimpMessageHeaderAccessor::get_accessor(&h).is_some()
                {
                    return h;
                }
                self.native_from(h.to_map())
            }
            Some(SendHeaders::Map(m)) => {
                if m.contains_key(NATIVE_HEADERS) {
                    return MessageHeaders::new(m);
                }
                self.native_from(m)
            }
        }
    }

    fn native_from(&self, map: HashMap<String, HeaderValue>) -> MessageHeaders {
        let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::MESSAGE);
        self.init_headers(&a);
        let mut entries: Vec<_> = map.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (k, v) in entries {
            a.set_native_header(&k, Some(&v.to_string()));
        }
        a.get_message_headers()
    }

    fn convert(
        &self,
        payload: &Payload<'_>,
        headers: &MessageHeaders,
    ) -> Result<Message<Bytes>, MessagingException> {
        self.get_message_converter()
            .to_message(payload, Some(headers))?
            .ok_or_else(|| {
                MessagingException::MessageConversion(format!(
                    "Unable to convert payload with type='{}', contentType='{}', converter=[{}]",
                    match payload {
                        Payload::Str(_) => "java.lang.String",
                        Payload::Bytes(_) => "byte[]",
                        Payload::Value(_) => "java.lang.Object",
                    },
                    crate::converter::mime_type_of(Some(headers))
                        .map(|m| m.to_string())
                        .unwrap_or_default(),
                    "CompositeMessageConverter"
                ))
            })
    }

    /// Spring: `convertAndSend(destination, payload, headers)` for an already classified payload.
    pub fn convert_and_send_payload(
        &self,
        destination: &str,
        payload: &Payload<'_>,
        headers: Option<SendHeaders>,
    ) -> Result<(), MessagingException> {
        let h = self.process_headers_to_send(headers);
        let message = self.convert(payload, &h)?;
        self.do_send(destination, message)
    }

    /// Spring: `convertAndSend(destination, payload)`.
    pub fn convert_and_send<T: Serialize + Sync + 'static>(
        &self,
        destination: &str,
        payload: &T,
    ) -> Result<(), MessagingException> {
        self.convert_and_send_payload(destination, &Payload::of(payload), None)
    }

    /// Spring: `convertAndSend(destination, payload, headers)`.
    pub fn convert_and_send_with_headers<T: Serialize + Sync + 'static>(
        &self,
        destination: &str,
        payload: &T,
        headers: impl Into<SendHeaders>,
    ) -> Result<(), MessagingException> {
        self.convert_and_send_payload(destination, &Payload::of(payload), Some(headers.into()))
    }

    /// Spring: `convertAndSendToUser(user, destination, payload)`: sends to
    /// `{userDestinationPrefix}{user}{destination}` with `/` in the user name encoded as `%2F`.
    pub fn convert_and_send_to_user<T: Serialize + Sync + 'static>(
        &self,
        user: &str,
        destination: &str,
        payload: &T,
    ) -> Result<(), MessagingException> {
        if user.contains("%2F") {
            return Err(illegal_argument(format!(
                "Invalid sequence \"%2F\" in user name: {user}"
            )));
        }
        let user = user.replace('/', "%2F");
        let destination = if destination.starts_with('/') {
            destination.to_string()
        } else {
            format!("/{destination}")
        };
        let target = format!("{}{user}{destination}", self.get_user_destination_prefix());
        self.convert_and_send_payload(&target, &Payload::of(payload), None)
    }
}

/// Spring calls the polymorphic `setDestination`, which on a STOMP accessor also updates the
/// native `destination` header.
fn set_destination(a: &SimpMessageHeaderAccessor, destination: &str) {
    if a.kind() == AccessorKind::Stomp {
        StompHeaderAccessor(a.clone()).set_destination(Some(destination));
    } else {
        a.set_destination(Some(destination));
    }
}
