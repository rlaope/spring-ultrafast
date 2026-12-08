//! Replaces Spring Framework's `spring-messaging` module.
//!
//! The messaging abstractions shared by `ultrafast-websocket` (STOMP over WebSocket) and
//! `ultrafast-jms`, plus STOMP 1.2 and an in-memory broker.
//!
//! # The abstractions (start here when building on this crate, e.g. the JMS slice)
//!
//! | Rust | Spring | Notes |
//! |---|---|---|
//! | [`Message<T>`] | `Message<T>` / `GenericMessage` | payload + [`MessageHeaders`]. Channels move `Message<Bytes>` (serialized form). |
//! | [`MessageHeaders`] | `MessageHeaders` | immutable map of [`HeaderValue`]s with `id` / `timestamp`; `get_as::<T>()` is `get(key, Class)`. |
//! | [`MessageBuilder`] | `MessageBuilder` | `with_payload`, `from_message`, `set_header`, `copy_headers`, `build`, `create_message`. |
//! | [`MessageHeaderAccessor`] | `MessageHeaderAccessor` + `NativeMessageHeaderAccessor` | mutable view; `get_message_headers()` returns the linked headers, `get_accessor(headers)` finds the accessor again. Native (protocol) headers live under `nativeHeaders`. |
//! | [`MessageChannel`], [`SubscribableChannel`], [`MessageHandler`] | same names | `send` returns `Ok(false)` when an interceptor stops the message. |
//! | [`ExecutorSubscribableChannel`] | same | synchronous or through a [`channel::TaskExecutor`]; [`ChannelInterceptor`] has Spring's six callbacks. |
//! | [`converter::MessageConverter`] | `MessageConverter` | `from_message(message, TargetType::of::<T>())` / `to_message(Payload, headers)`; [`converter::from_message`] gives a typed result. String, bytes and serde-JSON converters plus [`converter::CompositeMessageConverter`]. |
//! | [`SimpMessagingTemplate`] | `SimpMessagingTemplate` | `convert_and_send`, `convert_and_send_to_user`, `send`. |
//! | [`MessagingException`] | `MessagingException` family | `Display` starts with the Spring exception name. |
//!
//! A JMS-style crate reuses `Message<Bytes>`, the header accessors (application properties
//! map naturally to headers), the converters (JSON for `MappingJackson2MessageConverter`) and
//! [`MessageChannel`] for in-memory delivery.
//!
//! # STOMP and the simple broker
//!
//! - [`stomp::StompDecoder`] / [`stomp::BufferingStompDecoder`] / [`stomp::StompEncoder`]: the
//!   STOMP 1.2 frame codec (escaping, `content-length`, heartbeats, partial frames).
//! - [`stomp::StompHeaderAccessor`] / [`simp::SimpMessageHeaderAccessor`]: frame headers kept in
//!   sync with the `simp*` headers.
//! - [`broker::SimpleBrokerMessageHandler`] with [`broker::DefaultSubscriptionRegistry`]
//!   (Ant-style destination patterns, SpEL selector headers, heartbeats): CONNECT, SUBSCRIBE,
//!   UNSUBSCRIBE, SEND/MESSAGE, DISCONNECT.
//!
//! # `@MessageMapping`
//!
//! `#[message_controller]` on a struct and on its impl block turns `#[message_mapping("/x")]`
//! (and `#[subscribe_mapping]`) methods into [`handler::MessageHandlerMethod`]s. Parameters:
//! `#[payload]` (converted payload; also the default for `serde` types), `#[destination_variable]`,
//! `#[header("name")]`, `Message<Bytes>`, `MessageHeaders`, the accessors, `Option<Arc<dyn Principal>>`.
//! Return values go to `#[send_to("/topic/x")]`, `#[send_to_user("/queue/x")]` or, by default,
//! `/topic` + the destination (Spring's `SendToMethodReturnValueHandler`).
//!
//! ```text
//! #[message_controller]
//! pub struct ChatController;
//!
//! #[message_controller]
//! impl ChatController {
//!     #[message_mapping("/chat")]
//!     #[send_to("/topic/messages")]
//!     async fn chat(&self, #[payload] msg: ChatMessage) -> ChatMessage { msg }
//! }
//! ```

#![warn(missing_docs)]

pub mod accessor;
pub mod broker;
pub mod channel;
pub mod converter;
pub mod error;
pub mod handler;
pub mod headers;
pub mod message;
pub mod path;
pub mod simp;
pub mod stomp;
pub mod template;

pub use accessor::{
    ErrorMessage, IdTimestampMessageHeaderInitializer, MessageHeaderAccessor,
    MessageHeaderInitializer, NATIVE_HEADERS,
};
pub use broker::{
    DefaultSubscriptionRegistry, SimpleBrokerMessageHandler, SubscriptionMap, SubscriptionRegistry,
    TaskScheduler, ThreadTaskScheduler,
};
pub use channel::{
    ChannelInterceptor, ExecutorSubscribableChannel, ImmutableMessageChannelInterceptor,
    MessageChannel, MessageHandler, StubMessageChannel, SubscribableChannel,
};
pub use converter::{
    ByteArrayMessageConverter, CompositeMessageConverter, JsonMessageConverter, MessageConverter,
    Payload, StringMessageConverter, TargetType,
};
pub use error::MessagingException;
pub use handler::{
    DestinationPatternsMessageCondition, MessageController, MessageHandlerMethod,
    SimpAnnotationMethodMessageHandler,
};
pub use headers::{
    HeaderValue, MessageHeaders, MimeType, NativeHeaders, Principal, SessionAttributes,
    SimplePrincipal,
};
pub use message::{Message, MessageBuilder};
pub use path::{AntPathMatcher, PathMatcher};
pub use simp::{SimpMessageHeaderAccessor, SimpMessageType};
pub use stomp::{
    BufferingStompDecoder, StompCommand, StompDecoder, StompEncoder, StompHeaderAccessor,
};
pub use template::{SendHeaders, SimpMessagingTemplate};

pub use bytes::Bytes;
pub use ultrafast_messaging_macros::{
    destination_variable, header, message_controller, message_mapping, payload, send_to,
    send_to_user, subscribe_mapping,
};

/// Support items for `ultrafast-messaging-macros` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use std::boxed::Box;
    pub use std::sync::Arc;
    pub use ultrafast_context;
    pub use ultrafast_macros::component;
}
