//! chat: STOMP over WebSocket with spring-ultrafast.
//!
//! - `StompConfig` (Spring: a `WebSocketMessageBrokerConfigurer` with
//!   `@EnableWebSocketMessageBroker`): STOMP endpoint `/ws`, simple broker for `/topic` and
//!   `/queue`, application prefix `/app`.
//! - `ChatController` (`#[message_controller]`, Spring: `@Controller` with `@MessageMapping`):
//!   `SEND /app/chat/{room}` is broadcast to `/topic/room.{room}`; `SUBSCRIBE /app/rooms`
//!   answers the subscriber directly with the room list (`@SubscribeMapping`).
//! - `AnnouncementController` (`#[rest_controller]`): `POST /announce/{room}` pushes a message
//!   to the room through the injected `SimpMessagingTemplate`, so plain HTTP and the
//!   WebSocket share one port.
//! - `Echo` (`#[websocket("/echo")]`): a raw `WebSocketHandler` without STOMP.
//!
//! Run: `cargo run -p chat` (port from `server.port`, default 8080), then the Node e2e in
//! `e2e/` (see `e2e/README.md`) or any STOMP client against `ws://localhost:8080/ws`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use ultrafast::application;
use ultrafast_messaging::{SimpMessagingTemplate, message_controller};
use ultrafast_webmvc::rest_controller;
use ultrafast_websocket::{
    BoxError, MessageBrokerRegistry, StompEndpointRegistry, TextMessage, WebSocketHandler,
    WebSocketMessage, WebSocketMessageBrokerConfigurer, WebSocketSession, websocket,
};

/// A chat message as clients send it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Who wrote it.
    pub from: String,
    /// The text.
    pub text: String,
}

/// A chat message as the server broadcasts it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Posted {
    /// The room.
    pub room: String,
    /// Who wrote it.
    pub from: String,
    /// The text.
    pub text: String,
    /// Server-side sequence number.
    pub seq: u64,
}

/// Spring: `@Configuration @EnableWebSocketMessageBroker class WebSocketConfig implements
/// WebSocketMessageBrokerConfigurer`.
#[ultrafast::component(provides(dyn WebSocketMessageBrokerConfigurer))]
pub struct StompConfig;

impl WebSocketMessageBrokerConfigurer for StompConfig {
    fn register_stomp_endpoints(&self, registry: &mut StompEndpointRegistry) {
        registry
            .add_endpoint(&["/ws"])
            .set_allowed_origin_patterns(&["*"]);
    }

    fn configure_message_broker(&self, registry: &mut MessageBrokerRegistry) {
        registry.enable_simple_broker(&["/topic", "/queue"]);
        registry.set_application_destination_prefixes(&["/app"]);
    }
}

/// Spring: `@Controller class ChatController` with `@MessageMapping` methods.
#[message_controller]
pub struct ChatController {
    #[default(AtomicU64::new(0))]
    seq: AtomicU64,
}

#[message_controller]
impl ChatController {
    /// Spring: `@MessageMapping("/chat/{room}") @SendTo("/topic/room.{room}")`.
    #[message_mapping("/chat/{room}")]
    #[send_to("/topic/room.{room}")]
    fn post(
        &self,
        #[destination_variable] room: String,
        #[payload] message: ChatMessage,
    ) -> Posted {
        Posted {
            room,
            from: message.from,
            text: message.text,
            seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
        }
    }

    /// Spring: `@SubscribeMapping("/rooms")`: the reply goes only to the subscriber.
    #[subscribe_mapping("/rooms")]
    fn rooms(&self) -> Vec<String> {
        vec!["general".into(), "random".into()]
    }
}

/// Spring: a `@RestController` that injects `SimpMessagingTemplate`.
#[rest_controller]
pub struct AnnouncementController {
    template: Arc<SimpMessagingTemplate>,
}

#[rest_controller]
impl AnnouncementController {
    /// `POST /announce/{room}` with a text body: broadcast as `system`.
    #[post_mapping("/announce/{room}")]
    fn announce(&self, #[path_variable] room: String, #[request_body] text: String) -> String {
        let posted = Posted {
            room: room.clone(),
            from: "system".into(),
            text,
            seq: 0,
        };
        match self
            .template
            .convert_and_send(&format!("/topic/room.{room}"), &posted)
        {
            Ok(()) => "sent".into(),
            Err(e) => format!("failed: {e}"),
        }
    }
}

/// Spring: a `TextWebSocketHandler` registered with `registry.addHandler(echo, "/echo")`.
#[websocket("/echo", allowed_origin_patterns("*"))]
pub struct Echo;

impl WebSocketHandler for Echo {
    fn handle_text_message(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: TextMessage,
    ) -> Result<(), BoxError> {
        session.send_message(WebSocketMessage::text(format!(
            "echo: {}",
            message.get_payload()
        )))
    }
}

/// Spring Boot: `ChatApplication`.
#[application]
pub struct ChatApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<ChatApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
