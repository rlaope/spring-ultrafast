//! Replaces Spring Framework's `spring-websocket` module.
//!
//! - [`WebSocketHandler`] / [`WebSocketSession`] and the messages ([`TextMessage`],
//!   [`BinaryMessage`], [`CloseStatus`]): Spring's `org.springframework.web.socket`.
//! - `#[websocket("/ws")]` on a struct that implements [`WebSocketHandler`] registers it as a
//!   bean mapped to `/ws` (Spring: `WebSocketConfigurer#registerWebSocketHandlers`).
//! - STOMP: a bean providing `dyn` [`WebSocketMessageBrokerConfigurer`] turns on STOMP over
//!   WebSocket with the simple broker and `#[message_mapping]` controllers from
//!   `ultrafast-messaging` (Spring: `@EnableWebSocketMessageBroker`). Inject
//!   `Arc<SimpMessagingTemplate>` to send to subscribers.
//! - The handshake: [`DefaultHandshakeHandler`], [`HandshakeInterceptor`] and
//!   [`OriginHandshakeInterceptor`] (same-origin only unless `allowed_origins` is set).
//!
//! The upgrade rides on the web server of `ultrafast-webmvc`: when the application has a
//! WebSocket endpoint, this crate swaps the `webServer` bean for a [`WebSocketServer`] that
//! serves the same dispatcher and the upgrades on the same `server.port`. Without endpoints
//! nothing here is registered (the definitions are removed before any bean is created).
//!
//! ```text
//! #[websocket("/echo")]
//! pub struct Echo;
//! impl WebSocketHandler for Echo {
//!     fn handle_text_message(&self, s: &Arc<dyn WebSocketSession>, m: TextMessage) -> Result<(), BoxError> {
//!         s.send_message(WebSocketMessage::text(m.get_payload()))
//!     }
//! }
//!
//! #[ultrafast::component(provides(dyn WebSocketMessageBrokerConfigurer))]
//! pub struct StompConfig;
//! impl WebSocketMessageBrokerConfigurer for StompConfig {
//!     fn register_stomp_endpoints(&self, r: &mut StompEndpointRegistry) { r.add_endpoint(&["/stomp"]); }
//!     fn configure_message_broker(&self, r: &mut MessageBrokerRegistry) {
//!         r.enable_simple_broker(&["/topic"]);
//!         r.set_application_destination_prefixes(&["/app"]);
//!     }
//! }
//! ```
#![warn(missing_docs)]

pub mod config;
pub mod handler;
pub mod handshake;
pub mod message;
pub mod server;
pub mod stomp;

use std::sync::Arc;

use ultrafast_context::{
    ApplicationContext, BeanDefinition, InitializerRegistration, LifecycleRegistration,
    StandardEnvironment,
};
use ultrafast_messaging::SimpMessagingTemplate;

pub use config::{
    BROKER_MESSAGING_TEMPLATE_BEAN_NAME, MESSAGE_BROKER_BEAN_NAME, MessageBrokerRegistry,
    SimpleBrokerRegistration, StompEndpointRegistration, StompEndpointRegistry, WebSocketEndpoint,
    WebSocketMessageBroker, WebSocketMessageBrokerConfigurer,
};
pub use handler::{
    BoxError, ExceptionWebSocketHandlerDecorator, WebSocketHandler, WebSocketSession,
};
pub use handshake::{
    DefaultHandshakeHandler, HandshakeInterceptor, HandshakeInterceptorChain,
    OriginHandshakeInterceptor, RequestUpgradeStrategy, ServerHttpRequest, ServerHttpResponse,
    Upgrade, is_same_origin,
};
pub use message::{
    BinaryMessage, CloseStatus, TextMessage, WebSocketExtension, WebSocketHttpHeaders,
    WebSocketMessage,
};
pub use server::{EndpointMapping, TungsteniteSession, WebSocketDispatcher, WebSocketServer};
pub use stomp::{
    SessionEventKind, StompSessionEvent, StompSubProtocolHandler, SubProtocolHandler,
    SubProtocolWebSocketHandler,
};
pub use ultrafast_messaging_macros::websocket;

/// Support items for `#[websocket]` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use std::sync::Arc;
    pub use ultrafast_context;
    pub use ultrafast_macros::component;
}

/// Bean name of the server (the same as webmvc's, which it replaces).
pub const WEB_SERVER_BEAN_NAME: &str = "webServer";

fn server_enabled(env: &StandardEnvironment) -> bool {
    let off = |k: &str, v: &str| {
        env.get_property(k)
            .ok()
            .flatten()
            .is_some_and(|x| x.trim().eq_ignore_ascii_case(v))
    };
    !(off("spring.main.web-application-type", "none") || off("ultrafast.web.enabled", "false"))
}

fn install(
    b: &mut ultrafast_context::ApplicationContextBuilder,
) -> Result<(), ultrafast_context::ContextError> {
    let server = server_enabled(&b.get_environment());
    let mut broker = BeanDefinition::builder::<WebSocketMessageBroker>(MESSAGE_BROKER_BEAN_NAME)
        .factory(|bf| {
            let ctx = bf.inject::<ApplicationContext>(None, None)?;
            let configurers = bf.inject_all::<dyn WebSocketMessageBrokerConfigurer>(None)?;
            WebSocketMessageBroker::new(ctx, configurers)
                .map(Arc::new)
                .map_err(|e| ultrafast_context::beans::BeansError::IllegalState(e.to_string()))
        })
        .stereotype("websocket_message_broker")
        .build();
    LifecycleRegistration::smart::<WebSocketMessageBroker>().attach(&mut broker);
    let template =
        BeanDefinition::builder::<SimpMessagingTemplate>(BROKER_MESSAGING_TEMPLATE_BEAN_NAME)
            .factory(|bf| {
                let broker = bf.inject::<WebSocketMessageBroker>(None, None)?;
                Ok(broker.template.clone())
            })
            .build();
    let taken = std::mem::take(b);
    *b = taken
        .register_definition(broker)
        .register_definition(template)
        .bean_factory_post_processor(Arc::new(WebSocketPostProcessor { server }));
    Ok(())
}

/// Keeps this crate inert unless used: without a `WebSocketMessageBrokerConfigurer` the
/// broker and template definitions are removed; with a `#[websocket]` handler or a STOMP
/// endpoint, webmvc's `webServer` definition is replaced by a [`WebSocketServer`] that
/// serves both on the same port.
struct WebSocketPostProcessor {
    server: bool,
}

impl ultrafast_context::beans::BeanFactoryPostProcessor for WebSocketPostProcessor {
    fn post_process_bean_factory(
        &self,
        bf: &ultrafast_context::beans::DefaultListableBeanFactory,
    ) -> Result<(), ultrafast_context::beans::BeansError> {
        let stomp = !bf
            .get_bean_names_for_type::<dyn WebSocketMessageBrokerConfigurer>()
            .is_empty();
        if !stomp {
            for n in [
                MESSAGE_BROKER_BEAN_NAME,
                BROKER_MESSAGING_TEMPLATE_BEAN_NAME,
            ] {
                if bf.contains_bean_definition(n) {
                    bf.remove_bean_definition(n)?;
                }
            }
        }
        let handlers = !bf
            .get_bean_names_for_type::<dyn WebSocketEndpoint>()
            .is_empty();
        if self.server && (stomp || handlers) {
            if bf.contains_bean_definition(WEB_SERVER_BEAN_NAME) {
                bf.remove_bean_definition(WEB_SERVER_BEAN_NAME)?;
            }
            let mut def = BeanDefinition::builder::<WebSocketServer>(WEB_SERVER_BEAN_NAME)
                .factory(|bf| {
                    let ctx = bf.inject::<ApplicationContext>(None, None)?;
                    let env = bf.inject::<StandardEnvironment>(None, None)?;
                    Ok(Arc::new(WebSocketServer::new(ctx, env)))
                })
                .stereotype("web_server")
                .build();
            LifecycleRegistration::smart::<WebSocketServer>().attach(&mut def);
            bf.register_bean_definition(def)?;
        }
        Ok(())
    }
}

ultrafast_context::__private::inventory::submit! {
    InitializerRegistration { order: 110, name: "ultrafast-websocket", init: install }
}
