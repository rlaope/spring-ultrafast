//! Message channels. Spring: `MessageChannel`, `SubscribableChannel`, `MessageHandler`,
//! `ChannelInterceptor`, `ExecutorChannelInterceptor`, `ExecutorSubscribableChannel`.

use std::sync::{Arc, RwLock};

use bytes::Bytes;

use crate::error::MessagingException;
use crate::message::Message;

/// Spring: `org.springframework.messaging.MessageHandler`.
pub trait MessageHandler: Send + Sync {
    /// Spring: `handleMessage`.
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException>;
}

impl<F> MessageHandler for F
where
    F: Fn(Message<Bytes>) -> Result<(), MessagingException> + Send + Sync,
{
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        self(message)
    }
}

/// Spring: `org.springframework.messaging.MessageChannel`.
pub trait MessageChannel: Send + Sync {
    /// Spring: `send(message)`: `Ok(false)` when the message was not sent (an interceptor
    /// dropped it).
    fn send(&self, message: Message<Bytes>) -> Result<bool, MessagingException>;

    /// Spring: `send(message, timeout)`. Channels in this crate never block, so the timeout
    /// is ignored by default.
    fn send_with_timeout(
        &self,
        message: Message<Bytes>,
        _timeout_ms: i64,
    ) -> Result<bool, MessagingException> {
        self.send(message)
    }

    /// Whether an [`ImmutableMessageChannelInterceptor`] is configured, so producers may
    /// leave headers mutable until it seals them (Spring: `StompSubProtocolHandler`'s
    /// `detectImmutableMessageInterceptor`).
    fn has_immutable_message_interceptor(&self) -> bool {
        false
    }
}

/// Spring: `org.springframework.messaging.support.ImmutableMessageChannelInterceptor`: makes
/// the message headers immutable in `preSend`, so code before it (earlier interceptors) may
/// still modify them.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImmutableMessageChannelInterceptor;

impl ChannelInterceptor for ImmutableMessageChannelInterceptor {
    fn pre_send(
        &self,
        message: Message<Bytes>,
        _channel: &dyn MessageChannel,
    ) -> Option<Message<Bytes>> {
        if let Some(a) = crate::accessor::MessageHeaderAccessor::get_accessor(message.get_headers())
        {
            if a.is_mutable() {
                a.set_immutable();
            }
        }
        Some(message)
    }

    fn is_immutable_message_interceptor(&self) -> bool {
        true
    }
}

/// Spring: `org.springframework.messaging.SubscribableChannel`.
pub trait SubscribableChannel: MessageChannel {
    /// Spring: `subscribe`: `false` when the handler is already subscribed.
    fn subscribe(&self, handler: Arc<dyn MessageHandler>) -> bool;
    /// Spring: `unsubscribe`: `false` when it was not subscribed.
    fn unsubscribe(&self, handler: &Arc<dyn MessageHandler>) -> bool;
}

/// Spring: `org.springframework.messaging.support.ChannelInterceptor` (send side) and
/// `ExecutorChannelInterceptor` (handle side). Every method has a pass-through default.
pub trait ChannelInterceptor: Send + Sync {
    /// Spring: `preSend`: `None` stops the send (it then returns `false`).
    fn pre_send(
        &self,
        message: Message<Bytes>,
        _channel: &dyn MessageChannel,
    ) -> Option<Message<Bytes>> {
        Some(message)
    }
    /// Spring: `postSend`.
    fn post_send(&self, _message: &Message<Bytes>, _channel: &dyn MessageChannel, _sent: bool) {}
    /// Spring: `afterSendCompletion`.
    fn after_send_completion(
        &self,
        _message: &Message<Bytes>,
        _channel: &dyn MessageChannel,
        _sent: bool,
        _ex: Option<&MessagingException>,
    ) {
    }
    /// Spring: `ExecutorChannelInterceptor#beforeHandle`: `None` skips the handler.
    fn before_handle(
        &self,
        message: Message<Bytes>,
        _channel: &dyn MessageChannel,
        _handler: &Arc<dyn MessageHandler>,
    ) -> Option<Message<Bytes>> {
        Some(message)
    }
    /// Spring: `ExecutorChannelInterceptor#afterMessageHandled`.
    fn after_message_handled(
        &self,
        _message: &Message<Bytes>,
        _channel: &dyn MessageChannel,
        _handler: &Arc<dyn MessageHandler>,
        _ex: Option<&MessagingException>,
    ) {
    }
    /// `true` only for [`ImmutableMessageChannelInterceptor`] (Spring: an `instanceof` check).
    fn is_immutable_message_interceptor(&self) -> bool {
        false
    }
}

/// A task. Spring: `Runnable`.
pub type Task = Box<dyn FnOnce() + Send>;

/// Spring: `org.springframework.core.task.TaskExecutor`.
pub trait TaskExecutor: Send + Sync {
    /// Spring: `execute`.
    fn execute(&self, task: Task);
}

/// Runs each task on the tokio runtime of `handle`. Spring: `ThreadPoolTaskExecutor`.
#[derive(Clone)]
pub struct TokioTaskExecutor(pub tokio::runtime::Handle);

impl TaskExecutor for TokioTaskExecutor {
    fn execute(&self, task: Task) {
        self.0.spawn_blocking(task);
    }
}

fn same_handler(a: &Arc<dyn MessageHandler>, b: &Arc<dyn MessageHandler>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

fn is_runtime_failure(e: &MessagingException) -> bool {
    matches!(
        e,
        MessagingException::Other(_)
            | MessagingException::IllegalArgument(_)
            | MessagingException::IllegalState(_)
    )
}

struct Inner {
    name: String,
    handlers: RwLock<Vec<Arc<dyn MessageHandler>>>,
    interceptors: RwLock<Vec<Arc<dyn ChannelInterceptor>>>,
    executor: Option<Arc<dyn TaskExecutor>>,
}

/// Spring: `org.springframework.messaging.support.ExecutorSubscribableChannel`: delivers each
/// message to every subscriber, on the caller's thread or through a [`TaskExecutor`].
/// Cloning shares the channel.
#[derive(Clone)]
pub struct ExecutorSubscribableChannel {
    inner: Arc<Inner>,
}

impl Default for ExecutorSubscribableChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutorSubscribableChannel {
    /// A channel that calls the handlers on the sending thread.
    pub fn new() -> Self {
        Self::build(None, "ExecutorSubscribableChannel")
    }

    /// Spring: `new ExecutorSubscribableChannel(executor)`.
    pub fn with_executor(executor: Arc<dyn TaskExecutor>) -> Self {
        Self::build(Some(executor), "ExecutorSubscribableChannel")
    }

    /// A named channel (Spring: the bean name, e.g. `clientInboundChannel`).
    pub fn named(name: &str) -> Self {
        Self::build(None, name)
    }

    fn build(executor: Option<Arc<dyn TaskExecutor>>, name: &str) -> Self {
        ExecutorSubscribableChannel {
            inner: Arc::new(Inner {
                name: name.to_string(),
                handlers: RwLock::new(Vec::new()),
                interceptors: RwLock::new(Vec::new()),
                executor,
            }),
        }
    }

    /// The channel name.
    pub fn name(&self) -> &str {
        &self.inner.name
    }

    /// Spring: `addInterceptor`.
    pub fn add_interceptor(&self, interceptor: Arc<dyn ChannelInterceptor>) {
        self.inner
            .interceptors
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .push(interceptor);
    }

    /// Spring: `getInterceptors`.
    pub fn interceptors(&self) -> Vec<Arc<dyn ChannelInterceptor>> {
        self.inner
            .interceptors
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Spring: `getSubscribers`.
    pub fn subscribers(&self) -> Vec<Arc<dyn MessageHandler>> {
        self.inner
            .handlers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Spring: `hasSubscription`.
    pub fn has_subscription(&self, handler: &Arc<dyn MessageHandler>) -> bool {
        self.subscribers().iter().any(|h| same_handler(h, handler))
    }

    fn send_internal(&self, message: Message<Bytes>) -> Result<bool, MessagingException> {
        // Spring iterates over a copy, so a handler may (un)subscribe during dispatch.
        for handler in self.subscribers() {
            let task = SendTask {
                channel: self.clone(),
                message: message.clone(),
                handler,
            };
            match &self.inner.executor {
                None => task.run()?,
                Some(ex) => ex.execute(Box::new(move || {
                    let _ = task.run();
                })),
            }
        }
        Ok(true)
    }
}

struct SendTask {
    channel: ExecutorSubscribableChannel,
    message: Message<Bytes>,
    handler: Arc<dyn MessageHandler>,
}

impl SendTask {
    fn run(self) -> Result<(), MessagingException> {
        let interceptors = self.channel.interceptors();
        let mut applied = 0usize;
        let mut msg = self.message.clone();
        for i in &interceptors {
            match i.before_handle(msg, &self.channel, &self.handler) {
                Some(m) => {
                    msg = m;
                    applied += 1;
                }
                None => {
                    self.trigger_after(&interceptors[..applied], &self.message, None);
                    return Ok(());
                }
            }
        }
        match self.handler.handle_message(msg.clone()) {
            Ok(()) => {
                self.trigger_after(&interceptors[..applied], &msg, None);
                Ok(())
            }
            Err(e) => {
                self.trigger_after(&interceptors[..applied], &msg, Some(&e));
                if is_runtime_failure(&e) {
                    Err(MessagingException::delivery(
                        format!("Failed to handle message to {}", self.channel.name()),
                        Some(e),
                    ))
                } else {
                    Err(e)
                }
            }
        }
    }

    fn trigger_after(
        &self,
        applied: &[Arc<dyn ChannelInterceptor>],
        message: &Message<Bytes>,
        ex: Option<&MessagingException>,
    ) {
        for i in applied.iter().rev() {
            i.after_message_handled(message, &self.channel, &self.handler, ex);
        }
    }
}

impl MessageChannel for ExecutorSubscribableChannel {
    fn has_immutable_message_interceptor(&self) -> bool {
        self.interceptors()
            .iter()
            .any(|i| i.is_immutable_message_interceptor())
    }

    /// Spring: `AbstractMessageChannel#send`: `preSend` interceptors, dispatch, `postSend`,
    /// `afterSendCompletion`; a non-messaging failure becomes a `MessageDeliveryException`.
    fn send(&self, message: Message<Bytes>) -> Result<bool, MessagingException> {
        let interceptors = self.interceptors();
        let mut applied = 0usize;
        let mut msg = message;
        for i in &interceptors {
            match i.pre_send(msg.clone(), self) {
                Some(m) => {
                    msg = m;
                    applied += 1;
                }
                None => {
                    for j in interceptors[..applied].iter().rev() {
                        j.after_send_completion(&msg, self, false, None);
                    }
                    return Ok(false);
                }
            }
        }
        let result = self.send_internal(msg.clone());
        match &result {
            Ok(sent) => {
                for i in &interceptors {
                    i.post_send(&msg, self, *sent);
                }
                for i in interceptors[..applied].iter().rev() {
                    i.after_send_completion(&msg, self, *sent, None);
                }
            }
            Err(e) => {
                for i in interceptors[..applied].iter().rev() {
                    i.after_send_completion(&msg, self, false, Some(e));
                }
            }
        }
        result
    }
}

impl SubscribableChannel for ExecutorSubscribableChannel {
    fn subscribe(&self, handler: Arc<dyn MessageHandler>) -> bool {
        let mut hs = self
            .inner
            .handlers
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if hs.iter().any(|h| same_handler(h, &handler)) {
            return false;
        }
        hs.push(handler);
        true
    }

    fn unsubscribe(&self, handler: &Arc<dyn MessageHandler>) -> bool {
        let mut hs = self
            .inner
            .handlers
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let before = hs.len();
        hs.retain(|h| !same_handler(h, handler));
        hs.len() != before
    }
}

/// A channel that records every message (Spring's test `StubMessageChannel`; also handy for
/// tests of code that sends messages).
#[derive(Clone, Default)]
pub struct StubMessageChannel {
    messages: Arc<RwLock<Vec<Message<Bytes>>>>,
}

impl StubMessageChannel {
    /// An empty channel.
    pub fn new() -> Self {
        Self::default()
    }
    /// The messages sent so far.
    pub fn get_messages(&self) -> Vec<Message<Bytes>> {
        self.messages
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    /// Forgets the recorded messages (Mockito's `reset`).
    pub fn reset(&self) {
        self.messages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

impl MessageChannel for StubMessageChannel {
    fn send(&self, message: Message<Bytes>) -> Result<bool, MessagingException> {
        self.messages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .push(message);
        Ok(true)
    }
}
