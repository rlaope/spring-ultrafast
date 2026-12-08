//! Replaces Spring Framework's `spring-jms` module.
//!
//! * [`MessagingTemplate`] (`JmsTemplate` + `JmsMessagingTemplate`) over a [`Broker`], with
//!   [`AmqpBroker`] (RabbitMQ, AMQP 0.9.1, `lapin`) and [`InMemoryBroker`].
//! * `#[jms_listeners]` / `#[jms_listener(destination = "q", concurrency = "1-4", ack = "client")]`
//!   methods, run by an auto-registered lifecycle bean that is inert without listeners.
//! * [`ListenerContainer`], the header mapper ([`SimpleJmsHeaderMapper`]) and message
//!   converters (JSON through serde).

pub mod amqp;
pub mod broker;
mod container;
pub mod converter;
pub mod error;
pub mod headers;
pub mod listener;
pub mod message;
pub mod selector;
pub mod template;

pub use amqp::AmqpBroker;
pub use broker::{Broker, Delivery, InMemoryBroker};
pub use container::{
    ENABLED_PROPERTY, LISTENER_REGISTRY_BEAN_NAME, ListenerRegistry, URL_PROPERTY,
};
pub use converter::{
    JmsMessageConverter, JmsMessageType, JsonJmsMessageConverter, MessagingMessageConverter,
    PayloadConverter, SimpleMessageConverter,
};
pub use error::JmsError;
pub use headers::{JmsHeaders, SimpleJmsHeaderMapper};
pub use listener::{
    AckMode, ErrorHandler, JmsListenerBean, JmsListenerEndpoint, ListenerContainer,
    LoggingErrorHandler, MessageListener, MessagingListenerAdapter,
};
pub use message::{Destination, JmsBody, JmsMessage, JmsMessageAccess, JmsValue};
pub use template::{DestinationResolver, DynamicDestinationResolver, MessagingTemplate};
pub use ultrafast_jms_macros::{jms_listener, jms_listeners};

#[doc(hidden)]
pub mod __private {
    pub use std::boxed::Box;
    pub use std::sync::Arc;
    pub use ultrafast_context;
    pub use ultrafast_macros::component;
    pub use ultrafast_messaging as messaging;
}
