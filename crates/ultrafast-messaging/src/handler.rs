//! `@MessageMapping` handling. Spring: `DestinationPatternsMessageCondition`,
//! `SimpAnnotationMethodMessageHandler`, `SendToMethodReturnValueHandler`.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use bytes::Bytes;
use indexmap::IndexSet;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::channel::{MessageChannel, MessageHandler};
use crate::converter::{MessageConverter, Payload, from_message};
use crate::error::MessagingException;
use crate::headers::{HeaderValue, MessageHeaders, Principal, SessionAttributes};
use crate::message::Message;
use crate::path::{AntPathMatcher, PathMatcher};
use crate::simp::{SimpMessageHeaderAccessor, SimpMessageType};
use crate::stomp::StompHeaderAccessor;
use crate::template::SimpMessagingTemplate;

/// Spring: `DestinationPatternsMessageCondition.LOOKUP_DESTINATION_HEADER`.
pub const LOOKUP_DESTINATION_HEADER: &str = "lookupDestination";

/// Spring: `org.springframework.messaging.handler.DestinationPatternsMessageCondition`.
#[derive(Clone)]
pub struct DestinationPatternsMessageCondition {
    patterns: IndexSet<String>,
    matcher: Arc<dyn PathMatcher>,
    slash_separator: bool,
}

impl PartialEq for DestinationPatternsMessageCondition {
    fn eq(&self, other: &Self) -> bool {
        self.patterns.iter().eq(other.patterns.iter())
    }
}

impl std::fmt::Debug for DestinationPatternsMessageCondition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let p: Vec<&String> = self.patterns.iter().collect();
        write!(f, "{p:?}")
    }
}

impl DestinationPatternsMessageCondition {
    /// Spring: `new DestinationPatternsMessageCondition(patterns...)` (AntPathMatcher with `/`).
    pub fn new(patterns: &[&str]) -> Self {
        Self::with_matcher(patterns, Arc::new(AntPathMatcher::new()))
    }

    /// Spring: `new DestinationPatternsMessageCondition(patterns, pathMatcher)`: a leading `/`
    /// is added to non-empty patterns when the matcher uses `/` as separator.
    pub fn with_matcher(patterns: &[&str], matcher: Arc<dyn PathMatcher>) -> Self {
        let slash = matcher.combine("a", "a") == "a/a";
        let patterns = patterns
            .iter()
            .map(|p| {
                if slash && !p.is_empty() && !p.starts_with('/') {
                    format!("/{p}")
                } else {
                    (*p).to_string()
                }
            })
            .collect();
        DestinationPatternsMessageCondition {
            patterns,
            matcher,
            slash_separator: slash,
        }
    }

    fn of(&self, patterns: IndexSet<String>) -> Self {
        DestinationPatternsMessageCondition {
            patterns,
            matcher: self.matcher.clone(),
            slash_separator: self.slash_separator,
        }
    }

    /// Spring: `getPatterns`.
    pub fn get_patterns(&self) -> Vec<String> {
        self.patterns.iter().cloned().collect()
    }

    /// Spring: `combine`.
    pub fn combine(&self, other: &Self) -> Self {
        let mut out = IndexSet::new();
        if !self.patterns.is_empty() && !other.patterns.is_empty() {
            for p1 in &self.patterns {
                for p2 in &other.patterns {
                    out.insert(self.matcher.combine(p1, p2));
                }
            }
        } else if !self.patterns.is_empty() {
            out.extend(self.patterns.iter().cloned());
        } else if !other.patterns.is_empty() {
            out.extend(other.patterns.iter().cloned());
        } else {
            out.insert(String::new());
        }
        self.of(out)
    }

    fn lookup(message: &MessageHeaders) -> Option<String> {
        message
            .get(LOOKUP_DESTINATION_HEADER)
            .and_then(|v| v.as_str().map(str::to_string))
    }

    /// Spring: `getMatchingCondition`: the matching patterns sorted most specific first.
    pub fn get_matching_condition(&self, message: &MessageHeaders) -> Option<Self> {
        let destination = Self::lookup(message)?;
        self.matching_for(&destination)
    }

    /// [`Self::get_matching_condition`] for a lookup destination.
    pub fn matching_for(&self, destination: &str) -> Option<Self> {
        if self.patterns.is_empty() {
            return Some(self.clone());
        }
        let mut matches: Vec<String> = self
            .patterns
            .iter()
            .filter(|p| *p == destination || self.matcher.matches(p, destination))
            .cloned()
            .collect();
        if matches.is_empty() {
            return None;
        }
        matches.sort_by(|a, b| self.matcher.compare_patterns(destination, a, b));
        Some(self.of(matches.into_iter().collect()))
    }

    /// Spring: `compareTo(other, message)`.
    pub fn compare_to(&self, other: &Self, message: &MessageHeaders) -> Ordering {
        match Self::lookup(message) {
            None => Ordering::Equal,
            Some(d) => self.compare_for(other, &d),
        }
    }

    fn compare_for(&self, other: &Self, destination: &str) -> Ordering {
        let mut a = self.patterns.iter();
        let mut b = other.patterns.iter();
        loop {
            match (a.next(), b.next()) {
                (Some(x), Some(y)) => {
                    let r = self.matcher.compare_patterns(destination, x, y);
                    if r != Ordering::Equal {
                        return r;
                    }
                }
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => return Ordering::Equal,
            }
        }
    }
}

// ------------------------------------------------------------------- handler methods

/// What a handler method invocation sees. Spring: the `Message<?>` plus the resolved
/// `DestinationVariableMethodArgumentResolver` variables.
#[derive(Clone)]
pub struct InvocationContext {
    /// The message (`lookupDestination` header included).
    pub message: Message<Bytes>,
    /// `{var}` values of the matched pattern.
    pub destination_variables: HashMap<String, String>,
    /// The converter for `@Payload` arguments and return values.
    pub converter: Arc<dyn MessageConverter>,
}

/// The reply of a handler method, already converted. `None`: no reply.
pub struct Reply {
    payload: Box<dyn erased_serde::Serialize + Send + Sync>,
    text: Option<String>,
}

impl Reply {
    /// A reply carrying `v`.
    pub fn of<T: Serialize + Send + Sync + 'static>(v: T) -> Self {
        let text = (&v as &dyn std::any::Any).downcast_ref::<String>().cloned();
        Reply {
            payload: Box::new(v),
            text,
        }
    }

    /// The payload to convert.
    pub fn payload(&self) -> Payload<'_> {
        match &self.text {
            Some(s) => Payload::Str(s),
            None => Payload::Value(&*self.payload),
        }
    }
}

/// A boxed future. Used by generated code.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// The invoker of one handler method. Generated by `#[message_controller]`.
pub type HandlerInvoker = Arc<
    dyn Fn(InvocationContext) -> BoxFuture<Result<Option<Reply>, MessagingException>> + Send + Sync,
>;

/// Where a reply goes. Spring: `@SendTo` / `@SendToUser` / the default `/topic` + destination.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ReplyTarget {
    /// Spring's default: `defaultDestinationPrefix` (`/topic`) + the lookup destination.
    #[default]
    Default,
    /// `@SendTo(destinations)` (`{var}` placeholders are filled in).
    SendTo(Vec<String>),
    /// `@SendToUser(destinations)`: to `/user/{user}{destination}` of the sending user.
    SendToUser(Vec<String>),
}

/// The kind of mapping. Spring: `@MessageMapping` or `@SubscribeMapping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MappingKind {
    /// `@MessageMapping`: MESSAGE (STOMP SEND) messages.
    Message,
    /// `@SubscribeMapping`: SUBSCRIBE messages; the reply goes straight back to the
    /// subscriber unless `@SendTo` is present.
    Subscribe,
}

/// One `#[message_mapping]` method. Spring: `HandlerMethod` + its
/// `SimpMessageMappingInfo`.
#[derive(Clone)]
pub struct MessageHandlerMethod {
    /// `Type::method` for diagnostics.
    pub name: &'static str,
    /// The kind.
    pub kind: MappingKind,
    /// Destination patterns of the method (combined with the type-level ones).
    pub patterns: Vec<String>,
    /// Reply routing.
    pub reply: ReplyTarget,
    /// The invoker.
    pub invoke: HandlerInvoker,
}

/// A bean with `#[message_mapping]` methods. Spring: a `@Controller` with `@MessageMapping`
/// methods, detected by `SimpAnnotationMethodMessageHandler`. Generated by
/// `#[message_controller]`.
pub trait MessageController: Send + Sync {
    /// Type-level destination prefix (Spring: `@MessageMapping("/x")` on the class).
    fn type_patterns(&self) -> Vec<String> {
        Vec::new()
    }
    /// The handler methods.
    fn message_handler_methods(self: Arc<Self>) -> Vec<MessageHandlerMethod>;
}

// ----------------------------------------------------------------- argument resolution

/// A handler parameter type resolved from the message itself (not converted from the
/// payload). Spring: `HandlerMethodArgumentResolver`s for `Message`, `MessageHeaders`,
/// `MessageHeaderAccessor`s, `Principal` and session attributes.
pub trait MessageArgument: Sized {
    /// Resolves the argument.
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException>;
}

impl MessageArgument for Message<Bytes> {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(ctx.message.clone())
    }
}

impl MessageArgument for MessageHeaders {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(ctx.message.get_headers().clone())
    }
}

impl MessageArgument for SimpMessageHeaderAccessor {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(SimpMessageHeaderAccessor::wrap(&ctx.message))
    }
}

impl MessageArgument for StompHeaderAccessor {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(StompHeaderAccessor::wrap(&ctx.message))
    }
}

impl MessageArgument for Option<Arc<dyn Principal>> {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(SimpMessageHeaderAccessor::user_of(
            ctx.message.get_headers(),
        ))
    }
}

impl MessageArgument for Arc<dyn Principal> {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        SimpMessageHeaderAccessor::user_of(ctx.message.get_headers()).ok_or_else(|| {
            MessagingException::MessageHandling(
                "No \"simpUser\" header in message (Principal argument)".into(),
            )
        })
    }
}

impl MessageArgument for Option<SessionAttributes> {
    fn resolve(ctx: &InvocationContext) -> Result<Self, MessagingException> {
        Ok(SimpMessageHeaderAccessor::session_attributes_of(
            ctx.message.get_headers(),
        ))
    }
}

/// Autoref probe that picks how a parameter without an attribute is resolved. Used by
/// generated code.
pub struct ArgProbe<T>(std::marker::PhantomData<fn() -> T>);

impl<T> Default for ArgProbe<T> {
    fn default() -> Self {
        ArgProbe(std::marker::PhantomData)
    }
}

/// First choice: [`MessageArgument`] types.
pub trait ArgViaMessage<T> {
    /// Resolves.
    fn resolve_arg(&self, ctx: &InvocationContext) -> Result<T, MessagingException>;
}
impl<T: MessageArgument> ArgViaMessage<T> for &ArgProbe<T> {
    fn resolve_arg(&self, ctx: &InvocationContext) -> Result<T, MessagingException> {
        T::resolve(ctx)
    }
}

/// Second choice: the payload, converted. Spring: `PayloadMethodArgumentResolver`.
pub trait ArgViaPayload<T> {
    /// Resolves.
    fn resolve_arg(&self, ctx: &InvocationContext) -> Result<T, MessagingException>;
}
impl<T: DeserializeOwned + Send + 'static> ArgViaPayload<T> for ArgProbe<T> {
    fn resolve_arg(&self, ctx: &InvocationContext) -> Result<T, MessagingException> {
        resolve_payload(ctx)
    }
}

/// Spring: `PayloadMethodArgumentResolver#resolveArgument`.
pub fn resolve_payload<T: DeserializeOwned + Send + 'static>(
    ctx: &InvocationContext,
) -> Result<T, MessagingException> {
    from_message::<T>(&*ctx.converter, &ctx.message)?.ok_or_else(|| {
        MessagingException::MessageConversion(format!(
            "Cannot convert from [byte[]] to [{}] for {}",
            std::any::type_name::<T>(),
            ctx.message.get_headers()
        ))
    })
}

/// Spring: `DestinationVariableMethodArgumentResolver`.
pub fn resolve_destination_variable<T: FromStr>(
    ctx: &InvocationContext,
    name: &str,
) -> Result<T, MessagingException>
where
    T::Err: std::fmt::Display,
{
    let raw = ctx.destination_variables.get(name).ok_or_else(|| {
        MessagingException::MessageHandling(format!(
            "Missing path template variable '{name}' for method parameter"
        ))
    })?;
    raw.parse::<T>().map_err(|e| {
        MessagingException::MessageHandling(format!(
            "Failed to convert destination variable '{name}' with value '{raw}': {e}"
        ))
    })
}

/// Spring: `HeaderMethodArgumentResolver` (native header first, then the message header).
pub fn resolve_header(ctx: &InvocationContext, name: &str) -> Option<String> {
    let h = ctx.message.get_headers();
    h.first_native_header(name)
        .or_else(|| h.get(name).map(|v| v.to_string()))
}

/// Converts a `@Header` value. Used by generated code: `Option<T>` is optional, `T` required.
pub trait FromHeaderArg: Sized {
    /// Converts.
    fn from_header_arg(name: &str, v: Option<String>) -> Result<Self, MessagingException>;
}

impl<T: FromHeaderArg> FromHeaderArg for Option<T> {
    fn from_header_arg(name: &str, v: Option<String>) -> Result<Self, MessagingException> {
        v.map(|s| T::from_header_arg(name, Some(s))).transpose()
    }
}

macro_rules! header_arg {
    ($($t:ty),*) => {$(
        impl FromHeaderArg for $t {
            fn from_header_arg(name: &str, v: Option<String>) -> Result<Self, MessagingException> {
                let s = v.ok_or_else(|| MessagingException::MessageHandling(format!(
                    "Missing header '{name}' for method parameter type [{}]", stringify!($t))))?;
                s.parse::<$t>().map_err(|e| MessagingException::MessageHandling(format!(
                    "Failed to convert header '{name}' with value '{s}': {e}")))
            }
        }
    )*};
}

header_arg!(String, i32, i64, u32, u64, bool, f64);

// --------------------------------------------------------------------- return values

/// Autoref probe that turns a return value into a [`Reply`]. Used by generated code.
pub struct ReplyProbe<T>(std::marker::PhantomData<fn() -> T>);

impl<T> ReplyProbe<T> {
    /// A probe for the type of `_v`.
    pub fn of(_v: &T) -> Self {
        ReplyProbe(std::marker::PhantomData)
    }
}

/// `()` means no reply.
pub trait ReplyViaUnit<T> {
    /// Converts.
    fn make_reply(&self, v: T) -> Option<Reply>;
}
impl ReplyViaUnit<()> for &&ReplyProbe<()> {
    fn make_reply(&self, _v: ()) -> Option<Reply> {
        None
    }
}

/// `Option<T>`: `None` means no reply.
pub trait ReplyViaOption<T> {
    /// Converts.
    fn make_reply(&self, v: T) -> Option<Reply>;
}
impl<U: Serialize + Send + Sync + 'static> ReplyViaOption<Option<U>> for &ReplyProbe<Option<U>> {
    fn make_reply(&self, v: Option<U>) -> Option<Reply> {
        v.map(Reply::of)
    }
}

/// Any other `serde` value is the reply payload.
pub trait ReplyViaValue<T> {
    /// Converts.
    fn make_reply(&self, v: T) -> Option<Reply>;
}
impl<T: Serialize + Send + Sync + 'static> ReplyViaValue<T> for ReplyProbe<T> {
    fn make_reply(&self, v: T) -> Option<Reply> {
        Some(Reply::of(v))
    }
}

// ----------------------------------------------------------- the annotation handler

struct Mapping {
    condition: DestinationPatternsMessageCondition,
    method: MessageHandlerMethod,
}

/// Spring: `org.springframework.messaging.simp.annotation.support.SimpAnnotationMethodMessageHandler`:
/// dispatches MESSAGE / SUBSCRIBE messages whose destination starts with an application
/// prefix (`/app`) to the best matching `#[message_mapping]` / `#[subscribe_mapping]` method,
/// then sends the return value through the broker template.
pub struct SimpAnnotationMethodMessageHandler {
    destination_prefixes: Vec<String>,
    mappings: Vec<Mapping>,
    matcher: Arc<dyn PathMatcher>,
    converter: Arc<dyn MessageConverter>,
    broker_template: Arc<SimpMessagingTemplate>,
    client_outbound: Arc<dyn MessageChannel>,
    default_destination_prefix: String,
    default_user_destination_prefix: String,
}

impl SimpAnnotationMethodMessageHandler {
    /// A handler for the given controllers.
    pub fn new(
        destination_prefixes: Vec<String>,
        controllers: Vec<Arc<dyn MessageController>>,
        converter: Arc<dyn MessageConverter>,
        broker_template: Arc<SimpMessagingTemplate>,
        client_outbound: Arc<dyn MessageChannel>,
        matcher: Arc<dyn PathMatcher>,
    ) -> Self {
        let mut mappings = Vec::new();
        for c in controllers {
            let type_patterns: Vec<String> = c.type_patterns();
            let tp: Vec<&str> = type_patterns.iter().map(String::as_str).collect();
            let type_cond = DestinationPatternsMessageCondition::with_matcher(&tp, matcher.clone());
            for m in c.message_handler_methods() {
                let mp: Vec<&str> = m.patterns.iter().map(String::as_str).collect();
                let cond = type_cond.combine(&DestinationPatternsMessageCondition::with_matcher(
                    &mp,
                    matcher.clone(),
                ));
                mappings.push(Mapping {
                    condition: cond,
                    method: m,
                });
            }
        }
        SimpAnnotationMethodMessageHandler {
            destination_prefixes,
            mappings,
            matcher,
            converter,
            broker_template,
            client_outbound,
            default_destination_prefix: "/topic".into(),
            default_user_destination_prefix: "/queue".into(),
        }
    }

    /// The registered mappings: `(patterns, method name)`.
    pub fn handler_methods(&self) -> Vec<(Vec<String>, &'static str)> {
        self.mappings
            .iter()
            .map(|m| (m.condition.get_patterns(), m.method.name))
            .collect()
    }

    /// Spring: `getLookupDestination`: the destination without the matching prefix.
    pub fn lookup_destination(&self, destination: &str) -> Option<String> {
        if self.destination_prefixes.is_empty() {
            return Some(destination.to_string());
        }
        self.destination_prefixes
            .iter()
            .find(|p| destination.starts_with(p.as_str()))
            .map(|p| {
                if p.ends_with('/') {
                    destination[p.len() - 1..].to_string()
                } else {
                    destination[p.len()..].to_string()
                }
            })
    }

    /// Spring: `handleMessageInternal`: finds the best match and invokes it. Returns the
    /// future that runs the method and sends its reply, or `None` when nothing matched.
    pub fn dispatch(
        &self,
        message: Message<Bytes>,
    ) -> Option<BoxFuture<Result<(), MessagingException>>> {
        let h = message.get_headers();
        let kind = match SimpMessageHeaderAccessor::message_type_of(h) {
            Some(SimpMessageType::MESSAGE) => MappingKind::Message,
            Some(SimpMessageType::SUBSCRIBE) => MappingKind::Subscribe,
            _ => return None,
        };
        let destination = SimpMessageHeaderAccessor::destination_of(h)?;
        let lookup = self.lookup_destination(&destination)?;
        let mut matches: Vec<(DestinationPatternsMessageCondition, &Mapping)> = self
            .mappings
            .iter()
            .filter(|m| m.method.kind == kind)
            .filter_map(|m| m.condition.matching_for(&lookup).map(|c| (c, m)))
            .collect();
        if matches.is_empty() {
            return None;
        }
        matches.sort_by(|a, b| a.0.compare_for(&b.0, &lookup));
        let (cond, mapping) = &matches[0];
        let best = cond.get_patterns().into_iter().next().unwrap_or_default();
        let vars = self.matcher.extract_uri_template_variables(&best, &lookup);
        // Spring adds `lookupDestination` to the message headers.
        let accessor = SimpMessageHeaderAccessor(
            crate::accessor::MessageHeaderAccessor::get_mutable_accessor(&message),
        );
        accessor.put(
            LOOKUP_DESTINATION_HEADER,
            Some(HeaderValue::Str(lookup.clone())),
        );
        let (payload, _) = message.into_parts();
        let message = Message::new(payload, accessor.get_message_headers());
        let ctx = InvocationContext {
            message: message.clone(),
            destination_variables: vars.clone(),
            converter: self.converter.clone(),
        };
        let invoke = (mapping.method.invoke)(ctx);
        let target = mapping.method.reply.clone();
        let template = self.broker_template.clone();
        let out = self.client_outbound.clone();
        let default_prefix = self.default_destination_prefix.clone();
        let default_user_prefix = self.default_user_destination_prefix.clone();
        let converter = self.converter.clone();
        Some(Box::pin(async move {
            let Some(reply) = invoke.await? else {
                return Ok(());
            };
            let headers = message.get_headers();
            let fill = |d: &str| -> String {
                let mut s = d.to_string();
                for (k, v) in &vars {
                    s = s.replace(&format!("{{{k}}}"), v);
                }
                s
            };
            match (kind, &target) {
                (MappingKind::Subscribe, ReplyTarget::Default) => {
                    // Spring: `SubscriptionMethodReturnValueHandler`: straight to the client.
                    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::MESSAGE);
                    a.set_session_id(SimpMessageHeaderAccessor::session_id_of(headers).as_deref());
                    a.set_subscription_id(
                        SimpMessageHeaderAccessor::subscription_id_of(headers).as_deref(),
                    );
                    a.set_destination(Some(&destination));
                    a.set_leave_mutable(true)?;
                    let m = converter
                        .to_message(&reply.payload(), Some(&a.get_message_headers()))?
                        .ok_or_else(|| {
                            MessagingException::MessageConversion("no converter for reply".into())
                        })?;
                    out.send(m)?;
                }
                (_, ReplyTarget::Default) => {
                    let d = format!("{default_prefix}{lookup}");
                    template.convert_and_send_payload(&d, &reply.payload(), None)?;
                }
                (_, ReplyTarget::SendTo(ds)) => {
                    for d in ds {
                        template.convert_and_send_payload(&fill(d), &reply.payload(), None)?;
                    }
                }
                (_, ReplyTarget::SendToUser(ds)) => {
                    let user = SimpMessageHeaderAccessor::user_of(headers)
                        .map(|u| u.get_name())
                        .or_else(|| SimpMessageHeaderAccessor::session_id_of(headers))
                        .ok_or_else(|| {
                            MessagingException::MessageHandling(
                                "No \"user\" header in message".into(),
                            )
                        })?;
                    let ds = if ds.is_empty() {
                        vec![format!("{default_user_prefix}{lookup}")]
                    } else {
                        ds.clone()
                    };
                    for d in ds {
                        let d = fill(&d);
                        let d = if d.starts_with('/') {
                            d
                        } else {
                            format!("/{d}")
                        };
                        let target = format!(
                            "{}{}{d}",
                            template.get_user_destination_prefix(),
                            user.replace('/', "%2F")
                        );
                        template.convert_and_send_payload(&target, &reply.payload(), None)?;
                    }
                }
            }
            Ok(())
        }))
    }
}

/// Runs a handler future: spawned on the current tokio runtime when there is one, otherwise
/// on a temporary single-thread runtime.
pub fn run_handler_future(
    fut: BoxFuture<Result<(), MessagingException>>,
) -> Result<(), MessagingException> {
    match tokio::runtime::Handle::try_current() {
        Ok(h) => {
            h.spawn(async move {
                if let Err(e) = fut.await {
                    eprintln!("ultrafast-messaging: @MessageMapping method failed: {e}");
                }
            });
            Ok(())
        }
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| MessagingException::Other(e.to_string()))?
            .block_on(fut),
    }
}

impl MessageHandler for SimpAnnotationMethodMessageHandler {
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        match self.dispatch(message) {
            None => Ok(()),
            Some(f) => run_handler_future(f),
        }
    }
}
