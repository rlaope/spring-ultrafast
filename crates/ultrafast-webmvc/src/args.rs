//! Handler method argument resolution. Spring: `HandlerMethodArgumentResolver`s
//! (`PathVariableMethodArgumentResolver`, `RequestParamMethodArgumentResolver`,
//! `RequestHeaderMethodArgumentResolver`, `ServletCookieValueMethodArgumentResolver`,
//! `RequestResponseBodyMethodProcessor`) plus `@Valid` handling.
//!
//! The controller macros call these helpers; they are public so hand-written handlers can use
//! them too. Each returns a [`HandlerError`] that holds an [`MvcError`], so the usual
//! exception resolution (and `#[exception_handler(MvcError)]`) applies.

use std::str::FromStr;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use ultrafast_web::codec::ReadError;
use ultrafast_web::{HttpMessageCodecs, MediaType};

use crate::error::{HandlerError, MvcError};
use crate::reply::body_kind;
use crate::request::Request;

/// Everything a handler invocation can read: the request and the configured codecs.
/// Spring: `NativeWebRequest` + the adapter's message converters.
pub struct Invocation {
    /// The request (path variables already extracted).
    pub request: Arc<Request>,
    /// The message codecs for `#[request_body]`.
    pub codecs: Arc<HttpMessageCodecs>,
}

impl Invocation {
    /// A new invocation.
    pub fn new(request: Arc<Request>, codecs: Arc<HttpMessageCodecs>) -> Self {
        Invocation { request, codecs }
    }
}

fn convert<T: FromStr>(name: &str, raw: &str) -> Result<T, HandlerError> {
    raw.parse::<T>().map_err(|_| {
        MvcError::TypeMismatch {
            name: name.to_string(),
            value: raw.to_string(),
        }
        .into()
    })
}

/// Spring's `AbstractNamedValueMethodArgumentResolver#resolveArgument`: an empty value takes
/// the default; an empty value without a default converts to "missing" for non-text types.
fn named_value<T: FromStr + 'static>(
    name: &str,
    raw: Option<&str>,
    default: Option<&str>,
) -> Result<Option<T>, HandlerError> {
    let raw = match (raw, default) {
        (None, d) => d,
        (Some(""), Some(d)) => Some(d),
        (Some(v), _) => Some(v),
    };
    match raw {
        None => Ok(None),
        Some("") if body_kind::<T>() != ultrafast_web::BodyKind::Text => Ok(None),
        Some(v) => convert::<T>(name, v).map(Some),
    }
}

/// `#[path_variable] x: T`. Spring: `@PathVariable`.
pub fn path_variable<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
) -> Result<T, HandlerError> {
    path_variable_opt(inv, name)?
        .ok_or_else(|| MvcError::MissingPathVariable(name.to_string()).into())
}

/// `#[path_variable] x: Option<T>` or `required = false`.
pub fn path_variable_opt<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
) -> Result<Option<T>, HandlerError> {
    named_value(name, inv.request.path_variable(name), None)
}

/// `#[request_param] x: T`. Spring: `@RequestParam` (required unless a default is given).
pub fn request_param<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<T, HandlerError> {
    request_param_opt(inv, name, default)?
        .ok_or_else(|| MvcError::MissingParameter(name.to_string()).into())
}

/// `#[request_param] x: Option<T>` or `required = false`.
pub fn request_param_opt<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<Option<T>, HandlerError> {
    named_value(name, inv.request.param(name), default)
}

/// `#[request_param] x: Vec<T>` (every value; empty when absent and not required).
pub fn request_param_vec<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    required: bool,
) -> Result<Vec<T>, HandlerError> {
    match inv.request.param_values(name) {
        None if required => Err(MvcError::MissingParameter(name.to_string()).into()),
        None => Ok(Vec::new()),
        Some(vs) => vs.iter().map(|v| convert::<T>(name, v)).collect(),
    }
}

/// `#[request_header] x: T`. Spring: `@RequestHeader`.
pub fn request_header<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<T, HandlerError> {
    request_header_opt(inv, name, default)?
        .ok_or_else(|| MvcError::MissingHeader(name.to_string()).into())
}

/// `#[request_header] x: Option<T>` or `required = false`.
pub fn request_header_opt<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<Option<T>, HandlerError> {
    named_value(name, inv.request.header(name), default)
}

/// `#[cookie_value] x: T`. Spring: `@CookieValue`.
pub fn cookie_value<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<T, HandlerError> {
    cookie_value_opt(inv, name, default)?
        .ok_or_else(|| MvcError::MissingCookie(name.to_string()).into())
}

/// `#[cookie_value] x: Option<T>` or `required = false`.
pub fn cookie_value_opt<T: FromStr + 'static>(
    inv: &Invocation,
    name: &str,
    default: Option<&str>,
) -> Result<Option<T>, HandlerError> {
    named_value(name, inv.request.cookie(name), default)
}

/// The `Content-Type` as Spring MVC sees it behind Spring Boot's `CharacterEncodingFilter`
/// (request encoding forced to UTF-8, so a type without `charset` gets `charset=UTF-8`).
fn effective_content_type(ct: &MediaType) -> MediaType {
    if ct.get_charset().is_some() {
        return ct.clone();
    }
    let mut params: Vec<(&str, &str)> = ct
        .get_parameters()
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    params.push(("charset", "UTF-8"));
    MediaType::with_params(ct.get_type(), ct.get_subtype(), &params).unwrap_or_else(|_| ct.clone())
}

/// `#[request_body] x: T` / `Option<T>`. Spring: `RequestResponseBodyMethodProcessor` +
/// `AbstractMessageConverterMethodArgumentResolver#readWithMessageConverters`:
/// no codec for the content type is a 415, an empty body is "Required request body is
/// missing" (400) unless `required = false`, a codec failure is a 400.
pub fn request_body<T: DeserializeOwned + 'static>(
    inv: &Invocation,
    required: bool,
) -> Result<Option<T>, HandlerError> {
    let req = &inv.request;
    let kind = body_kind::<T>();
    let (ct, no_content_type) = match req.content_type() {
        Ok(Some(ct)) => (effective_content_type(&ct), false),
        Ok(None) => (MediaType::application_octet_stream(), true),
        Err(_) => {
            return Err(MvcError::MediaTypeNotSupported {
                content_type: None,
                supported: inv.codecs.readable_media_types(kind),
                method: req.method().clone(),
            }
            .into());
        }
    };
    let body = req.body();
    if inv.codecs.reader(kind, Some(&ct)).is_none() {
        if no_content_type && body.is_empty() {
            return missing_body(required);
        }
        return Err(MvcError::MediaTypeNotSupported {
            content_type: Some(ct.to_string()),
            supported: inv.codecs.readable_media_types(kind),
            method: req.method().clone(),
        }
        .into());
    }
    if body.is_empty() {
        return missing_body(required);
    }
    match inv.codecs.read::<T>(kind, body, Some(&ct)) {
        Ok(v) => Ok(Some(v)),
        Err(ReadError::UnsupportedMediaType(_)) => Err(MvcError::MediaTypeNotSupported {
            content_type: Some(ct.to_string()),
            supported: inv.codecs.readable_media_types(kind),
            method: req.method().clone(),
        }
        .into()),
        Err(ReadError::Codec(e)) => Err(MvcError::NotReadable(e.to_string()).into()),
    }
}

fn missing_body<T>(required: bool) -> Result<Option<T>, HandlerError> {
    if required {
        Err(MvcError::NotReadable("Required request body is missing".to_string()).into())
    } else {
        Ok(None)
    }
}

/// `#[valid]`: runs `validator` and turns violations into `MethodArgumentNotValidException`
/// (400, "Invalid request content.").
pub fn validate<T: validator::Validate>(value: &T) -> Result<(), HandlerError> {
    value.validate().map_err(|errors| {
        let mut out: Vec<String> = Vec::new();
        for (field, errs) in errors.field_errors() {
            for e in errs {
                out.push(format!("{field}: {}", e.code));
            }
        }
        out.sort();
        MvcError::NotValid(out).into()
    })
}

/// `#[valid]` on an optional argument.
pub fn validate_opt<T: validator::Validate>(value: &Option<T>) -> Result<(), HandlerError> {
    match value {
        Some(v) => validate(v),
        None => Ok(()),
    }
}

/// A handler argument built from the request. Spring: a custom
/// `HandlerMethodArgumentResolver`. Implement it for your own types; parameters without a web
/// attribute whose type implements this trait are resolved with it.
pub trait FromRequest: Sized {
    /// Resolves the argument.
    fn from_request(inv: &Invocation) -> Result<Self, HandlerError>;
}

/// All query parameters bound into a `serde` type. Spring: a `@ModelAttribute` bound from
/// request parameters; a binding failure is a 400 like `MethodArgumentNotValidException`.
#[derive(Debug, Clone, PartialEq)]
pub struct Query<T>(pub T);

impl<T: DeserializeOwned> FromRequest for Query<T> {
    fn from_request(inv: &Invocation) -> Result<Self, HandlerError> {
        let q = inv.request.query().unwrap_or("");
        serde_urlencoded::from_str::<T>(q)
            .map(Query)
            .map_err(|e| MvcError::NotValid(vec![e.to_string()]).into())
    }
}

impl<T> std::ops::Deref for Query<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl FromRequest for ultrafast_web::HttpHeaders {
    fn from_request(inv: &Invocation) -> Result<Self, HandlerError> {
        Ok(inv.request.headers().clone())
    }
}

impl FromRequest for Arc<Request> {
    fn from_request(inv: &Invocation) -> Result<Self, HandlerError> {
        Ok(inv.request.clone())
    }
}
