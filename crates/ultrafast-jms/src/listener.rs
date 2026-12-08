//! Message listener containers. Spring: `org.springframework.jms.listener`
//! (`DefaultMessageListenerContainer`, `AbstractMessageListenerContainer`) and
//! `org.springframework.jms.listener.adapter.MessagingMessageListenerAdapter`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use ultrafast_messaging::handler::{HandlerInvoker, InvocationContext};
use ultrafast_messaging::{
    CompositeMessageConverter, HeaderValue, Message, MessageConverter, MessageHeaders,
};

use crate::broker::{Broker, Delivery};
use crate::converter::{JmsMessageConverter, MessagingMessageConverter};
use crate::error::JmsError;
use crate::message::{Destination, JmsMessage};

/// Spring: `jakarta.jms.MessageListener`.
#[async_trait]
pub trait MessageListener: Send + Sync {
    /// Spring: `onMessage`. An error is handed to the [`ErrorHandler`].
    async fn on_message(&self, message: JmsMessage) -> Result<(), JmsError>;
}

/// Spring: `org.springframework.util.ErrorHandler` of a listener container.
pub trait ErrorHandler: Send + Sync {
    /// Spring: `handleError`.
    fn handle_error(&self, error: &JmsError);
}

/// The default [`ErrorHandler`]: logs to stderr (Spring: `LoggingErrorHandler`).
#[derive(Clone, Copy, Debug, Default)]
pub struct LoggingErrorHandler;

impl ErrorHandler for LoggingErrorHandler {
    fn handle_error(&self, error: &JmsError) {
        eprintln!("ultrafast-jms: execution of JMS message listener failed: {error}");
    }
}

/// Spring: `Session.AUTO_ACKNOWLEDGE` / `CLIENT_ACKNOWLEDGE` / `DUPS_OK_ACKNOWLEDGE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AckMode {
    /// Acknowledged on receipt, before the listener runs; a failing listener loses the message.
    #[default]
    Auto,
    /// Acknowledged after the listener returned `Ok`; a failing listener has the message
    /// redelivered (`JMSRedelivered` set).
    Client,
    /// Like `Client`; Spring allows duplicates here, and so does redelivery after a failure.
    DupsOk,
}

impl AckMode {
    /// Parses `auto`, `client`, `dups_ok` (also `dups-ok`, `AUTO_ACKNOWLEDGE`, ...).
    pub fn parse(s: &str) -> Result<Self, JmsError> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "auto" | "auto_acknowledge" => Ok(AckMode::Auto),
            "client" | "client_acknowledge" => Ok(AckMode::Client),
            "dups_ok" | "dups_ok_acknowledge" => Ok(AckMode::DupsOk),
            other => Err(JmsError::IllegalArgument(format!(
                "Only values 'auto', 'client' and 'dups_ok' are supported: '{other}'"
            ))),
        }
    }
}

/// Spring: `setConcurrency("3")` or `setConcurrency("1-4")`.
pub fn parse_concurrency(s: &str) -> Result<(usize, usize), JmsError> {
    let bad = || {
        JmsError::IllegalArgument(format!(
            "Invalid concurrency value [{s}]: should be a single value or lower-upper bounds"
        ))
    };
    let parse = |p: &str| p.trim().parse::<usize>().map_err(|_| bad());
    let (lo, hi) = match s.split_once('-') {
        Some((a, b)) => (parse(a)?, parse(b)?),
        None => {
            let v = parse(s)?;
            (v, v)
        }
    };
    if lo == 0 || hi < lo {
        return Err(bad());
    }
    Ok((lo, hi))
}

struct Shared {
    running: AtomicBool,
    active: AtomicUsize,
    notify: Notify,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

#[derive(Clone)]
struct ConsumerCtx {
    broker: Arc<dyn Broker>,
    destination: Destination,
    selector: Option<String>,
    listener: Arc<dyn MessageListener>,
    error_handler: Arc<dyn ErrorHandler>,
    ack_mode: AckMode,
    min: usize,
    max: usize,
    receive_timeout: Duration,
    recovery_interval: Duration,
    shared: Arc<Shared>,
}

/// Spring: `DefaultMessageListenerContainer`. Consumer tasks poll the destination; with a
/// range (`1-4`) another consumer starts when a consumer receives a message and idle ones
/// retire again.
pub struct ListenerContainer {
    ctx: ConsumerCtx,
}

impl ListenerContainer {
    /// A container for one destination, one consumer, auto acknowledge.
    pub fn new(
        broker: Arc<dyn Broker>,
        destination: Destination,
        listener: Arc<dyn MessageListener>,
    ) -> Self {
        ListenerContainer {
            ctx: ConsumerCtx {
                broker,
                destination,
                selector: None,
                listener,
                error_handler: Arc::new(LoggingErrorHandler),
                ack_mode: AckMode::Auto,
                min: 1,
                max: 1,
                receive_timeout: Duration::from_millis(200),
                recovery_interval: Duration::from_millis(500),
                shared: Arc::new(Shared {
                    running: AtomicBool::new(false),
                    active: AtomicUsize::new(0),
                    notify: Notify::new(),
                    tasks: Mutex::new(Vec::new()),
                }),
            },
        }
    }

    /// Spring: `setMessageSelector`.
    pub fn set_message_selector(&mut self, s: &str) {
        self.ctx.selector = Some(s.to_string());
    }
    /// Spring: `setErrorHandler`.
    pub fn set_error_handler(&mut self, h: Arc<dyn ErrorHandler>) {
        self.ctx.error_handler = h;
    }
    /// Spring: `setSessionAcknowledgeMode`.
    pub fn set_ack_mode(&mut self, m: AckMode) {
        self.ctx.ack_mode = m;
    }
    /// Spring: `setConcurrency("lo-hi")`.
    pub fn set_concurrency(&mut self, s: &str) -> Result<(), JmsError> {
        (self.ctx.min, self.ctx.max) = parse_concurrency(s)?;
        Ok(())
    }
    /// Spring: `setConcurrentConsumers` and `setMaxConcurrentConsumers`.
    pub fn set_consumers(&mut self, min: usize, max: usize) -> Result<(), JmsError> {
        if min == 0 || max < min {
            return Err(JmsError::IllegalArgument(
                "'concurrentConsumers' must be at least 1 and not above the maximum".into(),
            ));
        }
        (self.ctx.min, self.ctx.max) = (min, max);
        Ok(())
    }
    /// Spring: `setReceiveTimeout`.
    pub fn set_receive_timeout(&mut self, t: Duration) {
        self.ctx.receive_timeout = t;
    }
    /// Spring: `setRecoveryInterval`.
    pub fn set_recovery_interval(&mut self, t: Duration) {
        self.ctx.recovery_interval = t;
    }

    /// Spring: `isRunning`.
    pub fn is_running(&self) -> bool {
        self.ctx.shared.running.load(Ordering::SeqCst)
    }
    /// Spring: `getActiveConsumerCount`.
    pub fn active_consumer_count(&self) -> usize {
        self.ctx.shared.active.load(Ordering::SeqCst)
    }
    /// The destination this container listens on.
    pub fn destination(&self) -> &Destination {
        &self.ctx.destination
    }

    /// Spring: `start()`. Consumers run on the current tokio runtime; starting twice is a
    /// no-op.
    pub fn start(&self) {
        if self.ctx.shared.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let handle = Handle::current();
        for _ in 0..self.ctx.min {
            self.ctx.shared.active.fetch_add(1, Ordering::SeqCst);
            spawn_consumer(self.ctx.clone(), &handle);
        }
    }

    /// Spring: `stop()`: waits for consumers to finish the message they work on. The
    /// container can be started again.
    pub async fn stop(&self) {
        let shared = &self.ctx.shared;
        shared.running.store(false, Ordering::SeqCst);
        shared.notify.notify_waiters();
        loop {
            let next = shared.tasks.lock().unwrap_or_else(|e| e.into_inner()).pop();
            match next {
                Some(jh) => {
                    let _ = jh.await;
                }
                None => break,
            }
        }
    }

    /// Spring: `stop(Runnable callback)`. The callback runs even when the container was not
    /// running.
    pub async fn stop_with_callback(&self, callback: impl FnOnce()) {
        self.stop().await;
        callback();
    }
}

fn spawn_consumer(c: ConsumerCtx, handle: &Handle) {
    let shared = c.shared.clone();
    let jh = handle.spawn(consume(c, handle.clone()));
    shared
        .tasks
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(jh);
}

async fn consume(c: ConsumerCtx, handle: Handle) {
    while c.shared.running.load(Ordering::SeqCst) {
        let got = c
            .broker
            .receive(&c.destination, c.selector.as_deref(), c.receive_timeout)
            .await;
        match got {
            Err(e) => {
                c.error_handler.handle_error(&e);
                let _ = tokio::time::timeout(c.recovery_interval, c.shared.notify.notified()).await;
            }
            Ok(None) => {
                let active = c.shared.active.load(Ordering::SeqCst);
                if active > c.min
                    && c.shared
                        .active
                        .compare_exchange(active, active - 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    return;
                }
            }
            Ok(Some(d)) => {
                scale_up(&c, &handle);
                dispatch(&c, d).await;
            }
        }
    }
    c.shared.active.fetch_sub(1, Ordering::SeqCst);
}

fn scale_up(c: &ConsumerCtx, handle: &Handle) {
    loop {
        let active = c.shared.active.load(Ordering::SeqCst);
        if active >= c.max || !c.shared.running.load(Ordering::SeqCst) {
            return;
        }
        if c.shared
            .active
            .compare_exchange(active, active + 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            spawn_consumer(c.clone(), handle);
            return;
        }
    }
}

async fn dispatch(c: &ConsumerCtx, d: Delivery) {
    if c.ack_mode == AckMode::Auto
        && let Err(e) = c.broker.ack(&d).await
    {
        c.error_handler.handle_error(&e);
    }
    let result = c.listener.on_message(d.message.clone()).await;
    match (result, c.ack_mode) {
        (Ok(()), AckMode::Auto) => {}
        (Ok(()), _) => {
            if let Err(e) = c.broker.ack(&d).await {
                c.error_handler.handle_error(&e);
            }
        }
        (Err(e), mode) => {
            c.error_handler.handle_error(&e);
            if mode != AckMode::Auto {
                if let Err(e) = c.broker.nack(&d, true).await {
                    c.error_handler.handle_error(&e);
                }
                // do not spin on a poison message
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

/// One `@JmsListener` method. Spring: `JmsListenerEndpoint` /
/// `MethodJmsListenerEndpoint`. Built by `#[jms_listeners]`.
#[derive(Clone)]
pub struct JmsListenerEndpoint {
    /// The endpoint id (`@JmsListener(id)`), by default `Type::method`.
    pub id: String,
    /// `Type::method`.
    pub method: &'static str,
    /// The destination; `${...}` placeholders are resolved against the Environment.
    pub destination: String,
    /// `concurrency`: `"3"` or `"1-4"`.
    pub concurrency: Option<String>,
    /// `ack`: `auto`, `client` or `dups_ok`.
    pub ack: Option<String>,
    /// A message selector.
    pub selector: Option<String>,
    /// Invokes the method.
    pub invoke: HandlerInvoker,
}

/// A bean with `#[jms_listener]` methods. Implemented by `#[jms_listeners]`; also the marker
/// that switches the listener infrastructure on.
pub trait JmsListenerBean: Send + Sync {
    /// The endpoints of this bean.
    fn jms_listener_endpoints(self: Arc<Self>) -> Vec<JmsListenerEndpoint>;
}

/// Spring: `MessagingMessageListenerAdapter`: converts the JMS message, invokes the handler
/// method and sends a non-empty result to `JMSReplyTo`.
pub struct MessagingListenerAdapter {
    broker: Arc<dyn Broker>,
    invoke: HandlerInvoker,
    jms_converter: Arc<dyn JmsMessageConverter>,
    payload_converter: Arc<dyn MessageConverter>,
    default_reply: Option<Destination>,
}

impl MessagingListenerAdapter {
    /// An adapter with JSON/string/bytes payload conversion.
    pub fn new(broker: Arc<dyn Broker>, invoke: HandlerInvoker) -> Self {
        MessagingListenerAdapter {
            broker,
            invoke,
            jms_converter: Arc::new(MessagingMessageConverter::default()),
            payload_converter: Arc::new(CompositeMessageConverter::defaults()),
            default_reply: None,
        }
    }
    /// Spring: `setDefaultResponseDestination`.
    pub fn set_default_response_destination(&mut self, d: Destination) {
        self.default_reply = Some(d);
    }
    /// Spring: `setMessageConverter`.
    pub fn set_message_converter(&mut self, c: Arc<dyn MessageConverter>) {
        self.payload_converter = c;
    }
}

#[async_trait]
impl MessageListener for MessagingListenerAdapter {
    async fn on_message(&self, message: JmsMessage) -> Result<(), JmsError> {
        let msg: Message<Bytes> = self.jms_converter.from_message(&message)?;
        let ctx = InvocationContext {
            message: msg,
            destination_variables: Default::default(),
            converter: self.payload_converter.clone(),
        };
        let reply = (self.invoke)(ctx).await?;
        let Some(reply) = reply else { return Ok(()) };
        let target = message
            .reply_to
            .clone()
            .or_else(|| self.default_reply.clone());
        let Some(target) = target else {
            return Err(JmsError::Jms(
                "Cannot determine a response destination: no JMSReplyTo and no default".into(),
            ));
        };
        let correlation = message
            .correlation_id
            .clone()
            .or(message.message_id.clone());
        let mut headers = Vec::new();
        if let Some(c) = &correlation {
            headers.push((
                crate::headers::JmsHeaders::CORRELATION_ID.to_string(),
                HeaderValue::Str(c.clone()),
            ));
        }
        let h = MessageHeaders::new(headers);
        let out = self
            .payload_converter
            .to_message(&reply.payload(), Some(&h))?
            .ok_or_else(|| JmsError::MessageConversion("Unable to convert the reply".into()))?;
        let mut jms = self.jms_converter.to_message(&out)?;
        jms.message_id = Some(format!("ID:{}", uuid::Uuid::new_v4()));
        jms.timestamp = crate::broker::now_millis();
        jms.correlation_id = correlation;
        self.broker.send(&target, &jms).await
    }
}
