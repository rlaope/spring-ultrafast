//! Errors of the reactive stack. Spring: `org.springframework.web.server.ResponseStatusException`
//! and its subclasses (`ServerWebInputException`, `UnsupportedMediaTypeStatusException`,
//! `NotAcceptableStatusException`, `MethodNotAllowedException`).

use ultrafast_web::{HttpStatus, HttpStatusCode};

/// Any error a handler, filter or body decoder produces. Handlers match on the concrete type
/// with `downcast_ref` (Spring: `onErrorResume(SomeException.class, ..)`).
pub type HandlerError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Which `ResponseStatusException` subclass an error stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseStatusKind {
    /// Spring: `ResponseStatusException` itself.
    Generic,
    /// Spring: `ServerWebInputException` (400: bad path variable, parameter or body).
    ServerWebInput,
    /// Spring: `UnsupportedMediaTypeStatusException` (415).
    UnsupportedMediaType,
    /// Spring: `NotAcceptableStatusException` (406).
    NotAcceptable,
    /// Spring: `MethodNotAllowedException` (405).
    MethodNotAllowed,
}

/// An error that carries an HTTP status. Spring: `ResponseStatusException`.
///
/// `Display` matches Spring's `getMessage()`: `404 NOT_FOUND "reason"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseStatusException {
    status: HttpStatusCode,
    reason: Option<String>,
    kind: ResponseStatusKind,
}

impl ResponseStatusException {
    /// Spring: `new ResponseStatusException(status)` / `(status, reason)`.
    pub fn new(status: impl Into<HttpStatusCode>, reason: Option<&str>) -> Self {
        ResponseStatusException {
            status: status.into(),
            reason: reason.map(str::to_string),
            kind: ResponseStatusKind::Generic,
        }
    }

    /// Spring: `ServerWebInputException` (400).
    pub fn server_web_input(reason: &str) -> Self {
        ResponseStatusException {
            status: HttpStatus::BAD_REQUEST.into(),
            reason: Some(reason.to_string()),
            kind: ResponseStatusKind::ServerWebInput,
        }
    }

    /// Spring: `UnsupportedMediaTypeStatusException` (415).
    pub fn unsupported_media_type(reason: &str) -> Self {
        ResponseStatusException {
            status: HttpStatus::UNSUPPORTED_MEDIA_TYPE.into(),
            reason: Some(reason.to_string()),
            kind: ResponseStatusKind::UnsupportedMediaType,
        }
    }

    /// Spring: `NotAcceptableStatusException` (406).
    pub fn not_acceptable(reason: &str) -> Self {
        ResponseStatusException {
            status: HttpStatus::NOT_ACCEPTABLE.into(),
            reason: Some(reason.to_string()),
            kind: ResponseStatusKind::NotAcceptable,
        }
    }

    /// Spring: `getStatusCode`.
    pub fn status_code(&self) -> HttpStatusCode {
        self.status
    }

    /// Spring: `getReason`.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The Spring subclass this error stands for.
    pub fn kind(&self) -> ResponseStatusKind {
        self.kind
    }
}

impl std::fmt::Display for ResponseStatusException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.status.status() {
            Some(s) => write!(f, "{} {}", s.value(), s.name())?,
            None => write!(f, "{}", self.status.value())?,
        }
        if let Some(r) = &self.reason {
            write!(f, " \"{r}\"")?;
        }
        Ok(())
    }
}

impl std::error::Error for ResponseStatusException {}

/// Spring's `IllegalArgumentException` / `IllegalStateException` for API misuse that Spring
/// reports at runtime (unknown path variable, invalid header characters, ...).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IllegalArgument {
    /// Spring: `IllegalArgumentException`.
    #[error("IllegalArgumentException: {0}")]
    Argument(String),
    /// Spring: `IllegalStateException`.
    #[error("IllegalStateException: {0}")]
    State(String),
}

/// Finds an error of type `E` in `err` or its `source()` chain.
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
