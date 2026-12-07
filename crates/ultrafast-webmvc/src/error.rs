//! Framework exceptions and their RFC 9457 rendering. Spring: the exceptions handled by
//! `ResponseEntityExceptionHandler` / `DefaultHandlerExceptionResolver`
//! (`HttpRequestMethodNotSupportedException`, `MissingServletRequestParameterException`, ...),
//! with Spring Boot's `spring.mvc.problemdetails.enabled=true` rendering.

use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus, MediaType, ProblemDetail};

/// Any error a handler, argument resolver or interceptor produces. Exception handlers match
/// on the concrete type with `downcast_ref` (Spring: `@ExceptionHandler(SomeException.class)`).
pub type HandlerError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Spring MVC's own exceptions. Each maps to a status, a problem detail and maybe headers.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MvcError {
    /// Spring: `NoResourceFoundException` (nothing mapped and no static resource).
    #[error("No static resource {path} for request '{uri}'.")]
    NoResourceFound {
        /// The request method.
        method: HttpMethod,
        /// The request URI.
        uri: String,
        /// The resource path (path within the `/**` mapping).
        path: String,
    },
    /// Spring: `HttpRequestMethodNotSupportedException` (405).
    #[error("Request method '{method}' is not supported")]
    MethodNotSupported {
        /// The request method.
        method: HttpMethod,
        /// The methods the matching mappings declare.
        supported: Vec<HttpMethod>,
    },
    /// Spring: `HttpMediaTypeNotSupportedException` (415).
    #[error("Content-Type {} is not supported", content_type.as_deref().unwrap_or("''"))]
    MediaTypeNotSupported {
        /// The request content type as Spring reports it (`None`: unparseable).
        content_type: Option<String>,
        /// The media types that would be accepted.
        supported: Vec<MediaType>,
        /// The request method (`PATCH` also gets `Accept-Patch`).
        method: HttpMethod,
    },
    /// Spring: `HttpMediaTypeNotAcceptableException` (406). Empty `supported` means the
    /// `Accept` header could not be parsed.
    #[error("No acceptable representation")]
    NotAcceptable {
        /// The producible media types.
        supported: Vec<MediaType>,
    },
    /// Spring: `MissingServletRequestParameterException` (400).
    #[error("Required request parameter '{0}' is not present")]
    MissingParameter(String),
    /// Spring: `MissingRequestHeaderException` (400).
    #[error("Required request header '{0}' is not present")]
    MissingHeader(String),
    /// Spring: `MissingRequestCookieException` (400).
    #[error("Required cookie '{0}' is not present")]
    MissingCookie(String),
    /// Spring: `MissingPathVariableException` (500: a mapping/argument mismatch).
    #[error("Required URI template variable '{0}' is not present")]
    MissingPathVariable(String),
    /// Spring: `MethodArgumentTypeMismatchException` (400).
    #[error("Failed to convert '{name}' with value: '{value}'")]
    TypeMismatch {
        /// The parameter name.
        name: String,
        /// The raw value.
        value: String,
    },
    /// Spring: `HttpMessageNotReadableException` (400).
    #[error("HttpMessageNotReadableException: {0}")]
    NotReadable(String),
    /// Spring: `MethodArgumentNotValidException` (400) with the field errors.
    #[error("Validation failed: {}", .0.join("; "))]
    NotValid(Vec<String>),
    /// Spring: `UnsatisfiedServletRequestParameterException` (400).
    #[error("Parameter conditions {0} not met for actual request parameters")]
    UnsatisfiedParams(String),
    /// The request body is larger than `server.max-body-size` (413).
    #[error("Request body exceeds the limit of {0} bytes")]
    PayloadTooLarge(usize),
    /// Spring: `HttpMessageNotWritableException` (500).
    #[error("HttpMessageNotWritableException: {0}")]
    NotWritable(String),
}

impl MvcError {
    /// The response status.
    pub fn status(&self) -> HttpStatus {
        match self {
            MvcError::NoResourceFound { .. } => HttpStatus::NOT_FOUND,
            MvcError::MethodNotSupported { .. } => HttpStatus::METHOD_NOT_ALLOWED,
            MvcError::MediaTypeNotSupported { .. } => HttpStatus::UNSUPPORTED_MEDIA_TYPE,
            MvcError::NotAcceptable { .. } => HttpStatus::NOT_ACCEPTABLE,
            MvcError::MissingPathVariable(_) | MvcError::NotWritable(_) => {
                HttpStatus::INTERNAL_SERVER_ERROR
            }
            MvcError::PayloadTooLarge(_) => HttpStatus::CONTENT_TOO_LARGE,
            _ => HttpStatus::BAD_REQUEST,
        }
    }

    /// The RFC 9457 body. Spring: `ErrorResponse#getBody` of each exception, and
    /// `ResponseEntityExceptionHandler`'s defaults for the ones that are not `ErrorResponse`s.
    pub fn problem_detail(&self) -> ProblemDetail {
        let detail: Option<String> = match self {
            MvcError::NoResourceFound { path, .. } => Some(format!("No static resource {path}.")),
            MvcError::MethodNotSupported { method, .. } => {
                Some(format!("Method '{method}' is not supported."))
            }
            MvcError::MediaTypeNotSupported { content_type, .. } => Some(match content_type {
                Some(ct) => format!("Content-Type '{ct}' is not supported."),
                None => "Could not parse Content-Type.".to_string(),
            }),
            MvcError::NotAcceptable { supported } if supported.is_empty() => {
                Some("Could not parse Accept header.".to_string())
            }
            MvcError::NotAcceptable { supported } => Some(format!(
                "Acceptable representations: [{}].",
                join(supported, ", ")
            )),
            MvcError::MissingParameter(n) => {
                Some(format!("Required parameter '{n}' is not present."))
            }
            MvcError::MissingHeader(n) => Some(format!("Required header '{n}' is not present.")),
            MvcError::MissingCookie(n) => Some(format!("Required cookie '{n}' is not present.")),
            MvcError::MissingPathVariable(n) => {
                Some(format!("Required path variable '{n}' is not present."))
            }
            MvcError::TypeMismatch { name, value } => {
                Some(format!("Failed to convert '{name}' with value: '{value}'"))
            }
            MvcError::NotReadable(_) => Some("Failed to read request".to_string()),
            MvcError::NotValid(_) => Some("Invalid request content.".to_string()),
            MvcError::UnsatisfiedParams(_) => Some("Invalid request parameters.".to_string()),
            MvcError::PayloadTooLarge(limit) => {
                Some(format!("Request body exceeds the limit of {limit} bytes."))
            }
            MvcError::NotWritable(_) => Some("Failed to write request".to_string()),
        };
        match detail {
            Some(d) => ProblemDetail::for_status_and_detail(self.status(), &d),
            None => ProblemDetail::for_status(self.status()),
        }
    }

    /// Extra response headers. Spring: `ErrorResponse#getHeaders`.
    pub fn headers(&self) -> HttpHeaders {
        let mut h = HttpHeaders::new();
        match self {
            MvcError::MethodNotSupported { supported, .. } if !supported.is_empty() => {
                h.set_allow(supported);
            }
            MvcError::MediaTypeNotSupported {
                supported, method, ..
            } if !supported.is_empty() => {
                h.set(HttpHeaders::ACCEPT, join(supported, ", "));
                if *method == HttpMethod::PATCH {
                    h.set("Accept-Patch", join(supported, ", "));
                }
            }
            MvcError::NotAcceptable { supported } if !supported.is_empty() => {
                h.set(HttpHeaders::ACCEPT, join(supported, ", "));
            }
            _ => {}
        }
        h
    }
}

fn join(types: &[MediaType], sep: &str) -> String {
    types
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(sep)
}

/// An error returned with a fixed status and optional problem detail. Spring:
/// `ResponseStatusException` / `ErrorResponseException`.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{status} {}", reason.as_deref().unwrap_or(""))]
pub struct ResponseStatusError {
    /// The status to send.
    pub status: HttpStatus,
    /// Optional reason, used as the problem detail.
    pub reason: Option<String>,
}

impl ResponseStatusError {
    /// Spring: `new ResponseStatusException(status, reason)`.
    pub fn new(status: HttpStatus, reason: Option<&str>) -> Self {
        ResponseStatusError {
            status,
            reason: reason.map(str::to_string),
        }
    }
    /// The problem detail (`detail` = reason).
    pub fn problem_detail(&self) -> ProblemDetail {
        match &self.reason {
            Some(r) => ProblemDetail::for_status_and_detail(self.status, r),
            None => ProblemDetail::for_status(self.status),
        }
    }
}

/// Finds an error of type `E` in `err` or its `source()` chain (Spring's
/// `ExceptionHandlerExceptionResolver` also matches causes).
pub fn find_cause<E: std::error::Error + 'static>(err: &HandlerError) -> Option<&E> {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(err.as_ref());
    while let Some(e) = cur {
        if let Some(found) = e.downcast_ref::<E>() {
            return Some(found);
        }
        cur = e.source();
    }
    None
}
