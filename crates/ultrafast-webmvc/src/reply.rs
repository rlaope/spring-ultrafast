//! Handler return values. Spring: `HandlerMethodReturnValueHandler`s
//! (`RequestResponseBodyMethodProcessor`, `HttpEntityMethodProcessor`, `ModelAndView`).
//!
//! A handler may return `String` / `&'static str` (text), `()` (empty `200`), any `serde`
//! value (JSON via the codecs), [`ResponseEntity`], [`ProblemDetail`], [`ModelAndView`],
//! [`Reply`], or `Result<one of those, E>` where `E` converts into [`HandlerError`].

use std::any::TypeId;
use std::marker::PhantomData;

use bytes::Bytes;
use serde::Serialize;
use ultrafast_web::{
    BodyKind, HttpHeaders, HttpStatus, HttpStatusCode, MediaType, ProblemDetail, ResponseEntity,
};

use crate::error::HandlerError;

/// A type-erased response body value.
pub type BodyValue = Box<dyn erased_serde::Serialize + Send + Sync>;

/// The body of a [`Reply`].
pub enum ReplyBody {
    /// No body (Spring: `void`, `ResponseEntity` without body).
    None,
    /// A value written by a codec after content negotiation.
    Value {
        /// The value.
        value: BodyValue,
        /// Text (`String`) or object.
        kind: BodyKind,
    },
    /// An RFC 9457 body, written as `application/problem+json`.
    Problem(ProblemDetail),
    /// Raw bytes with an optional content type (static resources, custom writers).
    Bytes {
        /// The bytes.
        bytes: Bytes,
        /// The `Content-Type` to send.
        content_type: Option<MediaType>,
    },
    /// A view to render with a [`ViewResolver`].
    View(ModelAndView),
}

impl std::fmt::Debug for ReplyBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplyBody::None => write!(f, "None"),
            ReplyBody::Value { kind, .. } => write!(f, "Value({kind:?})"),
            ReplyBody::Problem(p) => write!(f, "Problem({p:?})"),
            ReplyBody::Bytes {
                bytes,
                content_type,
            } => {
                write!(f, "Bytes({} bytes, {content_type:?})", bytes.len())
            }
            ReplyBody::View(v) => write!(f, "View({:?})", v.view_name),
        }
    }
}

/// What a handler produced: an optional status (default `200`, or the method's
/// `#[response_status]`), headers and a body.
#[derive(Debug)]
pub struct Reply {
    /// Explicit status (`None`: use the handler default).
    pub status: Option<HttpStatusCode>,
    /// Headers to add.
    pub headers: HttpHeaders,
    /// The body.
    pub body: ReplyBody,
}

impl Reply {
    /// An empty reply.
    pub fn empty() -> Reply {
        Reply {
            status: None,
            headers: HttpHeaders::new(),
            body: ReplyBody::None,
        }
    }
    /// A `serde` value written through the codecs (text for `String`, otherwise object).
    pub fn value<T: Serialize + Send + Sync + 'static>(value: T) -> Reply {
        Reply {
            status: None,
            headers: HttpHeaders::new(),
            body: ReplyBody::Value {
                kind: body_kind::<T>(),
                value: Box::new(value),
            },
        }
    }
    /// A problem detail with its status.
    pub fn problem(p: ProblemDetail) -> Reply {
        let status = HttpStatusCode::from(p.get_status());
        Reply {
            status: Some(status),
            headers: HttpHeaders::new(),
            body: ReplyBody::Problem(p),
        }
    }
    /// Raw bytes.
    pub fn bytes(bytes: impl Into<Bytes>, content_type: Option<MediaType>) -> Reply {
        Reply {
            status: None,
            headers: HttpHeaders::new(),
            body: ReplyBody::Bytes {
                bytes: bytes.into(),
                content_type,
            },
        }
    }
    /// Sets the status.
    pub fn with_status(mut self, status: impl Into<HttpStatusCode>) -> Reply {
        self.status = Some(status.into());
        self
    }
    /// Adds a header.
    pub fn with_header(mut self, name: &str, value: impl Into<String>) -> Reply {
        self.headers.add(name, value);
        self
    }
}

/// `Text` for `String` / `&'static str`, `Object` for everything else. Spring picks the
/// `StringHttpMessageConverter` for `String` the same way (by declared type).
pub fn body_kind<T: ?Sized + 'static>() -> BodyKind {
    let t = TypeId::of::<T>();
    if t == TypeId::of::<String>() || t == TypeId::of::<&'static str>() || t == TypeId::of::<str>()
    {
        BodyKind::Text
    } else {
        BodyKind::Object
    }
}

/// Conversion of a handler return value. Implemented for the framework types; any other
/// `Serialize` type is accepted by the controller macros through [`ReplyProbe`].
pub trait IntoReply {
    /// Converts into a reply or an error for exception resolution.
    fn into_reply(self) -> Result<Reply, HandlerError>;
}

impl IntoReply for Reply {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(self)
    }
}
impl IntoReply for () {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply::empty())
    }
}
impl IntoReply for String {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply::value(self))
    }
}
impl IntoReply for &'static str {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply::value(self.to_string()))
    }
}
impl IntoReply for ProblemDetail {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply::problem(self))
    }
}
impl IntoReply for ModelAndView {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply {
            status: self.status,
            headers: HttpHeaders::new(),
            body: ReplyBody::View(self),
        })
    }
}
impl IntoReply for HttpStatus {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        Ok(Reply::empty().with_status(self))
    }
}
impl<T: Serialize + Send + Sync + 'static> IntoReply for ResponseEntity<T> {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        let (status, headers, body) = self.into_parts();
        let body = match body {
            None => ReplyBody::None,
            Some(v) => {
                // Spring: a ResponseEntity<ProblemDetail> keeps the problem rendering.
                let any: &dyn std::any::Any = &v;
                match any.downcast_ref::<ProblemDetail>() {
                    Some(p) => ReplyBody::Problem(p.clone()),
                    None => ReplyBody::Value {
                        kind: body_kind::<T>(),
                        value: Box::new(v),
                    },
                }
            }
        };
        Ok(Reply {
            status: Some(status),
            headers,
            body,
        })
    }
}
impl<T: IntoReply, E: Into<HandlerError>> IntoReply for Result<T, E> {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        match self {
            Ok(v) => v.into_reply(),
            Err(e) => Err(e.into()),
        }
    }
}

/// Autoref-specialization probe used by the controller macros: picks [`IntoReply`] when the
/// type implements it, else treats the value as a `serde` body.
pub struct ReplyProbe<T>(PhantomData<fn() -> T>);

impl<T> ReplyProbe<T> {
    /// A probe for the type of `_v`.
    pub fn of(_v: &T) -> Self {
        ReplyProbe(PhantomData)
    }
}

/// First choice of [`ReplyProbe`].
pub trait ReplyViaInto<T> {
    /// Converts with [`IntoReply`].
    fn reply(&self, v: T) -> Result<Reply, HandlerError>;
}
impl<T: IntoReply> ReplyViaInto<T> for &ReplyProbe<T> {
    fn reply(&self, v: T) -> Result<Reply, HandlerError> {
        v.into_reply()
    }
}

/// Fallback of [`ReplyProbe`].
pub trait ReplyViaSerialize<T> {
    /// Converts a `serde` value.
    fn reply(&self, v: T) -> Result<Reply, HandlerError>;
}
impl<T: Serialize + Send + Sync + 'static> ReplyViaSerialize<T> for ReplyProbe<T> {
    fn reply(&self, v: T) -> Result<Reply, HandlerError> {
        Ok(Reply::value(v))
    }
}

/// A view name and model. Spring: `ModelAndView`.
#[derive(Debug, Clone, Default)]
pub struct ModelAndView {
    /// The logical view name (`redirect:` sends a redirect).
    pub view_name: String,
    /// The model attributes.
    pub model: serde_json::Map<String, serde_json::Value>,
    /// Response status.
    pub status: Option<HttpStatusCode>,
}

impl ModelAndView {
    /// Spring: `new ModelAndView(viewName)`.
    pub fn new(view_name: &str) -> Self {
        ModelAndView {
            view_name: view_name.to_string(),
            ..Default::default()
        }
    }
    /// Spring: `addObject(name, value)`.
    pub fn add_object(mut self, name: &str, value: impl Serialize) -> Self {
        self.model.insert(
            name.to_string(),
            serde_json::to_value(value).unwrap_or(serde_json::Value::Null),
        );
        self
    }
}

/// A rendered view. Spring: `View#render` output.
#[derive(Debug, Clone)]
pub struct RenderedView {
    /// The body.
    pub body: Bytes,
    /// The content type (Spring's `View#getContentType`, default `text/html;charset=UTF-8`).
    pub content_type: MediaType,
}

/// Resolves and renders view names. Spring: `ViewResolver` + `View`. Register a bean that
/// `provides(dyn ViewResolver)`; resolvers are asked in order and the first `Some` wins.
pub trait ViewResolver: Send + Sync {
    /// Renders `mav`, or `None` when this resolver does not know the view.
    fn render(
        &self,
        mav: &ModelAndView,
        req: &crate::Request,
    ) -> Option<Result<RenderedView, HandlerError>>;
}
