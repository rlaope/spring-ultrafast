//! JMS message converters. Spring: `org.springframework.jms.support.converter`:
//! `MessageConverter`, `SimpleMessageConverter`, `MessagingMessageConverter` and
//! `MappingJackson2MessageConverter` (serde JSON here).

use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use ultrafast_messaging::{HeaderValue, Message, MessageHeaders, MimeType};

use crate::error::JmsError;
use crate::headers::SimpleJmsHeaderMapper;
use crate::message::{JmsBody, JmsMessage};

/// Spring: `org.springframework.jms.support.converter.MessageConverter` for messaging
/// `Message<Bytes>` values (the payload of a message is already converted to bytes by an
/// `ultrafast_messaging::MessageConverter`).
pub trait JmsMessageConverter: Send + Sync {
    /// Spring: `toMessage(Object, Session)`.
    fn to_message(&self, message: &Message<Bytes>) -> Result<JmsMessage, JmsError>;
    /// Spring: `fromMessage(jakarta.jms.Message)`.
    #[allow(clippy::wrong_self_convention)]
    fn from_message(&self, message: &JmsMessage) -> Result<Message<Bytes>, JmsError>;
}

/// Converts only the payload. Spring: the `payloadConverter` of `MessagingMessageConverter`
/// (`SimpleMessageConverter` by default).
pub trait PayloadConverter: Send + Sync {
    /// Payload bytes and headers to a JMS message (headers are mapped afterwards).
    fn payload_to_message(
        &self,
        payload: &Bytes,
        headers: &MessageHeaders,
    ) -> Result<JmsMessage, JmsError>;
    /// A JMS message to payload bytes.
    fn payload_from_message(&self, message: &JmsMessage) -> Result<Bytes, JmsError>;
}

fn is_textual(headers: &MessageHeaders) -> bool {
    match headers.get(MessageHeaders::CONTENT_TYPE) {
        Some(HeaderValue::MimeType(m)) => textual(&m),
        Some(HeaderValue::Str(s)) => MimeType::parse_media_type(&s)
            .map(|m| textual(&m))
            .unwrap_or(false),
        _ => false,
    }
}

fn textual(m: &MimeType) -> bool {
    m.get_type() == "text" || m.get_subtype() == "json" || m.get_subtype().ends_with("+json")
}

/// Spring: `SimpleMessageConverter`. A `String` becomes a `TextMessage` and `byte[]` a
/// `BytesMessage`; a payload with a textual content type (`text/*`, JSON) is a string.
#[derive(Clone, Copy, Debug, Default)]
pub struct SimpleMessageConverter;

impl PayloadConverter for SimpleMessageConverter {
    fn payload_to_message(
        &self,
        payload: &Bytes,
        headers: &MessageHeaders,
    ) -> Result<JmsMessage, JmsError> {
        if is_textual(headers) {
            let text = std::str::from_utf8(payload)
                .map_err(|e| JmsError::MessageConversion(format!("Payload is not UTF-8: {e}")))?;
            Ok(JmsMessage::text(text))
        } else {
            Ok(JmsMessage::bytes(payload.to_vec()))
        }
    }

    fn payload_from_message(&self, message: &JmsMessage) -> Result<Bytes, JmsError> {
        Ok(Bytes::from(message.body.to_bytes()))
    }
}

/// Spring: `MessagingMessageConverter`: payload through a [`PayloadConverter`], headers
/// through a [`SimpleJmsHeaderMapper`].
#[derive(Clone)]
pub struct MessagingMessageConverter {
    payload_converter: Arc<dyn PayloadConverter>,
    header_mapper: SimpleJmsHeaderMapper,
}

impl Default for MessagingMessageConverter {
    fn default() -> Self {
        Self::new(Arc::new(SimpleMessageConverter))
    }
}

impl MessagingMessageConverter {
    /// Spring: `new MessagingMessageConverter(payloadConverter)`.
    pub fn new(payload_converter: Arc<dyn PayloadConverter>) -> Self {
        MessagingMessageConverter {
            payload_converter,
            header_mapper: SimpleJmsHeaderMapper::new(),
        }
    }
    /// Spring: `setHeaderMapper`.
    pub fn set_header_mapper(&mut self, mapper: SimpleJmsHeaderMapper) {
        self.header_mapper = mapper;
    }
    /// Spring: `setPayloadConverter`.
    pub fn set_payload_converter(&mut self, c: Arc<dyn PayloadConverter>) {
        self.payload_converter = c;
    }
}

impl JmsMessageConverter for MessagingMessageConverter {
    fn to_message(&self, message: &Message<Bytes>) -> Result<JmsMessage, JmsError> {
        let mut jms = self
            .payload_converter
            .payload_to_message(message.get_payload(), message.get_headers())?;
        self.header_mapper
            .from_headers(message.get_headers(), &mut jms);
        Ok(jms)
    }

    fn from_message(&self, message: &JmsMessage) -> Result<Message<Bytes>, JmsError> {
        let headers = self.header_mapper.to_headers(message);
        let payload = self.payload_converter.payload_from_message(message)?;
        Ok(Message::new(payload, headers))
    }
}

/// How [`JsonJmsMessageConverter`] writes the JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JmsMessageType {
    /// `MessageType.TEXT`.
    Text,
    /// `MessageType.BYTES`.
    Bytes,
}

/// Spring: `MappingJackson2MessageConverter`, with serde JSON. The type id property
/// (`_type` by default) carries a name registered with [`set_type_id`](Self::set_type_id), or
/// the Rust type name.
pub struct JsonJmsMessageConverter {
    target_type: JmsMessageType,
    type_id_property: Option<String>,
    type_ids: RwLock<HashMap<TypeId, String>>,
}

impl Default for JsonJmsMessageConverter {
    fn default() -> Self {
        JsonJmsMessageConverter {
            target_type: JmsMessageType::Text,
            type_id_property: None,
            type_ids: RwLock::new(HashMap::new()),
        }
    }
}

impl JsonJmsMessageConverter {
    /// A converter writing text messages without a type id property.
    pub fn new() -> Self {
        Self::default()
    }
    /// Spring: `setTargetType`.
    pub fn set_target_type(&mut self, t: JmsMessageType) {
        self.target_type = t;
    }
    /// Spring: `setTypeIdPropertyName`.
    pub fn set_type_id_property_name(&mut self, name: &str) {
        self.type_id_property = Some(name.to_string());
    }
    /// Spring: `setTypeIdMappings` for one type.
    pub fn set_type_id<T: 'static>(&self, id: &str) {
        self.type_ids
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(TypeId::of::<T>(), id.to_string());
    }

    /// Spring: `toMessage(Object, Session)`.
    pub fn to_message<T: Serialize + 'static>(&self, value: &T) -> Result<JmsMessage, JmsError> {
        let json = serde_json::to_vec(value)
            .map_err(|e| JmsError::MessageConversion(format!("Could not write JSON: {e}")))?;
        let mut m = match self.target_type {
            JmsMessageType::Text => JmsMessage::text(
                String::from_utf8(json)
                    .map_err(|e| JmsError::MessageConversion(format!("JSON is not UTF-8: {e}")))?,
            ),
            JmsMessageType::Bytes => JmsMessage::bytes(json),
        };
        if let Some(prop) = &self.type_id_property {
            let id = self
                .type_ids
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(&TypeId::of::<T>())
                .cloned()
                .unwrap_or_else(|| std::any::type_name::<T>().to_string());
            m.set_string_property(prop, &id);
        }
        Ok(m)
    }

    /// Spring: `fromMessage(Message)` with the target class `T`. Unknown JSON properties are
    /// ignored (Jackson's `FAIL_ON_UNKNOWN_PROPERTIES` is off in Spring's builder defaults).
    pub fn from_message<T: DeserializeOwned>(&self, message: &JmsMessage) -> Result<T, JmsError> {
        let bytes = match &message.body {
            JmsBody::Text(t) => t.as_bytes(),
            JmsBody::Bytes(b) => b.as_slice(),
        };
        serde_json::from_slice(bytes)
            .map_err(|e| JmsError::MessageConversion(format!("Could not read JSON: {e}")))
    }

    /// The type id the message carries, if a type id property is configured.
    pub fn type_id_of(&self, message: &JmsMessage) -> Option<String> {
        let p = self.type_id_property.as_ref()?;
        message.get_string_property(p)
    }
}
