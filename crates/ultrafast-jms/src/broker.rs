//! The broker abstraction. Spring/JMS: `ConnectionFactory` + `Session` + `MessageProducer` /
//! `MessageConsumer`, reduced to what `JmsTemplate` and the listener containers need.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::error::JmsError;
use crate::message::{Destination, JmsMessage};
use crate::selector;

/// A message received from a broker that has not been acknowledged yet.
#[derive(Clone, Debug)]
pub struct Delivery {
    /// The message.
    pub message: JmsMessage,
    /// The queue it came from.
    pub destination: Destination,
    /// Broker specific token (the AMQP delivery tag, or the in-memory sequence number).
    pub tag: u64,
}

/// A messaging system. Implemented by [`InMemoryBroker`] and `AmqpBroker` (RabbitMQ, AMQP
/// 0.9.1). Topics are mapped to queues on both.
#[async_trait]
pub trait Broker: Send + Sync {
    /// Publishes `message` to `destination` (JMS: `MessageProducer#send`).
    async fn send(&self, destination: &Destination, message: &JmsMessage) -> Result<(), JmsError>;

    /// Takes the first message of `destination` that matches `selector`, waiting up to
    /// `timeout` (JMS: `MessageConsumer#receive(timeout)`). The message stays unacknowledged
    /// until [`ack`](Self::ack) or [`nack`](Self::nack).
    async fn receive(
        &self,
        destination: &Destination,
        selector: Option<&str>,
        timeout: Duration,
    ) -> Result<Option<Delivery>, JmsError>;

    /// Acknowledges a delivery (JMS: `Message#acknowledge`).
    async fn ack(&self, delivery: &Delivery) -> Result<(), JmsError>;

    /// Rejects a delivery. With `requeue` the message is redelivered with `JMSRedelivered`
    /// set (JMS: `Session#recover`).
    async fn nack(&self, delivery: &Delivery, requeue: bool) -> Result<(), JmsError>;

    /// Deletes a queue (JMS: `TemporaryQueue#delete`).
    async fn delete_destination(&self, destination: &Destination) -> Result<(), JmsError>;
}

pub(crate) fn check_destination(d: &Destination) -> Result<(), JmsError> {
    if d.name().trim().is_empty() {
        return Err(JmsError::DestinationResolution(
            "Destination name must not be empty".into(),
        ));
    }
    Ok(())
}

pub(crate) fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Default)]
struct State {
    queues: HashMap<String, VecDeque<JmsMessage>>,
    unacked: HashMap<u64, (String, JmsMessage)>,
    next_tag: u64,
}

/// A broker that keeps queues in memory. Spring's tests use mocks and stubs for this role;
/// here it is a real, thread-safe queue so listener containers can run against it.
#[derive(Default)]
pub struct InMemoryBroker {
    state: Mutex<State>,
    notify: Notify,
}

impl InMemoryBroker {
    /// An empty broker.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Messages waiting in `destination` (not counting unacknowledged ones).
    pub fn queue_depth(&self, destination: &Destination) -> usize {
        self.state()
            .queues
            .get(destination.name())
            .map_or(0, VecDeque::len)
    }

    /// Deliveries handed out and not acknowledged yet.
    pub fn unacked_count(&self) -> usize {
        self.state().unacked.len()
    }

    fn take(&self, destination: &Destination, selector: Option<&str>) -> Option<Delivery> {
        let mut st = self.state();
        let now = now_millis();
        let q = st.queues.get_mut(destination.name())?;
        q.retain(|m| m.expiration == 0 || m.expiration > now);
        let pos = q
            .iter()
            .position(|m| selector.is_none_or(|s| selector::matches(s, m)))?;
        let message = q.remove(pos)?;
        st.next_tag += 1;
        let tag = st.next_tag;
        st.unacked
            .insert(tag, (destination.name().to_string(), message.clone()));
        Some(Delivery {
            message,
            destination: destination.clone(),
            tag,
        })
    }
}

#[async_trait]
impl Broker for InMemoryBroker {
    async fn send(&self, destination: &Destination, message: &JmsMessage) -> Result<(), JmsError> {
        check_destination(destination)?;
        let mut m = message.clone();
        m.destination = Some(destination.clone());
        self.state()
            .queues
            .entry(destination.name().to_string())
            .or_default()
            .push_back(m);
        self.notify.notify_waiters();
        Ok(())
    }

    async fn receive(
        &self,
        destination: &Destination,
        selector: Option<&str>,
        timeout: Duration,
    ) -> Result<Option<Delivery>, JmsError> {
        check_destination(destination)?;
        let deadline = Instant::now() + timeout;
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(d) = self.take(destination, selector) {
                return Ok(Some(d));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let _ = tokio::time::timeout(left.min(Duration::from_millis(100)), notified).await;
        }
    }

    async fn ack(&self, delivery: &Delivery) -> Result<(), JmsError> {
        self.state().unacked.remove(&delivery.tag);
        Ok(())
    }

    async fn nack(&self, delivery: &Delivery, requeue: bool) -> Result<(), JmsError> {
        let entry = self.state().unacked.remove(&delivery.tag);
        if let (true, Some((queue, mut m))) = (requeue, entry) {
            m.redelivered = true;
            self.state().queues.entry(queue).or_default().push_front(m);
            self.notify.notify_waiters();
        }
        Ok(())
    }

    async fn delete_destination(&self, destination: &Destination) -> Result<(), JmsError> {
        self.state().queues.remove(destination.name());
        Ok(())
    }
}
