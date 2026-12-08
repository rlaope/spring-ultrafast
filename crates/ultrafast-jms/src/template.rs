//! `JmsMessagingTemplate` over a [`Broker`]. Spring: `org.springframework.jms.core.JmsTemplate`
//! and `org.springframework.jms.core.JmsMessagingTemplate`.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use ultrafast_messaging::converter::from_message;
use ultrafast_messaging::{
    CompositeMessageConverter, HeaderValue, Message, MessageConverter, MessageHeaders, Payload,
};

use crate::broker::{Broker, Delivery, now_millis};
use crate::converter::{JmsMessageConverter, MessagingMessageConverter};
use crate::error::JmsError;
use crate::message::{Destination, JmsMessage};

/// Spring: `JmsDestinationAccessor#setDestinationResolver` target.
pub trait DestinationResolver: Send + Sync {
    /// Spring: `resolveDestinationName(session, name, pubSubDomain)`.
    fn resolve(&self, name: &str, pub_sub_domain: bool) -> Result<Destination, JmsError>;
}

/// Spring: `DynamicDestinationResolver`: a queue or topic with the given name.
#[derive(Clone, Copy, Debug, Default)]
pub struct DynamicDestinationResolver;

impl DestinationResolver for DynamicDestinationResolver {
    fn resolve(&self, name: &str, pub_sub_domain: bool) -> Result<Destination, JmsError> {
        if name.trim().is_empty() {
            return Err(JmsError::DestinationResolution(
                "Destination name must not be empty".into(),
            ));
        }
        Ok(if pub_sub_domain {
            Destination::topic(name)
        } else {
            Destination::queue(name)
        })
    }
}

/// The template. Spring: `JmsMessagingTemplate` (messaging API) on a `JmsTemplate`
/// (`delivery_mode`, `priority`, `time_to_live`, `receive_timeout`).
#[derive(Clone)]
pub struct MessagingTemplate {
    broker: Arc<dyn Broker>,
    payload_converter: Arc<dyn MessageConverter>,
    jms_converter: Arc<dyn JmsMessageConverter>,
    resolver: Arc<dyn DestinationResolver>,
    default_destination: Option<Destination>,
    pub_sub_domain: bool,
    receive_timeout: Duration,
    delivery_mode: i32,
    priority: i32,
    time_to_live: Duration,
}

impl MessagingTemplate {
    /// Spring: `new JmsMessagingTemplate(connectionFactory)`.
    pub fn new(broker: Arc<dyn Broker>) -> Self {
        MessagingTemplate {
            broker,
            payload_converter: Arc::new(CompositeMessageConverter::defaults()),
            jms_converter: Arc::new(MessagingMessageConverter::default()),
            resolver: Arc::new(DynamicDestinationResolver),
            default_destination: None,
            pub_sub_domain: false,
            receive_timeout: Duration::from_millis(1000),
            delivery_mode: crate::message::PERSISTENT,
            priority: crate::message::DEFAULT_PRIORITY,
            time_to_live: Duration::ZERO,
        }
    }

    /// Spring: `setDefaultDestination`.
    pub fn set_default_destination(&mut self, d: Destination) {
        self.default_destination = Some(d);
    }
    /// Spring: `setDefaultDestinationName`.
    pub fn set_default_destination_name(&mut self, name: &str) -> Result<(), JmsError> {
        self.default_destination = Some(self.resolver.resolve(name, self.pub_sub_domain)?);
        Ok(())
    }
    /// Spring: `getDefaultDestination`.
    pub fn default_destination(&self) -> Option<&Destination> {
        self.default_destination.as_ref()
    }
    /// Spring: `setMessageConverter` (the payload converter of `MessagingMessageConverter`).
    pub fn set_message_converter(&mut self, c: Arc<dyn MessageConverter>) {
        self.payload_converter = c;
    }
    /// Spring: `setJmsMessageConverter`.
    pub fn set_jms_message_converter(&mut self, c: Arc<dyn JmsMessageConverter>) {
        self.jms_converter = c;
    }
    /// Spring: `setDestinationResolver`.
    pub fn set_destination_resolver(&mut self, r: Arc<dyn DestinationResolver>) {
        self.resolver = r;
    }
    /// Spring: `setPubSubDomain`.
    pub fn set_pub_sub_domain(&mut self, v: bool) {
        self.pub_sub_domain = v;
    }
    /// Spring: `setReceiveTimeout`.
    pub fn set_receive_timeout(&mut self, t: Duration) {
        self.receive_timeout = t;
    }
    /// Spring: `setDeliveryMode` (`1` non persistent, `2` persistent).
    pub fn set_delivery_mode(&mut self, m: i32) {
        self.delivery_mode = m;
    }
    /// Spring: `setPriority`.
    pub fn set_priority(&mut self, p: i32) {
        self.priority = p;
    }
    /// Spring: `setTimeToLive`; zero means no expiration.
    pub fn set_time_to_live(&mut self, t: Duration) {
        self.time_to_live = t;
    }

    fn resolve_default(&self) -> Result<Destination, JmsError> {
        self.default_destination.clone().ok_or_else(|| {
            JmsError::IllegalState("No 'defaultDestination' or 'defaultDestinationName' specified. Check configuration of JmsTemplate.".into())
        })
    }

    fn resolve_name(&self, name: &str) -> Result<Destination, JmsError> {
        self.resolver.resolve(name, self.pub_sub_domain)
    }

    fn to_messaging<T: Serialize + Sync + 'static>(
        &self,
        payload: &T,
        headers: Option<&MessageHeaders>,
    ) -> Result<Message<Bytes>, JmsError> {
        self.payload_converter
            .to_message(&Payload::of(payload), headers)?
            .ok_or_else(|| {
                JmsError::MessageConversion(format!(
                    "Unable to convert payload of type [{}] to a message",
                    std::any::type_name::<T>()
                ))
            })
    }

    async fn do_send(
        &self,
        dest: &Destination,
        message: &Message<Bytes>,
        reply_to: Option<Destination>,
        correlation: Option<String>,
    ) -> Result<JmsMessage, JmsError> {
        let mut jms = self.jms_converter.to_message(message)?;
        let now = now_millis();
        jms.delivery_mode = self.delivery_mode;
        jms.priority = self.priority;
        jms.timestamp = now;
        jms.expiration = if self.time_to_live.is_zero() {
            0
        } else {
            now + self.time_to_live.as_millis() as i64
        };
        jms.message_id = Some(format!("ID:{}", uuid::Uuid::new_v4()));
        if reply_to.is_some() {
            jms.reply_to = reply_to;
        }
        if correlation.is_some() {
            jms.correlation_id = correlation;
        }
        self.broker.send(dest, &jms).await?;
        Ok(jms)
    }

    /// Spring: `send(Destination, Message)`.
    pub async fn send(&self, dest: &Destination, message: &Message<Bytes>) -> Result<(), JmsError> {
        self.do_send(dest, message, None, None).await.map(|_| ())
    }
    /// Spring: `send(String destinationName, Message)`.
    pub async fn send_to(&self, name: &str, message: &Message<Bytes>) -> Result<(), JmsError> {
        self.send(&self.resolve_name(name)?, message).await
    }
    /// Spring: `send(Message)`: to the default destination.
    pub async fn send_default(&self, message: &Message<Bytes>) -> Result<(), JmsError> {
        self.send(&self.resolve_default()?, message).await
    }

    /// Spring: `convertAndSend(Destination, Object)`.
    pub async fn convert_and_send<T: Serialize + Sync + 'static>(
        &self,
        dest: &Destination,
        payload: &T,
    ) -> Result<(), JmsError> {
        self.send(dest, &self.to_messaging(payload, None)?).await
    }
    /// Spring: `convertAndSend(String, Object)`.
    pub async fn convert_and_send_to<T: Serialize + Sync + 'static>(
        &self,
        name: &str,
        payload: &T,
    ) -> Result<(), JmsError> {
        self.convert_and_send(&self.resolve_name(name)?, payload)
            .await
    }
    /// Spring: `convertAndSend(Object)`: to the default destination.
    pub async fn convert_and_send_default<T: Serialize + Sync + 'static>(
        &self,
        payload: &T,
    ) -> Result<(), JmsError> {
        self.convert_and_send(&self.resolve_default()?, payload)
            .await
    }
    /// Spring: `convertAndSend(Destination, Object, Map<String,Object> headers)`.
    pub async fn convert_and_send_with_headers<T: Serialize + Sync + 'static>(
        &self,
        dest: &Destination,
        payload: &T,
        headers: Vec<(String, HeaderValue)>,
    ) -> Result<(), JmsError> {
        let h = MessageHeaders::new(headers);
        self.send(dest, &self.to_messaging(payload, Some(&h))?)
            .await
    }

    async fn do_receive(
        &self,
        dest: &Destination,
        selector: Option<&str>,
    ) -> Result<Option<Message<Bytes>>, JmsError> {
        let got = self
            .broker
            .receive(dest, selector, self.receive_timeout)
            .await?;
        self.accept(got).await
    }

    async fn accept(&self, got: Option<Delivery>) -> Result<Option<Message<Bytes>>, JmsError> {
        let Some(d) = got else { return Ok(None) };
        match self.jms_converter.from_message(&d.message) {
            Ok(m) => {
                self.broker.ack(&d).await?;
                Ok(Some(m))
            }
            Err(e) => {
                let _ = self.broker.nack(&d, true).await;
                Err(e)
            }
        }
    }

    /// Spring: `receive(Destination)`.
    pub async fn receive(&self, dest: &Destination) -> Result<Option<Message<Bytes>>, JmsError> {
        self.do_receive(dest, None).await
    }
    /// Spring: `receive(String)`.
    pub async fn receive_from(&self, name: &str) -> Result<Option<Message<Bytes>>, JmsError> {
        self.do_receive(&self.resolve_name(name)?, None).await
    }
    /// Spring: `receive()`: from the default destination.
    pub async fn receive_default(&self) -> Result<Option<Message<Bytes>>, JmsError> {
        self.do_receive(&self.resolve_default()?, None).await
    }
    /// Spring: `receiveSelected(Destination, String)`.
    pub async fn receive_selected(
        &self,
        dest: &Destination,
        selector: &str,
    ) -> Result<Option<Message<Bytes>>, JmsError> {
        self.do_receive(dest, Some(selector)).await
    }
    /// Spring: `receiveSelected(String, String)`.
    pub async fn receive_selected_from(
        &self,
        name: &str,
        selector: &str,
    ) -> Result<Option<Message<Bytes>>, JmsError> {
        self.do_receive(&self.resolve_name(name)?, Some(selector))
            .await
    }

    fn convert_payload<T: DeserializeOwned + Send + 'static>(
        &self,
        m: Option<Message<Bytes>>,
    ) -> Result<Option<T>, JmsError> {
        match m {
            None => Ok(None),
            Some(m) => Ok(from_message::<T>(&*self.payload_converter, &m)?),
        }
    }

    /// Spring: `receiveAndConvert(Destination, Class)`.
    pub async fn receive_and_convert<T: DeserializeOwned + Send + 'static>(
        &self,
        dest: &Destination,
    ) -> Result<Option<T>, JmsError> {
        let m = self.receive(dest).await?;
        self.convert_payload(m)
    }
    /// Spring: `receiveAndConvert(Class)`: from the default destination.
    pub async fn receive_and_convert_default<T: DeserializeOwned + Send + 'static>(
        &self,
    ) -> Result<Option<T>, JmsError> {
        let m = self.receive_default().await?;
        self.convert_payload(m)
    }
    /// Spring: `receiveSelectedAndConvert(Destination, String, Class)`.
    pub async fn receive_selected_and_convert<T: DeserializeOwned + Send + 'static>(
        &self,
        dest: &Destination,
        selector: &str,
    ) -> Result<Option<T>, JmsError> {
        let m = self.receive_selected(dest, selector).await?;
        self.convert_payload(m)
    }

    /// Spring: `sendAndReceive(Destination, Message)`: sends with a temporary reply queue and
    /// waits for the reply up to the receive timeout.
    pub async fn send_and_receive(
        &self,
        dest: &Destination,
        message: &Message<Bytes>,
    ) -> Result<Option<Message<Bytes>>, JmsError> {
        let reply_queue = Destination::queue(format!("temp-reply-{}", uuid::Uuid::new_v4()));
        let correlation = format!("{}", uuid::Uuid::new_v4());
        let result = async {
            self.do_send(
                dest,
                message,
                Some(reply_queue.clone()),
                Some(correlation.clone()),
            )
            .await?;
            let selector = format!("JMSCorrelationID = '{correlation}'");
            self.do_receive(&reply_queue, Some(&selector)).await
        }
        .await;
        let _ = self.broker.delete_destination(&reply_queue).await;
        result
    }
    /// Spring: `sendAndReceive(Message)`: to the default destination.
    pub async fn send_and_receive_default(
        &self,
        message: &Message<Bytes>,
    ) -> Result<Option<Message<Bytes>>, JmsError> {
        self.send_and_receive(&self.resolve_default()?, message)
            .await
    }
    /// Spring: `convertSendAndReceive(Destination, Object, Class)`.
    pub async fn convert_send_and_receive<
        T: Serialize + Sync + 'static,
        R: DeserializeOwned + Send + 'static,
    >(
        &self,
        dest: &Destination,
        request: &T,
    ) -> Result<Option<R>, JmsError> {
        let m = self.to_messaging(request, None)?;
        let reply = self.send_and_receive(dest, &m).await?;
        self.convert_payload(reply)
    }
}
