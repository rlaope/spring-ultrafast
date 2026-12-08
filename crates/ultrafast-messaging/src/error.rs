//! Messaging errors. Spring: `MessagingException` and its subclasses.

use std::sync::Arc;

/// A boxed error that can cross threads.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Spring: `org.springframework.messaging.MessagingException` and the exceptions of the
/// messaging stack. `Display` starts with the Spring exception name.
#[derive(Debug, Clone, thiserror::Error)]
pub enum MessagingException {
    /// Spring: `IllegalArgumentException` raised by an assertion.
    #[error("IllegalArgumentException: {0}")]
    IllegalArgument(String),
    /// Spring: `IllegalStateException` raised by an assertion.
    #[error("IllegalStateException: {0}")]
    IllegalState(String),
    /// Spring: `org.springframework.messaging.simp.stomp.StompConversionException`.
    #[error("StompConversionException: {0}")]
    StompConversion(String),
    /// Spring: `org.springframework.util.InvalidMimeTypeException`.
    #[error("InvalidMimeTypeException: {0}")]
    InvalidMimeType(String),
    /// Spring: `org.springframework.messaging.converter.MessageConversionException`.
    #[error("MessageConversionException: {0}")]
    MessageConversion(String),
    /// Spring: `org.springframework.messaging.MessageDeliveryException` (the cause is kept).
    #[error("MessageDeliveryException: {message}")]
    MessageDelivery {
        /// Description.
        message: String,
        /// The failure that caused it, if any.
        cause: Option<Arc<MessagingException>>,
    },
    /// Spring: `MessageHandlingException`: a `@MessageMapping` method failed or one of its
    /// arguments could not be resolved.
    #[error("MessageHandlingException: {0}")]
    MessageHandling(String),
    /// Any other failure (Spring: a `RuntimeException` thrown by a handler).
    #[error("{0}")]
    Other(String),
}

impl MessagingException {
    /// Spring: `MessageDeliveryException(message, cause)`.
    pub fn delivery(message: impl Into<String>, cause: Option<MessagingException>) -> Self {
        MessagingException::MessageDelivery {
            message: message.into(),
            cause: cause.map(Arc::new),
        }
    }

    /// The cause of a `MessageDeliveryException`.
    pub fn cause(&self) -> Option<&MessagingException> {
        match self {
            MessagingException::MessageDelivery { cause, .. } => cause.as_deref(),
            _ => None,
        }
    }
}

/// Spring: `Assert.isTrue` / `Assert.notNull`.
pub(crate) fn illegal_argument(msg: impl Into<String>) -> MessagingException {
    MessagingException::IllegalArgument(msg.into())
}

/// Spring: `Assert.state`.
pub(crate) fn illegal_state(msg: impl Into<String>) -> MessagingException {
    MessagingException::IllegalState(msg.into())
}
