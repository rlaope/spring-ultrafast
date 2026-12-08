//! The AMQP 0.9.1 backend (RabbitMQ), on `lapin`.
//!
//! A JMS queue or topic is a durable queue on the default exchange. `receive` polls with
//! `basic.get`, so one channel serves every consumer and a selector can be applied
//! client-side (a message that does not match is requeued).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use lapin::options::{
    BasicAckOptions, BasicGetOptions, BasicNackOptions, BasicPublishOptions, QueueDeclareOptions,
    QueueDeleteOptions,
};
use lapin::types::{AMQPValue, FieldTable, ShortString};
use lapin::{BasicProperties, Channel, Connection, ConnectionProperties};
use tokio::sync::Mutex;

use crate::broker::{Broker, Delivery, check_destination, now_millis};
use crate::error::JmsError;
use crate::message::{Destination, JmsBody, JmsMessage, JmsValue};
use crate::selector;

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const TYPE_PREFIX: &str = "jms-type-";

fn broker_err(e: impl std::fmt::Display) -> JmsError {
    JmsError::Broker(e.to_string())
}

fn short(s: &str) -> ShortString {
    ShortString::from(s)
}

/// A [`Broker`] over RabbitMQ (any AMQP 0.9.1 server).
pub struct AmqpBroker {
    connection: Connection,
    channel: Channel,
    declared: Mutex<std::collections::HashSet<String>>,
}

impl AmqpBroker {
    /// Connects, e.g. `AmqpBroker::connect("amqp://127.0.0.1:5672/%2f")`. The `lapin` runtime
    /// is the current tokio runtime.
    pub async fn connect(uri: &str) -> Result<Self, JmsError> {
        let connection = Connection::connect(uri, ConnectionProperties::default())
            .await
            .map_err(broker_err)?;
        let channel = connection.create_channel().await.map_err(broker_err)?;
        Ok(AmqpBroker {
            connection,
            channel,
            declared: Mutex::new(Default::default()),
        })
    }

    /// Closes the connection.
    pub async fn close(&self) -> Result<(), JmsError> {
        self.connection
            .close(200, "bye".into())
            .await
            .map_err(broker_err)
    }

    async fn declare(&self, d: &Destination) -> Result<(), JmsError> {
        check_destination(d)?;
        let mut declared = self.declared.lock().await;
        if declared.contains(d.name()) {
            return Ok(());
        }
        self.channel
            .queue_declare(
                short(d.name()),
                QueueDeclareOptions {
                    durable: true,
                    ..Default::default()
                },
                FieldTable::default(),
            )
            .await
            .map_err(broker_err)?;
        declared.insert(d.name().to_string());
        Ok(())
    }
}

fn to_amqp(v: &JmsValue) -> AMQPValue {
    match v {
        JmsValue::Bool(b) => AMQPValue::Boolean(*b),
        JmsValue::Byte(b) => AMQPValue::ShortShortInt(*b),
        JmsValue::Short(s) => AMQPValue::ShortInt(*s),
        JmsValue::Int(i) => AMQPValue::LongInt(*i),
        JmsValue::Long(l) => AMQPValue::LongLongInt(*l),
        JmsValue::Float(f) => AMQPValue::Float(*f),
        JmsValue::Double(d) => AMQPValue::Double(*d),
        JmsValue::Str(s) => AMQPValue::LongString(s.as_str().into()),
        JmsValue::Bytes(b) => AMQPValue::LongString(b.clone().into()),
    }
}

fn from_amqp(v: &AMQPValue) -> Option<JmsValue> {
    Some(match v {
        AMQPValue::Boolean(b) => JmsValue::Bool(*b),
        AMQPValue::ShortShortInt(b) => JmsValue::Byte(*b),
        AMQPValue::ShortInt(s) => JmsValue::Short(*s),
        AMQPValue::LongInt(i) => JmsValue::Int(*i),
        AMQPValue::LongLongInt(l) => JmsValue::Long(*l),
        AMQPValue::Float(f) => JmsValue::Float(*f),
        AMQPValue::Double(d) => JmsValue::Double(*d),
        AMQPValue::LongString(s) => {
            JmsValue::Str(String::from_utf8_lossy(s.as_bytes()).into_owned())
        }
        AMQPValue::ShortString(s) => JmsValue::Str(s.as_str().to_string()),
        _ => return None,
    })
}

fn properties_of(m: &JmsMessage) -> BasicProperties {
    let mut table = FieldTable::default();
    for (k, v) in &m.properties {
        table.insert(short(k), to_amqp(v));
    }
    for (k, v) in &m.properties {
        if let JmsValue::Bytes(_) = v {
            table.insert(
                short(&format!("{TYPE_PREFIX}{k}")),
                AMQPValue::Boolean(true),
            );
        }
    }
    let mut p = BasicProperties::default()
        .with_headers(table)
        .with_delivery_mode(m.delivery_mode as u8)
        .with_priority(m.priority.clamp(0, 9) as u8)
        .with_timestamp(now_millis() as u64 / 1000)
        .with_content_type(
            match m.body {
                JmsBody::Text(_) => "text/plain",
                JmsBody::Bytes(_) => "application/octet-stream",
            }
            .into(),
        );
    if let Some(c) = &m.correlation_id {
        p = p.with_correlation_id(short(c));
    }
    if let Some(r) = &m.reply_to {
        p = p.with_reply_to(short(r.name()));
    }
    if let Some(t) = &m.jms_type {
        p = p.with_type(short(t));
    }
    if let Some(id) = &m.message_id {
        p = p.with_message_id(short(id));
    }
    if m.expiration > 0 {
        let ttl = (m.expiration - now_millis()).max(1);
        p = p.with_expiration(short(&ttl.to_string()));
    }
    p
}

fn message_of(d: &lapin::message::Delivery, destination: &Destination) -> JmsMessage {
    let p = &d.properties;
    let text = p
        .content_type()
        .as_ref()
        .is_some_and(|c| c.as_str() == "text/plain");
    let mut m = if text {
        JmsMessage::text(String::from_utf8_lossy(&d.data).into_owned())
    } else {
        JmsMessage::bytes(d.data.clone())
    };
    let mut props: BTreeMap<String, JmsValue> = BTreeMap::new();
    if let Some(t) = p.headers() {
        for (k, v) in t.inner() {
            if k.as_str().starts_with(TYPE_PREFIX) {
                continue;
            }
            if let Some(mut jv) = from_amqp(v) {
                let marked = t
                    .inner()
                    .contains_key(&short(&format!("{TYPE_PREFIX}{}", k.as_str())));
                if let (true, JmsValue::Str(s)) = (marked, &jv) {
                    jv = JmsValue::Bytes(s.clone().into_bytes());
                }
                props.insert(k.as_str().to_string(), jv);
            }
        }
    }
    m.properties = props;
    m.correlation_id = p.correlation_id().as_ref().map(|s| s.as_str().to_string());
    m.reply_to = p
        .reply_to()
        .as_ref()
        .map(|s| Destination::queue(s.as_str()));
    m.jms_type = p.kind().as_ref().map(|s| s.as_str().to_string());
    m.message_id = p.message_id().as_ref().map(|s| s.as_str().to_string());
    m.delivery_mode = p.delivery_mode().map_or(2, i32::from);
    m.priority = p.priority().map_or(4, i32::from);
    m.timestamp = p.timestamp().map_or(0, |t| (t * 1000) as i64);
    m.redelivered = d.redelivered;
    m.destination = Some(destination.clone());
    m
}

#[async_trait]
impl Broker for AmqpBroker {
    async fn send(&self, destination: &Destination, message: &JmsMessage) -> Result<(), JmsError> {
        self.declare(destination).await?;
        let mut m = message.clone();
        if m.message_id.is_none() {
            m.message_id = Some(format!("ID:{}", uuid::Uuid::new_v4()));
        }
        self.channel
            .basic_publish(
                "".into(),
                short(destination.name()),
                BasicPublishOptions::default(),
                &m.body.to_bytes(),
                properties_of(&m),
            )
            .await
            .map_err(broker_err)?
            .await
            .map_err(broker_err)?;
        Ok(())
    }

    async fn receive(
        &self,
        destination: &Destination,
        selector: Option<&str>,
        timeout: Duration,
    ) -> Result<Option<Delivery>, JmsError> {
        self.declare(destination).await?;
        let deadline = Instant::now() + timeout;
        loop {
            let got = self
                .channel
                .basic_get(short(destination.name()), BasicGetOptions { no_ack: false })
                .await
                .map_err(broker_err)?;
            if let Some(msg) = got {
                let jms = message_of(&msg.delivery, destination);
                let tag = msg.delivery.delivery_tag;
                if selector.is_none_or(|s| selector::matches(s, &jms)) {
                    return Ok(Some(Delivery {
                        message: jms,
                        destination: destination.clone(),
                        tag,
                    }));
                }
                self.channel
                    .basic_nack(
                        tag,
                        BasicNackOptions {
                            requeue: true,
                            ..Default::default()
                        },
                    )
                    .await
                    .map_err(broker_err)?;
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            tokio::time::sleep(
                POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
            )
            .await;
        }
    }

    async fn ack(&self, delivery: &Delivery) -> Result<(), JmsError> {
        self.channel
            .basic_ack(delivery.tag, BasicAckOptions::default())
            .await
            .map_err(broker_err)
    }

    async fn nack(&self, delivery: &Delivery, requeue: bool) -> Result<(), JmsError> {
        self.channel
            .basic_nack(
                delivery.tag,
                BasicNackOptions {
                    requeue,
                    ..Default::default()
                },
            )
            .await
            .map_err(broker_err)
    }

    async fn delete_destination(&self, destination: &Destination) -> Result<(), JmsError> {
        self.declare(destination).await?;
        self.channel
            .queue_delete(short(destination.name()), QueueDeleteOptions::default())
            .await
            .map_err(broker_err)?;
        self.declared.lock().await.remove(destination.name());
        Ok(())
    }
}
