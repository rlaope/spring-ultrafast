//! Messages. Spring: `Message`, `GenericMessage`, `MessageBuilder`.

use std::fmt;

use bytes::Bytes;

use crate::accessor::MessageHeaderAccessor;
use crate::error::MessagingException;
use crate::headers::{HeaderValue, MessageHeaders};

/// Spring: `org.springframework.messaging.Message<T>` (implemented like `GenericMessage`):
/// a payload plus immutable [`MessageHeaders`]. Cloning is cheap when `T` is (`Bytes`,
/// `Arc<..>`); the headers are shared.
///
/// Channels and brokers move `Message<Bytes>` (the serialized form). Typed payloads
/// (`Message<String>`, `Message<MyDto>`) appear at the edges and are converted by a
/// [`crate::converter::MessageConverter`].
#[derive(Clone)]
pub struct Message<T> {
    payload: T,
    headers: MessageHeaders,
}

impl<T> Message<T> {
    /// Spring: `new GenericMessage<>(payload, headers)` — keeps this exact header instance.
    pub fn new(payload: T, headers: MessageHeaders) -> Self {
        Message { payload, headers }
    }

    /// Spring: `new GenericMessage<>(payload)` — fresh headers with `id` and `timestamp`.
    pub fn of(payload: T) -> Self {
        Message::new(payload, MessageHeaders::empty())
    }

    /// Spring: `getPayload`.
    pub fn get_payload(&self) -> &T {
        &self.payload
    }

    /// Spring: `getHeaders`.
    pub fn get_headers(&self) -> &MessageHeaders {
        &self.headers
    }

    /// Splits the message into payload and headers.
    pub fn into_parts(self) -> (T, MessageHeaders) {
        (self.payload, self.headers)
    }

    /// The same headers with another payload.
    pub fn map_payload<U>(self, f: impl FnOnce(T) -> U) -> Message<U> {
        Message {
            payload: f(self.payload),
            headers: self.headers,
        }
    }
}

impl Message<Bytes> {
    /// The payload as UTF-8 text (lossy).
    pub fn payload_str(&self) -> String {
        String::from_utf8_lossy(&self.payload).into_owned()
    }
}

impl<T: PartialEq> PartialEq for Message<T> {
    /// Spring: `GenericMessage#equals` (payload and headers).
    fn eq(&self, other: &Self) -> bool {
        self.payload == other.payload && self.headers == other.headers
    }
}

impl<T: fmt::Debug> fmt::Debug for Message<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "GenericMessage [payload={:?}, headers={}]",
            self.payload, self.headers
        )
    }
}

/// Spring: `org.springframework.messaging.support.MessageBuilder`.
pub struct MessageBuilder<T> {
    payload: T,
    provided: Option<Message<T>>,
    accessor: MessageHeaderAccessor,
}

impl<T: Clone> MessageBuilder<T> {
    /// Spring: `MessageBuilder.withPayload(payload)`.
    pub fn with_payload(payload: T) -> Self {
        MessageBuilder {
            payload,
            provided: None,
            accessor: MessageHeaderAccessor::new(),
        }
    }

    /// Spring: `MessageBuilder.fromMessage(message)`: the result is the same message when no
    /// header was modified.
    pub fn from_message(message: &Message<T>) -> Self {
        MessageBuilder {
            payload: message.get_payload().clone(),
            provided: Some(message.clone()),
            accessor: MessageHeaderAccessor::from_headers(message.get_headers()),
        }
    }

    /// Spring: `MessageBuilder.createMessage(payload, headers)`: a message that uses this
    /// exact header instance (so `MessageHeaderAccessor::get_accessor` finds its accessor).
    pub fn create_message(payload: T, headers: MessageHeaders) -> Message<T> {
        Message::new(payload, headers)
    }

    /// Spring: `setHeaders(accessor)`: build with this (shared) accessor.
    pub fn set_headers(mut self, accessor: &MessageHeaderAccessor) -> Self {
        self.accessor = accessor.clone();
        self
    }

    /// Spring: `setHeader(name, value)`. `Err` for `id`/`timestamp` (read-only) and for a
    /// `replyChannel`/`errorChannel` that is not a channel or a string.
    pub fn set_header(
        self,
        name: &str,
        value: impl Into<HeaderValue>,
    ) -> Result<Self, MessagingException> {
        self.accessor.set_header(name, Some(value.into()))?;
        Ok(self)
    }

    /// Spring: `setHeader(name, value)` with a nullable value; `None` removes the header.
    pub fn set_header_value(
        self,
        name: &str,
        value: Option<HeaderValue>,
    ) -> Result<Self, MessagingException> {
        self.accessor.set_header(name, value)?;
        Ok(self)
    }

    /// Spring: `setHeaderIfAbsent`.
    pub fn set_header_if_absent(
        self,
        name: &str,
        value: impl Into<HeaderValue>,
    ) -> Result<Self, MessagingException> {
        self.accessor.set_header_if_absent(name, value.into())?;
        Ok(self)
    }

    /// Spring: `removeHeader`.
    pub fn remove_header(self, name: &str) -> Self {
        self.accessor.remove_header(name);
        self
    }

    /// Spring: `removeHeaders(patterns...)` (`*` wildcards).
    pub fn remove_headers(self, patterns: &[&str]) -> Self {
        self.accessor.remove_headers(patterns);
        self
    }

    /// Spring: `copyHeaders(map)` (read-only headers are skipped).
    pub fn copy_headers<I, K>(self, headers: I) -> Result<Self, MessagingException>
    where
        I: IntoIterator<Item = (K, HeaderValue)>,
        K: AsRef<str>,
    {
        self.accessor.copy_headers(headers)?;
        Ok(self)
    }

    /// Spring: `copyHeadersIfAbsent(map)`.
    pub fn copy_headers_if_absent<I, K>(self, headers: I) -> Result<Self, MessagingException>
    where
        I: IntoIterator<Item = (K, HeaderValue)>,
        K: AsRef<str>,
    {
        self.accessor.copy_headers_if_absent(headers)?;
        Ok(self)
    }

    /// Spring: `build()`.
    pub fn build(&self) -> Message<T> {
        if let Some(p) = &self.provided {
            if !self.accessor.is_modified() {
                return p.clone();
            }
        }
        Message::new(self.payload.clone(), self.accessor.to_message_headers())
    }
}
