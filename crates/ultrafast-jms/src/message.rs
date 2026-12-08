//! JMS messages. Spring/JMS: `jakarta.jms.Message`, `TextMessage`, `BytesMessage`,
//! `Destination` and the `JMS*` header fields, as plain data.

use std::collections::BTreeMap;

use crate::error::JmsError;

/// A message property value. JMS: the property types `Boolean, Byte, Short, Integer, Long,
/// Float, Double, String` (plus `byte[]`, which Spring's header mapper also accepts).
#[derive(Clone, Debug, PartialEq)]
pub enum JmsValue {
    /// `Boolean`.
    Bool(bool),
    /// `Byte`.
    Byte(i8),
    /// `Short`.
    Short(i16),
    /// `Integer`.
    Int(i32),
    /// `Long`.
    Long(i64),
    /// `Float`.
    Float(f32),
    /// `Double`.
    Double(f64),
    /// `String`.
    Str(String),
    /// `byte[]`.
    Bytes(Vec<u8>),
}

impl JmsValue {
    /// The value rendered as text (used by selectors and number-to-string correlation ids).
    pub fn to_text(&self) -> String {
        match self {
            JmsValue::Bool(v) => v.to_string(),
            JmsValue::Byte(v) => v.to_string(),
            JmsValue::Short(v) => v.to_string(),
            JmsValue::Int(v) => v.to_string(),
            JmsValue::Long(v) => v.to_string(),
            JmsValue::Float(v) => v.to_string(),
            JmsValue::Double(v) => v.to_string(),
            JmsValue::Str(v) => v.clone(),
            JmsValue::Bytes(v) => format!("{v:?}"),
        }
    }
}

/// JMS: `jakarta.jms.Destination` (`Queue` or `Topic`). The AMQP backend maps both to a queue
/// on the default exchange.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Destination {
    name: String,
    topic: bool,
}

impl Destination {
    /// JMS: `session.createQueue(name)`.
    pub fn queue(name: impl Into<String>) -> Self {
        Destination {
            name: name.into(),
            topic: false,
        }
    }
    /// JMS: `session.createTopic(name)`.
    pub fn topic(name: impl Into<String>) -> Self {
        Destination {
            name: name.into(),
            topic: true,
        }
    }
    /// The queue or topic name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether this is a topic.
    pub fn is_topic(&self) -> bool {
        self.topic
    }
}

/// The body of a message. JMS: `TextMessage#getText` or `BytesMessage#readBytes`.
#[derive(Clone, Debug, PartialEq)]
pub enum JmsBody {
    /// `TextMessage`.
    Text(String),
    /// `BytesMessage`.
    Bytes(Vec<u8>),
}

impl JmsBody {
    /// The body as bytes (text is UTF-8).
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            JmsBody::Text(t) => t.as_bytes().to_vec(),
            JmsBody::Bytes(b) => b.clone(),
        }
    }
}

/// `DeliveryMode.NON_PERSISTENT`.
pub const NON_PERSISTENT: i32 = 1;
/// `DeliveryMode.PERSISTENT`.
pub const PERSISTENT: i32 = 2;
/// `Message.DEFAULT_PRIORITY`.
pub const DEFAULT_PRIORITY: i32 = 4;

/// A JMS message: header fields, properties and a body.
#[derive(Clone, Debug, PartialEq)]
pub struct JmsMessage {
    /// The body.
    pub body: JmsBody,
    /// User properties (`setXxxProperty`).
    pub properties: BTreeMap<String, JmsValue>,
    /// `JMSCorrelationID`.
    pub correlation_id: Option<String>,
    /// `JMSReplyTo`.
    pub reply_to: Option<Destination>,
    /// `JMSType`.
    pub jms_type: Option<String>,
    /// `JMSMessageID`.
    pub message_id: Option<String>,
    /// `JMSDestination`.
    pub destination: Option<Destination>,
    /// `JMSDeliveryMode`.
    pub delivery_mode: i32,
    /// `JMSExpiration`: absolute epoch milliseconds, `0` for never.
    pub expiration: i64,
    /// `JMSPriority`.
    pub priority: i32,
    /// `JMSRedelivered`.
    pub redelivered: bool,
    /// `JMSTimestamp`: epoch milliseconds, `0` when not sent yet.
    pub timestamp: i64,
}

impl JmsMessage {
    fn with_body(body: JmsBody) -> Self {
        JmsMessage {
            body,
            properties: BTreeMap::new(),
            correlation_id: None,
            reply_to: None,
            jms_type: None,
            message_id: None,
            destination: None,
            delivery_mode: PERSISTENT,
            expiration: 0,
            priority: DEFAULT_PRIORITY,
            redelivered: false,
            timestamp: 0,
        }
    }
    /// JMS: `session.createTextMessage(text)`.
    pub fn text(text: impl Into<String>) -> Self {
        Self::with_body(JmsBody::Text(text.into()))
    }
    /// JMS: `session.createBytesMessage()` with `writeBytes`.
    pub fn bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self::with_body(JmsBody::Bytes(bytes.into()))
    }
    /// The text of a text message.
    pub fn get_text(&self) -> Option<&str> {
        match &self.body {
            JmsBody::Text(t) => Some(t),
            JmsBody::Bytes(_) => None,
        }
    }
    /// JMS: `setStringProperty`.
    pub fn set_string_property(&mut self, name: &str, v: &str) {
        self.properties.insert(name.into(), JmsValue::Str(v.into()));
    }
    /// JMS: `getStringProperty`.
    pub fn get_string_property(&self, name: &str) -> Option<String> {
        self.properties.get(name).map(JmsValue::to_text)
    }
    /// JMS: `setObjectProperty`.
    pub fn set_property(&mut self, name: &str, v: JmsValue) {
        self.properties.insert(name.into(), v);
    }
    /// JMS: `getObjectProperty`.
    pub fn get_property(&self, name: &str) -> Option<&JmsValue> {
        self.properties.get(name)
    }
}

/// Fallible access to the fields a header mapper reads and writes. JMS getters and setters
/// declare `throws JMSException`; implementing this for a wrapper that fails on chosen fields
/// is how Spring's tests prove that the mapper never fails on one bad property.
pub trait JmsMessageAccess {
    /// `getJMSCorrelationID`.
    fn jms_correlation_id(&self) -> Result<Option<String>, JmsError>;
    /// `setJMSCorrelationID`.
    fn set_jms_correlation_id(&mut self, v: String) -> Result<(), JmsError>;
    /// `getJMSDestination`.
    fn jms_destination(&self) -> Result<Option<Destination>, JmsError>;
    /// `getJMSDeliveryMode`.
    fn jms_delivery_mode(&self) -> Result<i32, JmsError>;
    /// `getJMSExpiration`.
    fn jms_expiration(&self) -> Result<i64, JmsError>;
    /// `getJMSMessageID`.
    fn jms_message_id(&self) -> Result<Option<String>, JmsError>;
    /// `getJMSPriority`.
    fn jms_priority(&self) -> Result<i32, JmsError>;
    /// `getJMSReplyTo`.
    fn jms_reply_to(&self) -> Result<Option<Destination>, JmsError>;
    /// `setJMSReplyTo`.
    fn set_jms_reply_to(&mut self, v: Destination) -> Result<(), JmsError>;
    /// `getJMSRedelivered`.
    fn jms_redelivered(&self) -> Result<bool, JmsError>;
    /// `getJMSType`.
    fn jms_type(&self) -> Result<Option<String>, JmsError>;
    /// `setJMSType`.
    fn set_jms_type(&mut self, v: String) -> Result<(), JmsError>;
    /// `getJMSTimestamp`.
    fn jms_timestamp(&self) -> Result<i64, JmsError>;
    /// `getPropertyNames`.
    fn property_names(&self) -> Result<Vec<String>, JmsError>;
    /// `getObjectProperty`.
    fn object_property(&self, name: &str) -> Result<Option<JmsValue>, JmsError>;
    /// `setObjectProperty`.
    fn set_object_property(&mut self, name: &str, v: JmsValue) -> Result<(), JmsError>;
}

impl JmsMessageAccess for JmsMessage {
    fn jms_correlation_id(&self) -> Result<Option<String>, JmsError> {
        Ok(self.correlation_id.clone())
    }
    fn set_jms_correlation_id(&mut self, v: String) -> Result<(), JmsError> {
        self.correlation_id = Some(v);
        Ok(())
    }
    fn jms_destination(&self) -> Result<Option<Destination>, JmsError> {
        Ok(self.destination.clone())
    }
    fn jms_delivery_mode(&self) -> Result<i32, JmsError> {
        Ok(self.delivery_mode)
    }
    fn jms_expiration(&self) -> Result<i64, JmsError> {
        Ok(self.expiration)
    }
    fn jms_message_id(&self) -> Result<Option<String>, JmsError> {
        Ok(self.message_id.clone())
    }
    fn jms_priority(&self) -> Result<i32, JmsError> {
        Ok(self.priority)
    }
    fn jms_reply_to(&self) -> Result<Option<Destination>, JmsError> {
        Ok(self.reply_to.clone())
    }
    fn set_jms_reply_to(&mut self, v: Destination) -> Result<(), JmsError> {
        self.reply_to = Some(v);
        Ok(())
    }
    fn jms_redelivered(&self) -> Result<bool, JmsError> {
        Ok(self.redelivered)
    }
    fn jms_type(&self) -> Result<Option<String>, JmsError> {
        Ok(self.jms_type.clone())
    }
    fn set_jms_type(&mut self, v: String) -> Result<(), JmsError> {
        self.jms_type = Some(v);
        Ok(())
    }
    fn jms_timestamp(&self) -> Result<i64, JmsError> {
        Ok(self.timestamp)
    }
    fn property_names(&self) -> Result<Vec<String>, JmsError> {
        Ok(self.properties.keys().cloned().collect())
    }
    fn object_property(&self, name: &str) -> Result<Option<JmsValue>, JmsError> {
        Ok(self.properties.get(name).cloned())
    }
    fn set_object_property(&mut self, name: &str, v: JmsValue) -> Result<(), JmsError> {
        self.properties.insert(name.into(), v);
        Ok(())
    }
}
