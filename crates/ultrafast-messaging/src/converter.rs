//! Message converters. Spring: `org.springframework.messaging.converter` (`MessageConverter`,
//! `StringMessageConverter`, `ByteArrayMessageConverter`, `MappingJackson2MessageConverter`
//! (here serde JSON), `CompositeMessageConverter`).
//!
//! Spring passes `Object` payloads and a target `Class`. Here a payload going out is a
//! [`Payload`] (text, bytes or any `serde::Serialize`), and a conversion target is a
//! [`TargetType`] built with `TargetType::of::<T>()`; the result is downcast back to `T` by
//! [`from_message`].

use std::any::{Any, TypeId};
use std::sync::Arc;

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::accessor::MessageHeaderAccessor;
use crate::error::MessagingException;
use crate::headers::{HeaderValue, MessageHeaders, MimeType};
use crate::message::Message;

/// A payload to serialize. Spring: the `Object payload` of `toMessage`.
pub enum Payload<'a> {
    /// A `String`.
    Str(&'a str),
    /// A `byte[]`.
    Bytes(&'a [u8]),
    /// Any other value (written by a serializing converter such as JSON).
    Value(&'a (dyn erased_serde::Serialize + Sync)),
}

impl<'a> Payload<'a> {
    /// Classifies a value: `String`/`&str` -> text, `Bytes`/`Vec<u8>` -> bytes, else a value.
    pub fn of<T: Serialize + Sync + 'static>(v: &'a T) -> Payload<'a> {
        let any: &dyn Any = v;
        if let Some(s) = any.downcast_ref::<String>() {
            Payload::Str(s)
        } else if let Some(s) = any.downcast_ref::<&'static str>() {
            Payload::Str(s)
        } else if let Some(b) = any.downcast_ref::<Bytes>() {
            Payload::Bytes(b)
        } else if let Some(b) = any.downcast_ref::<Vec<u8>>() {
            Payload::Bytes(b)
        } else {
            Payload::Value(v)
        }
    }
}

type Deser = fn(&[u8]) -> Result<Box<dyn Any + Send>, String>;

/// A conversion target type. Spring: the `Class<?> targetClass` of `fromMessage`.
#[derive(Clone, Copy)]
pub struct TargetType {
    id: TypeId,
    name: &'static str,
    json: Deser,
}

fn json_deser<T: DeserializeOwned + Send + 'static>(
    b: &[u8],
) -> Result<Box<dyn Any + Send>, String> {
    serde_json::from_slice::<T>(b)
        .map(|v| Box::new(v) as Box<dyn Any + Send>)
        .map_err(|e| e.to_string())
}

impl TargetType {
    /// The target `T`.
    pub fn of<T: DeserializeOwned + Send + 'static>() -> Self {
        TargetType {
            id: TypeId::of::<T>(),
            name: std::any::type_name::<T>(),
            json: json_deser::<T>,
        }
    }
    /// Whether the target is `T`.
    pub fn is<T: 'static>(&self) -> bool {
        self.id == TypeId::of::<T>()
    }
    /// The Rust type name.
    pub fn name(&self) -> &'static str {
        self.name
    }
}

/// Spring: `org.springframework.messaging.converter.MessageConverter` (object safe).
pub trait MessageConverter: Send + Sync {
    #[allow(clippy::wrong_self_convention)]
    /// Spring: `fromMessage(message, targetClass)`: `Ok(None)` when this converter does not
    /// handle the combination (Spring returns `null`).
    fn from_message(
        &self,
        message: &Message<Bytes>,
        target: TargetType,
    ) -> Result<Option<Box<dyn Any + Send>>, MessagingException>;

    /// Spring: `toMessage(payload, headers)`: `Ok(None)` when not handled.
    fn to_message(
        &self,
        payload: &Payload<'_>,
        headers: Option<&MessageHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException>;
}

/// Spring: `fromMessage` with a typed result.
pub fn from_message<T: DeserializeOwned + Send + 'static>(
    converter: &dyn MessageConverter,
    message: &Message<Bytes>,
) -> Result<Option<T>, MessagingException> {
    match converter.from_message(message, TargetType::of::<T>())? {
        None => Ok(None),
        Some(b) => b.downcast::<T>().map(|b| Some(*b)).map_err(|_| {
            MessagingException::MessageConversion(format!(
                "converter returned another type than {}",
                std::any::type_name::<T>()
            ))
        }),
    }
}

/// Decodes text in `charset` (UTF-8, US-ASCII and ISO-8859-1 are supported).
pub fn decode_text(bytes: &[u8], charset: &str) -> String {
    if charset.eq_ignore_ascii_case("ISO-8859-1") {
        bytes.iter().map(|&b| b as char).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Encodes text in `charset` (ISO-8859-1 maps code points above 255 to `?`).
pub fn encode_text(s: &str, charset: &str) -> Vec<u8> {
    if charset.eq_ignore_ascii_case("ISO-8859-1") {
        s.chars()
            .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' })
            .collect()
    } else {
        s.as_bytes().to_vec()
    }
}

/// Spring: `AbstractMessageConverter#getMimeType(headers)` (via `DefaultContentTypeResolver`).
pub fn mime_type_of(headers: Option<&MessageHeaders>) -> Option<MimeType> {
    match headers?.get(MessageHeaders::CONTENT_TYPE)? {
        HeaderValue::MimeType(m) => Some(m),
        HeaderValue::Str(s) => MimeType::parse_media_type(&s).ok(),
        _ => None,
    }
}

/// The shared part of the converters below. Spring: `AbstractMessageConverter`.
#[derive(Clone)]
struct Base {
    supported: Vec<MimeType>,
    strict: bool,
}

impl Base {
    /// Spring: `supportsMimeType`.
    fn supports_mime_type(&self, headers: Option<&MessageHeaders>) -> bool {
        match mime_type_of(headers) {
            None => !self.strict,
            Some(mt) => self
                .supported
                .iter()
                .any(|s| s.get_type() == mt.get_type() && s.get_subtype() == mt.get_subtype()),
        }
    }

    /// Builds the outgoing message: copies `headers` and sets `contentType` when missing.
    fn message(
        &self,
        payload: Vec<u8>,
        headers: Option<&MessageHeaders>,
        default_ct: &MimeType,
    ) -> Result<Message<Bytes>, MessagingException> {
        let accessor = match headers {
            Some(h) => match MessageHeaderAccessor::get_accessor(h) {
                Some(a) if a.is_mutable() => {
                    if a.get_content_type().is_none() {
                        a.set_content_type(default_ct.clone());
                    }
                    return Ok(Message::new(Bytes::from(payload), a.get_message_headers()));
                }
                _ => {
                    let a = MessageHeaderAccessor::new();
                    a.copy_headers(h.to_map())?;
                    a
                }
            },
            None => MessageHeaderAccessor::new(),
        };
        if accessor.get_content_type().is_none() {
            accessor.set_content_type(default_ct.clone());
        }
        Ok(Message::new(
            Bytes::from(payload),
            accessor.to_message_headers(),
        ))
    }
}

/// Spring: `org.springframework.messaging.converter.StringMessageConverter` (`text/plain`,
/// charset from the content type, default UTF-8).
#[derive(Clone)]
pub struct StringMessageConverter {
    base: Base,
    default_charset: &'static str,
}

impl Default for StringMessageConverter {
    fn default() -> Self {
        Self::new()
    }
}

impl StringMessageConverter {
    /// Spring: `new StringMessageConverter()` (UTF-8).
    pub fn new() -> Self {
        Self::with_charset("UTF-8")
    }

    /// Spring: `new StringMessageConverter(charset)`.
    pub fn with_charset(charset: &'static str) -> Self {
        let mt = MimeType::with_charset("text", "plain", charset)
            .unwrap_or_else(|_| MimeType::text_plain());
        StringMessageConverter {
            base: Base {
                supported: vec![mt],
                strict: false,
            },
            default_charset: charset,
        }
    }

    fn charset(&self, headers: Option<&MessageHeaders>) -> &'static str {
        mime_type_of(headers)
            .and_then(|m| m.get_charset())
            .unwrap_or(self.default_charset)
    }
}

impl MessageConverter for StringMessageConverter {
    fn from_message(
        &self,
        message: &Message<Bytes>,
        target: TargetType,
    ) -> Result<Option<Box<dyn Any + Send>>, MessagingException> {
        if !target.is::<String>() || !self.base.supports_mime_type(Some(message.get_headers())) {
            return Ok(None);
        }
        let cs = self.charset(Some(message.get_headers()));
        Ok(Some(Box::new(decode_text(message.get_payload(), cs))))
    }

    fn to_message(
        &self,
        payload: &Payload<'_>,
        headers: Option<&MessageHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException> {
        let Payload::Str(s) = payload else {
            return Ok(None);
        };
        if !self.base.supports_mime_type(headers) {
            return Ok(None);
        }
        let cs = self.charset(headers);
        let ct = self.base.supported[0].clone();
        self.base
            .message(encode_text(s, cs), headers, &ct)
            .map(Some)
    }
}

/// Spring: `org.springframework.messaging.converter.ByteArrayMessageConverter`
/// (`application/octet-stream`).
#[derive(Clone)]
pub struct ByteArrayMessageConverter {
    base: Base,
}

impl Default for ByteArrayMessageConverter {
    fn default() -> Self {
        ByteArrayMessageConverter {
            base: Base {
                supported: vec![MimeType::application_octet_stream()],
                strict: false,
            },
        }
    }
}

impl ByteArrayMessageConverter {
    /// A new converter.
    pub fn new() -> Self {
        Self::default()
    }
}

impl MessageConverter for ByteArrayMessageConverter {
    fn from_message(
        &self,
        message: &Message<Bytes>,
        target: TargetType,
    ) -> Result<Option<Box<dyn Any + Send>>, MessagingException> {
        if !self.base.supports_mime_type(Some(message.get_headers())) {
            return Ok(None);
        }
        if target.is::<Vec<u8>>() {
            Ok(Some(Box::new(message.get_payload().to_vec())))
        } else if target.is::<Bytes>() {
            Ok(Some(Box::new(message.get_payload().clone())))
        } else {
            Ok(None)
        }
    }

    fn to_message(
        &self,
        payload: &Payload<'_>,
        headers: Option<&MessageHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException> {
        let Payload::Bytes(b) = payload else {
            return Ok(None);
        };
        if !self.base.supports_mime_type(headers) {
            return Ok(None);
        }
        let ct = self.base.supported[0].clone();
        self.base.message(b.to_vec(), headers, &ct).map(Some)
    }
}

/// Spring: `MappingJackson2MessageConverter` / `JacksonJsonMessageConverter`, with serde JSON:
/// `application/json` and `application/*+json`.
#[derive(Clone)]
pub struct JsonMessageConverter {
    base: Base,
}

impl Default for JsonMessageConverter {
    fn default() -> Self {
        JsonMessageConverter {
            base: Base {
                supported: vec![
                    MimeType::application_json(),
                    MimeType::new("application", "*+json")
                        .unwrap_or_else(|_| MimeType::application_json()),
                ],
                strict: false,
            },
        }
    }
}

impl JsonMessageConverter {
    /// A new converter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setStrictContentTypeMatch`: a message without a content type is not handled.
    pub fn set_strict_content_type_match(&mut self, strict: bool) {
        self.base.strict = strict;
    }

    fn supports(&self, headers: Option<&MessageHeaders>) -> bool {
        match mime_type_of(headers) {
            None => !self.base.strict,
            Some(mt) => {
                mt.get_type() == "application"
                    && (mt.get_subtype() == "json" || mt.get_subtype().ends_with("+json"))
            }
        }
    }
}

impl MessageConverter for JsonMessageConverter {
    fn from_message(
        &self,
        message: &Message<Bytes>,
        target: TargetType,
    ) -> Result<Option<Box<dyn Any + Send>>, MessagingException> {
        if !self.supports(Some(message.get_headers())) {
            return Ok(None);
        }
        (target.json)(message.get_payload()).map(Some).map_err(|e| {
            MessagingException::MessageConversion(format!(
                "Could not read JSON: {e} (target {})",
                target.name()
            ))
        })
    }

    fn to_message(
        &self,
        payload: &Payload<'_>,
        headers: Option<&MessageHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException> {
        if !self.supports(headers) {
            return Ok(None);
        }
        let bytes = match payload {
            Payload::Str(s) => serde_json::to_vec(s),
            Payload::Bytes(b) => serde_json::to_vec(b),
            Payload::Value(v) => serde_json::to_vec(v),
        }
        .map_err(|e| MessagingException::MessageConversion(format!("Could not write JSON: {e}")))?;
        let ct = MimeType::application_json();
        self.base.message(bytes, headers, &ct).map(Some)
    }
}

/// Spring: `org.springframework.messaging.converter.CompositeMessageConverter`: the first
/// converter that handles the payload wins.
#[derive(Clone, Default)]
pub struct CompositeMessageConverter {
    converters: Vec<Arc<dyn MessageConverter>>,
}

impl CompositeMessageConverter {
    /// Spring: `new CompositeMessageConverter(converters)`.
    pub fn new(converters: Vec<Arc<dyn MessageConverter>>) -> Self {
        CompositeMessageConverter { converters }
    }

    /// The defaults of `AbstractMessageBrokerConfiguration`: string, bytes, JSON.
    pub fn defaults() -> Self {
        Self::new(vec![
            Arc::new(StringMessageConverter::new()),
            Arc::new(ByteArrayMessageConverter::new()),
            Arc::new(JsonMessageConverter::new()),
        ])
    }

    /// Spring: `getConverters`.
    pub fn converters(&self) -> &[Arc<dyn MessageConverter>] {
        &self.converters
    }
}

impl MessageConverter for CompositeMessageConverter {
    fn from_message(
        &self,
        message: &Message<Bytes>,
        target: TargetType,
    ) -> Result<Option<Box<dyn Any + Send>>, MessagingException> {
        for c in &self.converters {
            if let Some(v) = c.from_message(message, target)? {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }

    fn to_message(
        &self,
        payload: &Payload<'_>,
        headers: Option<&MessageHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException> {
        for c in &self.converters {
            if let Some(m) = c.to_message(payload, headers)? {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }
}
