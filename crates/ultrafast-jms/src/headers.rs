//! Header mapping. Spring: `org.springframework.jms.support.JmsHeaders`,
//! `JmsHeaderMapper` and `SimpleJmsHeaderMapper`.

use std::any::Any;
use std::sync::Arc;

use ultrafast_messaging::{HeaderValue, MessageHeaders};

use crate::message::{Destination, JmsMessageAccess, JmsValue};

/// Spring: `JmsHeaders`.
pub struct JmsHeaders;

impl JmsHeaders {
    /// `JmsHeaders.PREFIX`.
    pub const PREFIX: &'static str = "jms_";
    /// `JmsHeaders.CORRELATION_ID`.
    pub const CORRELATION_ID: &'static str = "jms_correlationId";
    /// `JmsHeaders.DESTINATION`.
    pub const DESTINATION: &'static str = "jms_destination";
    /// `JmsHeaders.DELIVERY_MODE`.
    pub const DELIVERY_MODE: &'static str = "jms_deliveryMode";
    /// `JmsHeaders.EXPIRATION`.
    pub const EXPIRATION: &'static str = "jms_expiration";
    /// `JmsHeaders.MESSAGE_ID`.
    pub const MESSAGE_ID: &'static str = "jms_messageId";
    /// `JmsHeaders.PRIORITY`.
    pub const PRIORITY: &'static str = "jms_priority";
    /// `JmsHeaders.REPLY_TO`.
    pub const REPLY_TO: &'static str = "jms_replyTo";
    /// `JmsHeaders.REDELIVERED`.
    pub const REDELIVERED: &'static str = "jms_redelivered";
    /// `JmsHeaders.TYPE`.
    pub const TYPE: &'static str = "jms_type";
    /// `JmsHeaders.TIMESTAMP`.
    pub const TIMESTAMP: &'static str = "jms_timestamp";
}

/// Spring: `JmsHeaderMapper.CONTENT_TYPE_PROPERTY`.
pub const CONTENT_TYPE_PROPERTY: &str = "content_type";

/// A header value holding a [`Destination`] (`HeaderValue::Any`).
pub fn destination_header(d: Destination) -> HeaderValue {
    HeaderValue::Any(Arc::new(d))
}

/// The [`Destination`] inside a header value, if it holds one.
pub fn as_destination(v: &HeaderValue) -> Option<Destination> {
    match v {
        HeaderValue::Any(a) => (&**a as &dyn Any).downcast_ref::<Destination>().cloned(),
        _ => None,
    }
}

fn to_jms_value(v: &HeaderValue) -> Option<JmsValue> {
    match v {
        HeaderValue::Str(s) => Some(JmsValue::Str(s.clone())),
        HeaderValue::Int(i) => Some(JmsValue::Int(*i)),
        HeaderValue::Long(i) => Some(JmsValue::Long(*i)),
        HeaderValue::Bool(b) => Some(JmsValue::Bool(*b)),
        HeaderValue::Any(a) => {
            let a: &dyn Any = &**a;
            a.downcast_ref::<i8>()
                .map(|v| JmsValue::Byte(*v))
                .or_else(|| a.downcast_ref::<i16>().map(|v| JmsValue::Short(*v)))
                .or_else(|| a.downcast_ref::<f32>().map(|v| JmsValue::Float(*v)))
                .or_else(|| a.downcast_ref::<f64>().map(|v| JmsValue::Double(*v)))
        }
        _ => None,
    }
}

fn from_jms_value(v: JmsValue) -> HeaderValue {
    match v {
        JmsValue::Bool(b) => HeaderValue::Bool(b),
        JmsValue::Byte(b) => HeaderValue::Any(Arc::new(b)),
        JmsValue::Short(s) => HeaderValue::Any(Arc::new(s)),
        JmsValue::Int(i) => HeaderValue::Int(i),
        JmsValue::Long(l) => HeaderValue::Long(l),
        JmsValue::Float(f) => HeaderValue::Any(Arc::new(f)),
        JmsValue::Double(d) => HeaderValue::Any(Arc::new(d)),
        JmsValue::Str(s) => HeaderValue::Str(s),
        JmsValue::Bytes(b) => HeaderValue::Any(Arc::new(b)),
    }
}

/// Spring: `SimpleJmsHeaderMapper` (with `AbstractHeaderMapper`'s prefixes). Mapping never
/// fails: a header or property that cannot be mapped is skipped.
#[derive(Clone, Debug, Default)]
pub struct SimpleJmsHeaderMapper {
    inbound_prefix: String,
    outbound_prefix: String,
}

impl SimpleJmsHeaderMapper {
    /// A mapper without prefixes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setInboundPrefix`.
    pub fn set_inbound_prefix(&mut self, prefix: &str) {
        self.inbound_prefix = prefix.to_string();
    }

    /// Spring: `setOutboundPrefix`.
    pub fn set_outbound_prefix(&mut self, prefix: &str) {
        self.outbound_prefix = prefix.to_string();
    }

    #[allow(clippy::wrong_self_convention)]
    fn from_header_name(&self, name: &str) -> String {
        if name == MessageHeaders::CONTENT_TYPE {
            return CONTENT_TYPE_PROPERTY.to_string();
        }
        if !self.outbound_prefix.trim().is_empty() && !name.starts_with(&self.outbound_prefix) {
            return format!("{}{}", self.outbound_prefix, name);
        }
        name.to_string()
    }

    fn to_header_name(&self, name: &str) -> String {
        if name == CONTENT_TYPE_PROPERTY {
            return MessageHeaders::CONTENT_TYPE.to_string();
        }
        if !self.inbound_prefix.trim().is_empty() && !name.starts_with(&self.inbound_prefix) {
            return format!("{}{}", self.inbound_prefix, name);
        }
        name.to_string()
    }

    /// Spring: `fromHeaders(MessageHeaders, jakarta.jms.Message)`.
    pub fn from_headers(&self, headers: &MessageHeaders, msg: &mut dyn JmsMessageAccess) {
        let correlation = match headers.get(JmsHeaders::CORRELATION_ID) {
            Some(HeaderValue::Int(i)) => Some(i.to_string()),
            Some(HeaderValue::Long(i)) => Some(i.to_string()),
            Some(HeaderValue::Str(s)) => Some(s),
            _ => None,
        };
        if let Some(c) = correlation {
            let _ = msg.set_jms_correlation_id(c);
        }
        if let Some(d) = headers
            .get(JmsHeaders::REPLY_TO)
            .and_then(|v| as_destination(&v))
        {
            let _ = msg.set_jms_reply_to(d);
        }
        if let Some(HeaderValue::Str(t)) = headers.get(JmsHeaders::TYPE) {
            let _ = msg.set_jms_type(t);
        }
        for name in headers.keys() {
            if name.trim().is_empty() || name.starts_with(JmsHeaders::PREFIX) {
                continue;
            }
            let Some(value) = headers.get(&name) else {
                continue;
            };
            let jms = match (&value, name.as_str()) {
                (HeaderValue::MimeType(m), MessageHeaders::CONTENT_TYPE) => {
                    Some(JmsValue::Str(m.to_string()))
                }
                _ => to_jms_value(&value),
            };
            if let Some(jms) = jms {
                let _ = msg.set_object_property(&self.from_header_name(&name), jms);
            }
        }
    }

    /// Spring: `toHeaders(jakarta.jms.Message)`.
    pub fn to_headers(&self, msg: &dyn JmsMessageAccess) -> MessageHeaders {
        let mut h: Vec<(String, HeaderValue)> = Vec::new();
        let mut put = |k: &str, v: HeaderValue| h.push((k.to_string(), v));
        if let Ok(Some(c)) = msg.jms_correlation_id() {
            put(JmsHeaders::CORRELATION_ID, HeaderValue::Str(c));
        }
        if let Ok(Some(d)) = msg.jms_destination() {
            put(JmsHeaders::DESTINATION, destination_header(d));
        }
        if let Ok(m) = msg.jms_delivery_mode() {
            put(JmsHeaders::DELIVERY_MODE, HeaderValue::Int(m));
        }
        if let Ok(e) = msg.jms_expiration() {
            put(JmsHeaders::EXPIRATION, HeaderValue::Long(e));
        }
        if let Ok(Some(id)) = msg.jms_message_id() {
            put(JmsHeaders::MESSAGE_ID, HeaderValue::Str(id));
        }
        if let Ok(p) = msg.jms_priority() {
            put(JmsHeaders::PRIORITY, HeaderValue::Int(p));
        }
        if let Ok(Some(d)) = msg.jms_reply_to() {
            put(JmsHeaders::REPLY_TO, destination_header(d));
        }
        if let Ok(r) = msg.jms_redelivered() {
            put(JmsHeaders::REDELIVERED, HeaderValue::Bool(r));
        }
        if let Ok(Some(t)) = msg.jms_type() {
            put(JmsHeaders::TYPE, HeaderValue::Str(t));
        }
        if let Ok(t) = msg.jms_timestamp() {
            put(JmsHeaders::TIMESTAMP, HeaderValue::Long(t));
        }
        if let Ok(names) = msg.property_names() {
            for n in names {
                if let Ok(Some(v)) = msg.object_property(&n) {
                    let name = self.to_header_name(&n);
                    let value = match (name.as_str(), &v) {
                        (MessageHeaders::CONTENT_TYPE, JmsValue::Str(s)) => {
                            match ultrafast_messaging::MimeType::parse_media_type(s) {
                                Ok(m) => HeaderValue::MimeType(m),
                                Err(_) => from_jms_value(v),
                            }
                        }
                        _ => from_jms_value(v),
                    };
                    put(&name, value);
                }
            }
        }
        MessageHeaders::new(h)
    }
}
