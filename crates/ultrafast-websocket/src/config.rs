//! Configuration. Spring: `@EnableWebSocket` + `WebSocketConfigurer` (here: `#[websocket]`
//! handler beans) and `@EnableWebSocketMessageBroker` + `WebSocketMessageBrokerConfigurer`
//! (`StompEndpointRegistry`, `MessageBrokerRegistry`) with the infrastructure of
//! `AbstractMessageBrokerConfiguration`.

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use ultrafast_context::core::BoxError;
use ultrafast_context::{ApplicationContext, Lifecycle, SmartLifecycle};
use ultrafast_messaging::broker::TaskScheduler;
use ultrafast_messaging::{
    AntPathMatcher, CompositeMessageConverter, ExecutorSubscribableChannel, Message,
    MessageChannel, MessageController, MessageHandler, MessagingException,
    SimpAnnotationMethodMessageHandler, SimpMessagingTemplate, SimpleBrokerMessageHandler,
    SubscribableChannel, ThreadTaskScheduler,
};

use crate::handler::WebSocketHandler;
use crate::handshake::HandshakeInterceptor;
use crate::stomp::{StompSessionEvent, StompSubProtocolHandler, SubProtocolWebSocketHandler};

/// A `#[websocket("/path")]` handler bean. Spring: a `WebSocketHandler` registered through
/// `WebSocketConfigurer#registerWebSocketHandlers` (`registry.addHandler(handler, "/path")`).
pub trait WebSocketEndpoint: Send + Sync {
    /// The URL paths (Ant-style patterns) the handler is mapped to.
    fn paths(&self) -> Vec<String>;
    /// Spring: `setAllowedOrigins` on the registration (empty: same origin only).
    fn allowed_origins(&self) -> Vec<String> {
        Vec::new()
    }
    /// Spring: `setAllowedOriginPatterns` on the registration.
    fn allowed_origin_patterns(&self) -> Vec<String> {
        Vec::new()
    }
    /// The handler itself.
    fn handler(self: Arc<Self>) -> Arc<dyn WebSocketHandler>;
}

/// Spring: `org.springframework.web.socket.config.annotation.WebSocketMessageBrokerConfigurer`.
/// A bean providing it turns on STOMP messaging (Spring: `@EnableWebSocketMessageBroker`).
pub trait WebSocketMessageBrokerConfigurer: Send + Sync {
    /// Spring: `registerStompEndpoints`.
    fn register_stomp_endpoints(&self, registry: &mut StompEndpointRegistry);
    /// Spring: `configureMessageBroker`.
    fn configure_message_broker(&self, _registry: &mut MessageBrokerRegistry) {}
    /// Spring: `configureClientInboundChannel` (add interceptors).
    fn configure_client_inbound_channel(&self, _channel: &ExecutorSubscribableChannel) {}
    /// Spring: `configureClientOutboundChannel`.
    fn configure_client_outbound_channel(&self, _channel: &ExecutorSubscribableChannel) {}
}

/// One STOMP endpoint. Spring: `StompWebSocketEndpointRegistration`.
#[derive(Clone, Default)]
pub struct StompEndpointRegistration {
    pub(crate) paths: Vec<String>,
    pub(crate) allowed_origins: Vec<String>,
    pub(crate) allowed_origin_patterns: Vec<String>,
    pub(crate) interceptors: Vec<Arc<dyn HandshakeInterceptor>>,
}

impl StompEndpointRegistration {
    /// Spring: `setAllowedOrigins`.
    pub fn set_allowed_origins(&mut self, origins: &[&str]) -> &mut Self {
        self.allowed_origins = origins.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `setAllowedOriginPatterns`.
    pub fn set_allowed_origin_patterns(&mut self, patterns: &[&str]) -> &mut Self {
        self.allowed_origin_patterns = patterns.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `addInterceptors`.
    pub fn add_interceptors(&mut self, i: Arc<dyn HandshakeInterceptor>) -> &mut Self {
        self.interceptors.push(i);
        self
    }
    /// The paths of this endpoint.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }
}

/// Spring: `org.springframework.web.socket.config.annotation.StompEndpointRegistry`.
#[derive(Default)]
pub struct StompEndpointRegistry {
    pub(crate) endpoints: Vec<StompEndpointRegistration>,
    pub(crate) message_size_limit: Option<usize>,
}

impl StompEndpointRegistry {
    /// Spring: `addEndpoint(paths...)`.
    pub fn add_endpoint(&mut self, paths: &[&str]) -> &mut StompEndpointRegistration {
        self.endpoints.push(StompEndpointRegistration {
            paths: paths.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        });
        self.endpoints.last_mut().expect("just pushed")
    }
    /// Spring: `WebSocketTransportRegistration#setMessageSizeLimit`.
    pub fn set_message_size_limit(&mut self, limit: usize) -> &mut Self {
        self.message_size_limit = Some(limit);
        self
    }
}

/// Spring: `org.springframework.messaging.simp.config.SimpleBrokerRegistration`.
#[derive(Clone, Default)]
pub struct SimpleBrokerRegistration {
    pub(crate) prefixes: Vec<String>,
    pub(crate) heartbeat: Option<[i64; 2]>,
    pub(crate) scheduler: Option<Arc<dyn TaskScheduler>>,
    pub(crate) selector_header: Option<Option<String>>,
}

impl SimpleBrokerRegistration {
    /// Spring: `setHeartbeatValue` (needs a task scheduler; a [`ThreadTaskScheduler`] is used
    /// when none is set).
    pub fn set_heartbeat_value(&mut self, heartbeat: [i64; 2]) -> &mut Self {
        self.heartbeat = Some(heartbeat);
        self
    }
    /// Spring: `setTaskScheduler`.
    pub fn set_task_scheduler(&mut self, scheduler: Arc<dyn TaskScheduler>) -> &mut Self {
        self.scheduler = Some(scheduler);
        self
    }
    /// Spring: `setSelectorHeaderName` (`None` turns selectors off).
    pub fn set_selector_header_name(&mut self, name: Option<&str>) -> &mut Self {
        self.selector_header = Some(name.map(str::to_string));
        self
    }
}

/// Spring: `org.springframework.messaging.simp.config.MessageBrokerRegistry`.
#[derive(Default)]
pub struct MessageBrokerRegistry {
    pub(crate) simple_broker: Option<SimpleBrokerRegistration>,
    pub(crate) application_prefixes: Vec<String>,
    pub(crate) user_destination_prefix: Option<String>,
}

impl MessageBrokerRegistry {
    /// Spring: `enableSimpleBroker(prefixes...)`.
    pub fn enable_simple_broker(&mut self, prefixes: &[&str]) -> &mut SimpleBrokerRegistration {
        self.simple_broker = Some(SimpleBrokerRegistration {
            prefixes: prefixes.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        });
        self.simple_broker.as_mut().expect("just set")
    }
    /// Spring: `setApplicationDestinationPrefixes`.
    pub fn set_application_destination_prefixes(&mut self, prefixes: &[&str]) -> &mut Self {
        self.application_prefixes = prefixes.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `setUserDestinationPrefix`.
    pub fn set_user_destination_prefix(&mut self, prefix: &str) -> &mut Self {
        self.user_destination_prefix = Some(prefix.to_string());
        self
    }
}

/// Bean name of [`WebSocketMessageBroker`].
pub const MESSAGE_BROKER_BEAN_NAME: &str = "webSocketMessageBroker";
/// Bean name of the broker [`SimpMessagingTemplate`] (Spring: `brokerMessagingTemplate`).
pub const BROKER_MESSAGING_TEMPLATE_BEAN_NAME: &str = "brokerMessagingTemplate";

/// The STOMP infrastructure of one application context. Spring: the beans of
/// `AbstractMessageBrokerConfiguration` (`clientInboundChannel`, `clientOutboundChannel`,
/// `brokerChannel`, `simpleBrokerMessageHandler`, `simpAnnotationMethodMessageHandler`,
/// `brokerMessagingTemplate`) and `subProtocolWebSocketHandler`.
///
/// Flow: client frame -> [`StompSubProtocolHandler`] -> `clientInboundChannel` -> the
/// `#[message_mapping]` handler (`/app/**`) and the simple broker (`/topic/**`). Replies and
/// [`SimpMessagingTemplate`] sends go through `brokerChannel` to the broker, which sends
/// MESSAGE frames to `clientOutboundChannel` -> [`SubProtocolWebSocketHandler`] -> session.
pub struct WebSocketMessageBroker {
    ctx: Arc<ApplicationContext>,
    /// Spring: `clientInboundChannel`.
    pub client_inbound: ExecutorSubscribableChannel,
    /// Spring: `clientOutboundChannel`.
    pub client_outbound: ExecutorSubscribableChannel,
    /// Spring: `brokerChannel`.
    pub broker_channel: ExecutorSubscribableChannel,
    /// Spring: `simpleBrokerMessageHandler` (absent when no simple broker is enabled).
    pub broker: Option<SimpleBrokerMessageHandler>,
    /// Spring: `brokerMessagingTemplate`.
    pub template: Arc<SimpMessagingTemplate>,
    /// Spring: `subProtocolWebSocketHandler`.
    pub sub_protocol_handler: Arc<SubProtocolWebSocketHandler>,
    /// The STOMP endpoints.
    pub endpoints: Vec<StompEndpointRegistration>,
    application_prefixes: Vec<String>,
    annotation_handler: Mutex<Option<Arc<dyn MessageHandler>>>,
    running: std::sync::atomic::AtomicBool,
}

impl WebSocketMessageBroker {
    /// Builds the infrastructure from the configurers.
    pub fn new(
        ctx: Arc<ApplicationContext>,
        configurers: Vec<Arc<dyn WebSocketMessageBrokerConfigurer>>,
    ) -> Result<Self, BoxError> {
        let mut endpoints = StompEndpointRegistry::default();
        let mut brokers = MessageBrokerRegistry::default();
        let client_inbound = ExecutorSubscribableChannel::named("clientInboundChannel");
        let client_outbound = ExecutorSubscribableChannel::named("clientOutboundChannel");
        let broker_channel = ExecutorSubscribableChannel::named("brokerChannel");
        for c in &configurers {
            c.register_stomp_endpoints(&mut endpoints);
            c.configure_message_broker(&mut brokers);
            c.configure_client_inbound_channel(&client_inbound);
            c.configure_client_outbound_channel(&client_outbound);
        }
        // Spring: `MessageBrokerRegistry#getSimpleBroker` falls back to a simple broker when
        // no broker was configured at all.
        let simple = brokers
            .simple_broker
            .clone()
            .unwrap_or_else(SimpleBrokerRegistration::default);
        let outbound: Arc<dyn MessageChannel> = Arc::new(client_outbound.clone());
        let broker = SimpleBrokerMessageHandler::new(outbound.clone(), simple.prefixes.clone());
        if let Some(p) = &brokers.user_destination_prefix {
            broker.set_user_destination_prefix(Some(p));
        }
        if let Some(sel) = &simple.selector_header {
            let registry = ultrafast_messaging::DefaultSubscriptionRegistry::new();
            registry.set_selector_header_name(sel.as_deref());
            broker.set_subscription_registry(Arc::new(registry));
        }
        if simple.heartbeat.is_some() || simple.scheduler.is_some() {
            let scheduler = simple
                .scheduler
                .clone()
                .unwrap_or_else(|| Arc::new(ThreadTaskScheduler));
            broker.set_task_scheduler(Some(scheduler));
            if let Some(hb) = simple.heartbeat {
                broker.set_heartbeat_value(Some(hb))?;
            }
        }
        let broker_handler: Arc<dyn MessageHandler> = Arc::new(broker.clone());
        client_inbound.subscribe(broker_handler.clone());
        broker_channel.subscribe(broker_handler);

        let template = Arc::new(SimpMessagingTemplate::new(Arc::new(broker_channel.clone())));
        if let Some(p) = &brokers.user_destination_prefix {
            template.set_user_destination_prefix(p);
        }
        let inbound: Arc<dyn MessageChannel> = Arc::new(client_inbound.clone());
        let sub_protocol_handler = Arc::new(SubProtocolWebSocketHandler::new(inbound));
        let mut stomp = StompSubProtocolHandler::new();
        if let Some(limit) = endpoints.message_size_limit {
            stomp.set_message_size_limit(limit);
        }
        let publisher_ctx = ctx.clone();
        stomp.set_event_publisher(Some(Arc::new(move |e: StompSessionEvent| {
            if let Err(err) = publisher_ctx.publish_event(e) {
                eprintln!("ultrafast-websocket: session event listener failed: {err}");
            }
        })));
        sub_protocol_handler.add_protocol_handler(Arc::new(stomp))?;
        client_outbound.subscribe(sub_protocol_handler.clone());
        let application_prefixes = if brokers.application_prefixes.is_empty() {
            Vec::new()
        } else {
            brokers
                .application_prefixes
                .iter()
                .map(|p| {
                    if p.ends_with('/') {
                        p.clone()
                    } else {
                        format!("{p}/")
                    }
                })
                .collect()
        };
        Ok(WebSocketMessageBroker {
            ctx,
            client_inbound,
            client_outbound,
            broker_channel,
            broker: Some(broker),
            template,
            sub_protocol_handler,
            endpoints: endpoints.endpoints,
            application_prefixes,
            annotation_handler: Mutex::new(None),
            running: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// The application destination prefixes (`/app/`).
    pub fn application_prefixes(&self) -> &[String] {
        &self.application_prefixes
    }
}

/// Forwards to the annotation handler built at start (so controllers that inject the
/// template do not form a creation cycle with this bean).
struct LateHandler(Arc<dyn MessageHandler>);

impl MessageHandler for LateHandler {
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        self.0.handle_message(message)
    }
}

impl Lifecycle for WebSocketMessageBroker {
    fn start(&self) -> Result<(), BoxError> {
        use std::sync::atomic::Ordering;
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let controllers: Vec<Arc<dyn MessageController>> = self
            .ctx
            .get_beans_of_type::<dyn MessageController>()?
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        let handler = SimpAnnotationMethodMessageHandler::new(
            self.application_prefixes.clone(),
            controllers,
            Arc::new(CompositeMessageConverter::defaults()),
            self.template.clone(),
            Arc::new(self.client_outbound.clone()),
            Arc::new(AntPathMatcher::new()),
        );
        let handler: Arc<dyn MessageHandler> = Arc::new(LateHandler(Arc::new(handler)));
        self.client_inbound.subscribe(handler.clone());
        *self
            .annotation_handler
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(handler);
        if let Some(b) = &self.broker {
            b.start()?;
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), BoxError> {
        use std::sync::atomic::Ordering;
        if !self.running.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        self.sub_protocol_handler.close_all();
        if let Some(b) = &self.broker {
            b.stop();
        }
        if let Some(h) = self
            .annotation_handler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            self.client_inbound.unsubscribe(&h);
        }
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.running.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl SmartLifecycle for WebSocketMessageBroker {
    fn get_phase(&self) -> i32 {
        // Before the web server starts accepting connections, stopped after it.
        i32::MAX - 2048
    }
}
