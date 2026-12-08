//! JMS errors. Spring: `org.springframework.jms.JmsException` and subclasses, plus the
//! `jakarta.jms.JMSException` family that the header mapper swallows.

use ultrafast_messaging::MessagingException;

/// Spring: `JmsException` and its subclasses.
#[derive(Debug, Clone, thiserror::Error)]
pub enum JmsError {
    /// `IllegalStateException`.
    #[error("IllegalStateException: {0}")]
    IllegalState(String),
    /// `IllegalArgumentException`.
    #[error("IllegalArgumentException: {0}")]
    IllegalArgument(String),
    /// `MessageConversionException`.
    #[error("MessageConversionException: {0}")]
    MessageConversion(String),
    /// `DestinationResolutionException` / `InvalidDestinationException`.
    #[error("DestinationResolutionException: {0}")]
    DestinationResolution(String),
    /// `MessageNotReadableException`.
    #[error("MessageNotReadableException: {0}")]
    MessageNotReadable(String),
    /// `MessageNotWriteableException`.
    #[error("MessageNotWriteableException: {0}")]
    MessageNotWriteable(String),
    /// `JMSException`: a property of a message could not be read or written.
    #[error("JMSException: {0}")]
    Jms(String),
    /// `UncategorizedJmsException`: the broker failed.
    #[error("UncategorizedJmsException: {0}")]
    Broker(String),
}

impl From<MessagingException> for JmsError {
    fn from(e: MessagingException) -> Self {
        match e {
            MessagingException::MessageConversion(m) => JmsError::MessageConversion(m),
            MessagingException::IllegalArgument(m) => JmsError::IllegalArgument(m),
            MessagingException::IllegalState(m) => JmsError::IllegalState(m),
            other => JmsError::Broker(other.to_string()),
        }
    }
}

impl From<JmsError> for MessagingException {
    /// Spring: `JmsMessagingTemplate#convertJmsException`.
    fn from(e: JmsError) -> Self {
        match e {
            JmsError::MessageConversion(m) => MessagingException::MessageConversion(m),
            JmsError::IllegalArgument(m) => MessagingException::IllegalArgument(m),
            JmsError::IllegalState(m) => MessagingException::IllegalState(m),
            other => MessagingException::Other(other.to_string()),
        }
    }
}
