//! The simple in-memory broker. Spring: `org.springframework.messaging.simp.broker`
//! (`SubscriptionRegistry`, `DefaultSubscriptionRegistry`, `SimpleBrokerMessageHandler`).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use bytes::Bytes;
use indexmap::IndexMap;
use ultrafast_expression::{
    EvaluationContext, Expression, SpelExpressionParser, SpelObject, Value,
};

use crate::accessor::MessageHeaderInitializer;
use crate::channel::{MessageChannel, MessageHandler};
use crate::error::{MessagingException, illegal_argument};
use crate::headers::{HeaderValue, MessageHeaders, Principal, now_millis};
use crate::message::Message;
use crate::path::{AntPathMatcher, PathMatcher};
use crate::simp::{SimpMessageHeaderAccessor, SimpMessageType};

/// Session id -> subscription ids, in insertion order. Spring: `MultiValueMap<String, String>`.
pub type SubscriptionMap = IndexMap<String, Vec<String>>;

/// Spring: `org.springframework.messaging.simp.broker.SubscriptionRegistry`.
pub trait SubscriptionRegistry: Send + Sync {
    /// Spring: `registerSubscription` (a SUBSCRIBE message).
    fn register_subscription(&self, message: &Message<Bytes>) -> Result<(), MessagingException>;
    /// Spring: `unregisterSubscription` (an UNSUBSCRIBE message).
    fn unregister_subscription(&self, message: &Message<Bytes>) -> Result<(), MessagingException>;
    /// Spring: `unregisterAllSubscriptions`.
    fn unregister_all_subscriptions(&self, session_id: &str);
    /// Spring: `findSubscriptions` (a MESSAGE message).
    fn find_subscriptions(
        &self,
        message: &Message<Bytes>,
    ) -> Result<SubscriptionMap, MessagingException>;
}

struct Subscription {
    id: String,
    destination: String,
    is_pattern: bool,
    selector: Option<Arc<Expression>>,
}

#[derive(Default)]
struct RegistryState {
    /// session id -> (subscription id -> subscription), in insertion order.
    sessions: IndexMap<String, IndexMap<String, Arc<Subscription>>>,
    /// destination -> matches (Spring's `DestinationCache`).
    cache: HashMap<String, SubscriptionMap>,
    cache_order: VecDeque<String>,
}

/// Spring: `org.springframework.messaging.simp.broker.DefaultSubscriptionRegistry`: exact and
/// Ant-pattern subscriptions with a destination cache and optional SpEL selector headers.
pub struct DefaultSubscriptionRegistry {
    path_matcher: Arc<dyn PathMatcher>,
    cache_limit: AtomicI64,
    selector_header_name: RwLock<Option<String>>,
    selector_header_in_use: AtomicBool,
    state: Mutex<RegistryState>,
}

impl Default for DefaultSubscriptionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Spring: `DefaultSubscriptionRegistry.DEFAULT_CACHE_LIMIT`.
pub const DEFAULT_CACHE_LIMIT: usize = 1024;

/// The SpEL view of a message for selector expressions (Spring:
/// `SimpMessageHeaderPropertyAccessor`): `headers.destination`, `headers.<native header>`, or
/// any other header by name.
struct MessageView(MessageHeaders);
struct HeadersView(MessageHeaders);

impl SpelObject for MessageView {
    fn type_name(&self) -> &str {
        "org.springframework.messaging.Message"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        if name == "headers" {
            Some(Value::object(Arc::new(HeadersView(self.0.clone()))))
        } else {
            Some(Value::Null)
        }
    }
}

impl SpelObject for HeadersView {
    fn type_name(&self) -> &str {
        "org.springframework.messaging.MessageHeaders"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        if name.eq_ignore_ascii_case("destination") {
            return Some(
                SimpMessageHeaderAccessor::destination_of(&self.0)
                    .map(Value::str)
                    .unwrap_or(Value::Null),
            );
        }
        if let Some(v) = self.0.first_native_header(name) {
            return Some(Value::str(v));
        }
        Some(match self.0.get(name) {
            None => Value::Null,
            Some(HeaderValue::Str(s)) => Value::str(s),
            Some(HeaderValue::Int(i)) => Value::Int(i),
            Some(HeaderValue::Long(l)) => Value::Long(l),
            Some(HeaderValue::Bool(b)) => Value::Bool(b),
            Some(other) => Value::str(other.to_string()),
        })
    }
}

fn add_match(map: &mut SubscriptionMap, session: &str, sub: &str) {
    let ids = map.entry(session.to_string()).or_default();
    if !ids.iter().any(|s| s == sub) {
        ids.push(sub.to_string());
    }
}

impl DefaultSubscriptionRegistry {
    /// A registry with an `AntPathMatcher`.
    pub fn new() -> Self {
        Self::with_path_matcher(Arc::new(AntPathMatcher::new()))
    }

    /// Spring: `setPathMatcher`.
    pub fn with_path_matcher(path_matcher: Arc<dyn PathMatcher>) -> Self {
        DefaultSubscriptionRegistry {
            path_matcher,
            cache_limit: AtomicI64::new(DEFAULT_CACHE_LIMIT as i64),
            selector_header_name: RwLock::new(None),
            selector_header_in_use: AtomicBool::new(false),
            state: Mutex::new(RegistryState::default()),
        }
    }

    /// Spring: `setCacheLimit`.
    pub fn set_cache_limit(&self, limit: usize) {
        self.cache_limit.store(limit as i64, Ordering::SeqCst);
        let mut st = self.lock();
        Self::ensure_cache_limit(&mut st, limit);
    }

    /// Spring: `getCacheLimit`.
    pub fn get_cache_limit(&self) -> usize {
        self.cache_limit.load(Ordering::SeqCst) as usize
    }

    /// Spring: `setSelectorHeaderName` (`None` or blank disables selectors).
    pub fn set_selector_header_name(&self, name: Option<&str>) {
        *self
            .selector_header_name
            .write()
            .unwrap_or_else(|e| e.into_inner()) =
            name.filter(|n| !n.trim().is_empty()).map(str::to_string);
    }

    /// Spring: `getSelectorHeaderName`.
    pub fn get_selector_header_name(&self) -> Option<String> {
        self.selector_header_name
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ensure_cache_limit(st: &mut RegistryState, limit: usize) {
        while st.cache.len() > limit {
            match st.cache_order.pop_front() {
                Some(head) => {
                    st.cache.remove(&head);
                }
                None => break,
            }
        }
    }

    fn selector_expression(&self, headers: &MessageHeaders) -> Option<Arc<Expression>> {
        let name = self.get_selector_header_name()?;
        let selector = headers.first_native_header(&name)?;
        match SpelExpressionParser::new().parse_expression(&selector) {
            Ok(e) => {
                self.selector_header_in_use.store(true, Ordering::SeqCst);
                Some(Arc::new(e))
            }
            // Spring logs and ignores an invalid selector.
            Err(_) => None,
        }
    }

    fn compute_matches(&self, st: &RegistryState, destination: &str) -> SubscriptionMap {
        let mut out = SubscriptionMap::new();
        for (session, subs) in &st.sessions {
            for sub in subs.values() {
                let hit = if sub.is_pattern {
                    self.path_matcher.matches(&sub.destination, destination)
                } else {
                    sub.destination == destination
                };
                if hit {
                    add_match(&mut out, session, &sub.id);
                }
            }
        }
        out
    }

    fn remove_from_cache(st: &mut RegistryState, destination: &str, session: &str, sub: &str) {
        if let Some(m) = st.cache.get_mut(destination) {
            if let Some(ids) = m.get_mut(session) {
                ids.retain(|s| s != sub);
                if ids.is_empty() {
                    m.shift_remove(session);
                }
            }
        }
    }

    fn after_removed(&self, st: &mut RegistryState, session: &str, sub: &Subscription) {
        if sub.is_pattern {
            let dests: Vec<String> = st
                .cache
                .iter()
                .filter(|(_, m)| m.get(session).is_some_and(|ids| ids.contains(&sub.id)))
                .map(|(d, _)| d.clone())
                .collect();
            for d in dests {
                Self::remove_from_cache(st, &d, session, &sub.id);
            }
        } else {
            Self::remove_from_cache(st, &sub.destination, session, &sub.id);
        }
    }

    fn evaluate(selector: &Option<Arc<Expression>>, message: &Message<Bytes>) -> bool {
        let Some(expr) = selector else { return true };
        let ctx = EvaluationContext::simple_read_only();
        let root = Value::object(Arc::new(MessageView(message.get_headers().clone())));
        matches!(
            expr.get_value_in_with_root(&ctx, root),
            Ok(Value::Bool(true))
        )
    }

    fn message_type(message: &Message<Bytes>) -> Option<SimpMessageType> {
        SimpMessageHeaderAccessor::message_type_of(message.get_headers())
    }
}

impl SubscriptionRegistry for DefaultSubscriptionRegistry {
    fn register_subscription(&self, message: &Message<Bytes>) -> Result<(), MessagingException> {
        let h = message.get_headers();
        if Self::message_type(message) != Some(SimpMessageType::SUBSCRIBE) {
            return Err(illegal_argument(format!("Expected SUBSCRIBE: {message:?}")));
        }
        let (Some(session), Some(sub_id), Some(dest)) = (
            SimpMessageHeaderAccessor::session_id_of(h),
            SimpMessageHeaderAccessor::subscription_id_of(h),
            SimpMessageHeaderAccessor::destination_of(h),
        ) else {
            // Spring logs "No sessionId/subscriptionId/destination" and ignores the message.
            return Ok(());
        };
        let selector = self.selector_expression(h);
        let sub = Arc::new(Subscription {
            is_pattern: self.path_matcher.is_pattern(&dest),
            id: sub_id,
            destination: dest,
            selector,
        });
        let mut st = self.lock();
        let subs = st.sessions.entry(session.clone()).or_default();
        if subs.contains_key(&sub.id) {
            return Ok(());
        }
        subs.insert(sub.id.clone(), sub.clone());
        // Spring: `DestinationCache#updateAfterNewSubscription`.
        if sub.is_pattern {
            let dests: Vec<String> = st.cache.keys().cloned().collect();
            for d in dests {
                if self.path_matcher.matches(&sub.destination, &d) {
                    if let Some(m) = st.cache.get_mut(&d) {
                        add_match(m, &session, &sub.id);
                    }
                }
            }
        } else if let Some(m) = st.cache.get_mut(&sub.destination) {
            add_match(m, &session, &sub.id);
        }
        Ok(())
    }

    fn unregister_subscription(&self, message: &Message<Bytes>) -> Result<(), MessagingException> {
        let h = message.get_headers();
        if Self::message_type(message) != Some(SimpMessageType::UNSUBSCRIBE) {
            return Err(illegal_argument(format!(
                "Expected UNSUBSCRIBE: {message:?}"
            )));
        }
        let (Some(session), Some(sub_id)) = (
            SimpMessageHeaderAccessor::session_id_of(h),
            SimpMessageHeaderAccessor::subscription_id_of(h),
        ) else {
            return Ok(());
        };
        let mut st = self.lock();
        let removed = st
            .sessions
            .get_mut(&session)
            .and_then(|subs| subs.shift_remove(&sub_id));
        if let Some(sub) = removed {
            self.after_removed(&mut st, &session, &sub);
        }
        Ok(())
    }

    fn unregister_all_subscriptions(&self, session_id: &str) {
        let mut st = self.lock();
        if let Some(subs) = st.sessions.shift_remove(session_id) {
            for sub in subs.values() {
                self.after_removed(&mut st, session_id, sub);
            }
        }
    }

    fn find_subscriptions(
        &self,
        message: &Message<Bytes>,
    ) -> Result<SubscriptionMap, MessagingException> {
        let t = Self::message_type(message);
        if t != Some(SimpMessageType::MESSAGE) {
            return Err(illegal_argument(format!("Unexpected message type: {t:?}")));
        }
        let Some(dest) = SimpMessageHeaderAccessor::destination_of(message.get_headers()) else {
            return Ok(SubscriptionMap::new());
        };
        let mut st = self.lock();
        let all = match st.cache.get(&dest) {
            Some(m) => m.clone(),
            None => {
                let m = self.compute_matches(&st, &dest);
                st.cache.insert(dest.clone(), m.clone());
                st.cache_order.push_back(dest.clone());
                Self::ensure_cache_limit(&mut st, self.get_cache_limit());
                m
            }
        };
        if !self.selector_header_in_use.load(Ordering::SeqCst) {
            return Ok(all);
        }
        let mut out = SubscriptionMap::new();
        for (session, ids) in all {
            let Some(subs) = st.sessions.get(&session) else {
                continue;
            };
            for id in ids {
                if let Some(sub) = subs.get(&id) {
                    if Self::evaluate(&sub.selector, message) {
                        add_match(&mut out, &session, &sub.id);
                    }
                }
            }
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------------------ broker

/// Schedules a repeating task. Spring: `org.springframework.scheduling.TaskScheduler`
/// (`scheduleWithFixedDelay`).
pub trait TaskScheduler: Send + Sync {
    /// Runs `task` every `delay` until the returned handle is cancelled.
    fn schedule_with_fixed_delay(
        &self,
        task: Arc<dyn Fn() + Send + Sync>,
        delay: Duration,
    ) -> Box<dyn ScheduledFuture>;
}

/// Spring: `java.util.concurrent.ScheduledFuture` (only `cancel`).
pub trait ScheduledFuture: Send + Sync {
    /// Spring: `cancel(true)`.
    fn cancel(&self);
}

/// A [`TaskScheduler`] on a dedicated thread with its own tokio runtime. Spring:
/// `ThreadPoolTaskScheduler`.
#[derive(Default)]
pub struct ThreadTaskScheduler;

struct ThreadScheduled(Arc<AtomicBool>);

impl ScheduledFuture for ThreadScheduled {
    fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl TaskScheduler for ThreadTaskScheduler {
    fn schedule_with_fixed_delay(
        &self,
        task: Arc<dyn Fn() + Send + Sync>,
        delay: Duration,
    ) -> Box<dyn ScheduledFuture> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let c = cancelled.clone();
        let _ = std::thread::Builder::new()
            .name("ultrafast-broker-heartbeat".into())
            .spawn(move || {
                while !c.load(Ordering::SeqCst) {
                    std::thread::sleep(delay);
                    if c.load(Ordering::SeqCst) {
                        break;
                    }
                    task();
                }
            });
        Box::new(ThreadScheduled(cancelled))
    }
}

/// Spring: STOMP spec "receiver SHOULD take into account an error margin".
const HEARTBEAT_MULTIPLIER: i64 = 3;

struct SessionInfo {
    session_id: String,
    user: Option<Arc<dyn Principal>>,
    read_interval: i64,
    write_interval: i64,
    last_read: AtomicI64,
    last_write: AtomicI64,
}

impl SessionInfo {
    fn new(
        session_id: String,
        user: Option<Arc<dyn Principal>>,
        client: Option<[i64; 2]>,
        server: Option<[i64; 2]>,
    ) -> Self {
        let (read_interval, write_interval) = match (client, server) {
            (Some(c), Some(s)) => (
                if c[0] > 0 && s[1] > 0 {
                    c[0].max(s[1]) * HEARTBEAT_MULTIPLIER
                } else {
                    0
                },
                if c[1] > 0 && s[0] > 0 {
                    c[1].max(s[0])
                } else {
                    0
                },
            ),
            _ => (0, 0),
        };
        let now = now_millis();
        SessionInfo {
            session_id,
            user,
            read_interval,
            write_interval,
            last_read: AtomicI64::new(now),
            last_write: AtomicI64::new(now),
        }
    }
}

struct BrokerInner {
    client_outbound: Arc<dyn MessageChannel>,
    destination_prefixes: Vec<String>,
    user_destination_prefix: RwLock<Option<String>>,
    registry: RwLock<Arc<dyn SubscriptionRegistry>>,
    task_scheduler: RwLock<Option<Arc<dyn TaskScheduler>>>,
    heartbeat: RwLock<Option<[i64; 2]>>,
    header_initializer: RwLock<Option<Arc<dyn MessageHeaderInitializer>>>,
    sessions: RwLock<IndexMap<String, Arc<SessionInfo>>>,
    heartbeat_future: Mutex<Option<Box<dyn ScheduledFuture>>>,
    running: AtomicBool,
}

/// Spring: `org.springframework.messaging.simp.broker.SimpleBrokerMessageHandler`: an in-memory
/// broker that handles CONNECT/DISCONNECT/SUBSCRIBE/UNSUBSCRIBE/MESSAGE messages from the
/// broker channel and sends to the client outbound channel. Subscribe it to the
/// `clientInboundChannel` and the `brokerChannel`. Cloning shares the broker.
#[derive(Clone)]
pub struct SimpleBrokerMessageHandler {
    inner: Arc<BrokerInner>,
}

impl SimpleBrokerMessageHandler {
    /// Spring: `new SimpleBrokerMessageHandler(clientIn, clientOut, brokerChannel, prefixes)`.
    /// The inbound channels are subscribed by the caller (`ultrafast-websocket` does it for STOMP).
    pub fn new(
        client_outbound: Arc<dyn MessageChannel>,
        destination_prefixes: Vec<String>,
    ) -> Self {
        SimpleBrokerMessageHandler {
            inner: Arc::new(BrokerInner {
                client_outbound,
                destination_prefixes,
                user_destination_prefix: RwLock::new(Some("/user/".into())),
                registry: RwLock::new(Arc::new(DefaultSubscriptionRegistry::new())),
                task_scheduler: RwLock::new(None),
                heartbeat: RwLock::new(None),
                header_initializer: RwLock::new(None),
                sessions: RwLock::new(IndexMap::new()),
                heartbeat_future: Mutex::new(None),
                running: AtomicBool::new(false),
            }),
        }
    }

    /// Spring: `setSubscriptionRegistry`.
    pub fn set_subscription_registry(&self, registry: Arc<dyn SubscriptionRegistry>) {
        *self
            .inner
            .registry
            .write()
            .unwrap_or_else(|e| e.into_inner()) = registry;
    }

    /// Spring: `getSubscriptionRegistry`.
    pub fn get_subscription_registry(&self) -> Arc<dyn SubscriptionRegistry> {
        self.inner
            .registry
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Spring: `setUserDestinationPrefix` on `AbstractBrokerMessageHandler`.
    pub fn set_user_destination_prefix(&self, prefix: Option<&str>) {
        *self
            .inner
            .user_destination_prefix
            .write()
            .unwrap_or_else(|e| e.into_inner()) = prefix.map(str::to_string);
    }

    /// Spring: `setTaskScheduler`: also sets the heartbeat to `[10000, 10000]` when none is set.
    pub fn set_task_scheduler(&self, scheduler: Option<Arc<dyn TaskScheduler>>) {
        let set = scheduler.is_some();
        *self
            .inner
            .task_scheduler
            .write()
            .unwrap_or_else(|e| e.into_inner()) = scheduler;
        let mut hb = self
            .inner
            .heartbeat
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if set && hb.is_none() {
            *hb = Some([10000, 10000]);
        }
    }

    /// Spring: `setHeartbeatValue`.
    pub fn set_heartbeat_value(
        &self,
        heartbeat: Option<[i64; 2]>,
    ) -> Result<(), MessagingException> {
        if let Some([a, b]) = heartbeat {
            if a < 0 || b < 0 {
                return Err(illegal_argument(format!("Invalid heart-beat: [{a}, {b}]")));
            }
        }
        *self
            .inner
            .heartbeat
            .write()
            .unwrap_or_else(|e| e.into_inner()) = heartbeat;
        Ok(())
    }

    /// Spring: `getHeartbeatValue`.
    pub fn get_heartbeat_value(&self) -> Option<[i64; 2]> {
        *self
            .inner
            .heartbeat
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Spring: `setHeaderInitializer`.
    pub fn set_header_initializer(&self, i: Option<Arc<dyn MessageHeaderInitializer>>) {
        *self
            .inner
            .header_initializer
            .write()
            .unwrap_or_else(|e| e.into_inner()) = i;
    }

    /// Spring: `isRunning`.
    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    /// Spring: `start` (`startInternal`): schedules the heartbeat task. `Err` when a heartbeat
    /// is configured without a task scheduler.
    pub fn start(&self) -> Result<(), MessagingException> {
        if self.is_running() {
            return Ok(());
        }
        let scheduler = self
            .inner
            .task_scheduler
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let hb = self.get_heartbeat_value();
        match scheduler {
            Some(s) => {
                let interval = match hb {
                    None => 0,
                    Some([a, b]) if a > 0 && b > 0 => a.min(b),
                    Some([a, b]) => {
                        if a > 0 {
                            a
                        } else {
                            b
                        }
                    }
                };
                if interval > 0 {
                    let me = self.clone();
                    let f = s.schedule_with_fixed_delay(
                        Arc::new(move || me.run_heartbeat_task()),
                        Duration::from_millis(interval as u64),
                    );
                    *self
                        .inner
                        .heartbeat_future
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(f);
                }
            }
            None => {
                if !matches!(hb, None | Some([0, 0])) {
                    return Err(illegal_argument(
                        "Heartbeat values configured but no TaskScheduler provided",
                    ));
                }
            }
        }
        self.inner.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Spring: `stop` (`stopInternal`): cancels the heartbeat task.
    pub fn stop(&self) {
        if let Some(f) = self
            .inner
            .heartbeat_future
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            f.cancel();
        }
        self.inner.running.store(false, Ordering::SeqCst);
    }

    fn init_headers(&self, a: &SimpMessageHeaderAccessor) {
        if let Some(i) = self
            .inner
            .header_initializer
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            i.init_headers(a);
        }
    }

    fn check_destination_prefix(&self, destination: Option<&str>) -> bool {
        let Some(d) = destination else { return true };
        if self.inner.destination_prefixes.is_empty() {
            let user = self
                .inner
                .user_destination_prefix
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            return !user.is_some_and(|u| d.starts_with(&u));
        }
        self.inner
            .destination_prefixes
            .iter()
            .any(|p| d.starts_with(p))
    }

    fn session(&self, id: &str) -> Option<Arc<SessionInfo>> {
        self.inner
            .sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// Spring: `handleMessage` (ignored unless running) / `handleMessageInternal`.
    pub fn handle(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        if !self.is_running() {
            return Ok(());
        }
        let h = message.get_headers().clone();
        let destination = SimpMessageHeaderAccessor::destination_of(&h);
        let session_id = SimpMessageHeaderAccessor::session_id_of(&h);
        if let Some(info) = session_id.as_deref().and_then(|s| self.session(s)) {
            info.last_read.store(now_millis(), Ordering::SeqCst);
        }
        if !self.check_destination_prefix(destination.as_deref()) {
            return Ok(());
        }
        match SimpMessageHeaderAccessor::message_type_of(&h) {
            Some(SimpMessageType::MESSAGE) => self.send_message_to_subscribers(&message),
            Some(SimpMessageType::CONNECT) => {
                let Some(sid) = session_id else { return Ok(()) };
                if self.session(&sid).is_some() {
                    return Ok(());
                }
                let hb_in = SimpMessageHeaderAccessor::heartbeat_of(&h);
                let hb_out = self.get_heartbeat_value();
                let user = SimpMessageHeaderAccessor::user_of(&h);
                self.inner
                    .sessions
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(
                        sid.clone(),
                        Arc::new(SessionInfo::new(sid.clone(), user.clone(), hb_in, hb_out)),
                    );
                let ack = SimpMessageHeaderAccessor::create_with(SimpMessageType::CONNECT_ACK);
                self.init_headers(&ack);
                ack.set_session_id(Some(&sid));
                if user.is_some() {
                    ack.set_user(user);
                }
                ack.set_message_header(SimpMessageHeaderAccessor::CONNECT_MESSAGE_HEADER, message);
                ack.set_heartbeat_header(hb_out);
                self.inner
                    .client_outbound
                    .send(Message::new(Bytes::new(), ack.get_message_headers()))?;
                Ok(())
            }
            Some(SimpMessageType::DISCONNECT) => {
                if let Some(sid) = session_id {
                    let user = SimpMessageHeaderAccessor::user_of(&h);
                    self.handle_disconnect(&sid, user, Some(message))?;
                }
                Ok(())
            }
            Some(SimpMessageType::SUBSCRIBE) => self
                .get_subscription_registry()
                .register_subscription(&message),
            Some(SimpMessageType::UNSUBSCRIBE) => self
                .get_subscription_registry()
                .unregister_subscription(&message),
            _ => Ok(()),
        }
    }

    fn handle_disconnect(
        &self,
        session_id: &str,
        user: Option<Arc<dyn Principal>>,
        orig: Option<Message<Bytes>>,
    ) -> Result<(), MessagingException> {
        self.inner
            .sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .shift_remove(session_id);
        self.get_subscription_registry()
            .unregister_all_subscriptions(session_id);
        let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::DISCONNECT_ACK);
        a.set_session_id(Some(session_id));
        if user.is_some() {
            a.set_user(user);
        }
        if let Some(m) = orig {
            a.set_message_header(SimpMessageHeaderAccessor::DISCONNECT_MESSAGE_HEADER, m);
        }
        self.init_headers(&a);
        self.inner
            .client_outbound
            .send(Message::new(Bytes::new(), a.get_message_headers()))?;
        Ok(())
    }

    /// Spring: `sendMessageToSubscribers`: one MESSAGE per matching subscription, with the
    /// session and subscription ids set and the original headers copied in.
    pub fn send_message_to_subscribers(
        &self,
        message: &Message<Bytes>,
    ) -> Result<(), MessagingException> {
        let subs = self
            .get_subscription_registry()
            .find_subscriptions(message)?;
        let now = now_millis();
        for (session_id, ids) in subs {
            for sub_id in ids {
                let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::MESSAGE);
                self.init_headers(&a);
                a.set_session_id(Some(&session_id));
                a.set_subscription_id(Some(&sub_id));
                a.copy_headers_if_absent(message.get_headers().to_map())?;
                // Spring: `NativeMessageHeaderAccessor#copyHeadersIfAbsent` also takes the native
                // headers when there are none yet (copied above through the plain map).
                a.set_leave_mutable(true)?;
                let reply = Message::new(message.get_payload().clone(), a.get_message_headers());
                if let Some(info) = self.session(&session_id) {
                    // Spring logs and ignores a failed send to one subscriber.
                    let _ = self.inner.client_outbound.send(reply);
                    info.last_write.store(now, Ordering::SeqCst);
                }
            }
        }
        Ok(())
    }

    /// Spring: the private `HeartbeatTask#run`: disconnects sessions whose client went silent
    /// and sends heartbeats to sessions that have not been written to.
    pub fn run_heartbeat_task(&self) {
        let now = now_millis();
        let sessions: Vec<Arc<SessionInfo>> = self
            .inner
            .sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for info in sessions {
            if info.read_interval > 0
                && now - info.last_read.load(Ordering::SeqCst) > info.read_interval
            {
                let _ = self.handle_disconnect(&info.session_id, info.user.clone(), None);
            }
            if info.write_interval > 0
                && now - info.last_write.load(Ordering::SeqCst) > info.write_interval
            {
                let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::HEARTBEAT);
                a.set_session_id(Some(&info.session_id));
                if info.user.is_some() {
                    a.set_user(info.user.clone());
                }
                self.init_headers(&a);
                let _ = a.set_leave_mutable(true);
                let _ = self
                    .inner
                    .client_outbound
                    .send(Message::new(Bytes::new(), a.get_message_headers()));
            }
        }
    }
}

impl MessageHandler for SimpleBrokerMessageHandler {
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        self.handle(message)
    }
}
