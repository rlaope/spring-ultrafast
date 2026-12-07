//! Server-sent events. Spring: `org.springframework.http.codec.ServerSentEvent` and the
//! encoding of `ServerSentEventHttpMessageWriter` / decoding of
//! `ServerSentEventHttpMessageReader`.

use std::any::TypeId;
use std::time::Duration;

use bytes::Bytes;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::HandlerError;

/// One server-sent event. Spring: `ServerSentEvent<T>`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSentEvent<T> {
    id: Option<String>,
    event: Option<String>,
    retry: Option<Duration>,
    comment: Option<String>,
    data: Option<T>,
}

impl<T> ServerSentEvent<T> {
    /// Spring: `ServerSentEvent.builder()`.
    pub fn builder() -> ServerSentEventBuilder<T> {
        ServerSentEventBuilder {
            sse: ServerSentEvent {
                id: None,
                event: None,
                retry: None,
                comment: None,
                data: None,
            },
        }
    }
    /// Spring: `ServerSentEvent.builder(data)`.
    pub fn builder_data(data: T) -> ServerSentEventBuilder<T> {
        Self::builder().data(data)
    }
    /// Spring: `id()`.
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
    /// Spring: `event()`.
    pub fn event(&self) -> Option<&str> {
        self.event.as_deref()
    }
    /// Spring: `retry()`.
    pub fn retry(&self) -> Option<Duration> {
        self.retry
    }
    /// Spring: `comment()`.
    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }
    /// Spring: `data()`.
    pub fn data(&self) -> Option<&T> {
        self.data.as_ref()
    }
    /// Takes the data.
    pub fn into_data(self) -> Option<T> {
        self.data
    }

    /// Spring: `ServerSentEvent#format()`: every field but the data value, ending with
    /// `data:` when there is data.
    pub fn format(&self) -> String {
        let mut sb = String::new();
        if let Some(id) = &self.id {
            sb.push_str(&format!("id:{id}\n"));
        }
        if let Some(e) = &self.event {
            sb.push_str(&format!("event:{e}\n"));
        }
        if let Some(r) = &self.retry {
            sb.push_str(&format!("retry:{}\n", r.as_millis()));
        }
        if let Some(c) = &self.comment {
            sb.push(':');
            append_field_value("", c, &mut sb);
            sb.push('\n');
        }
        if self.data.is_some() {
            sb.push_str("data:");
        }
        sb
    }
}

impl<T: Serialize + 'static> ServerSentEvent<T> {
    /// Encodes the event as `ServerSentEventHttpMessageWriter` does: text data is written as is
    /// (multi-line values get one `data:` line each), other data as JSON; the event ends with
    /// a blank line.
    pub fn encode(&self) -> Result<Bytes, HandlerError> {
        let mut sb = self.format();
        match &self.data {
            None => sb.push('\n'),
            Some(d) => {
                match text_of(d) {
                    Some(text) => append_field_value("data", &text, &mut sb),
                    None => sb.push_str(&serde_json::to_string(d)?),
                }
                sb.push_str("\n\n");
            }
        }
        Ok(Bytes::from(sb))
    }
}

/// `Text` for `String` / `&'static str`, `Object` otherwise (Spring picks the string codec by
/// the declared element class).
pub(crate) fn is_text_type<T: ?Sized + 'static>() -> ultrafast_web::codec::BodyKind {
    let t = TypeId::of::<T>();
    if t == TypeId::of::<String>() || t == TypeId::of::<&'static str>() {
        ultrafast_web::codec::BodyKind::Text
    } else {
        ultrafast_web::codec::BodyKind::Object
    }
}

/// The text of a `String` / `&str` value (Spring writes `String` SSE data without JSON quotes).
pub(crate) fn text_of<T: Serialize + ?Sized + 'static>(v: &T) -> Option<String> {
    let t = TypeId::of::<T>();
    if t == TypeId::of::<String>() || t == TypeId::of::<&'static str>() {
        match serde_json::to_value(v) {
            Ok(serde_json::Value::String(s)) => Some(s),
            _ => None,
        }
    } else {
        None
    }
}

/// Spring: `ServerSentEvent.appendFieldValue`: line breaks start a new `field:` line.
pub(crate) fn append_field_value(field: &str, value: &str, out: &mut String) {
    if !value.contains('\n') && !value.contains('\r') {
        out.push_str(value);
        return;
    }
    let replacement = format!("\n{field}:");
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(&replacement);
            }
            '\n' => out.push_str(&replacement),
            other => out.push(other),
        }
    }
}

/// Spring: `ServerSentEvent.Builder`.
pub struct ServerSentEventBuilder<T> {
    sse: ServerSentEvent<T>,
}

impl<T> ServerSentEventBuilder<T> {
    /// Spring: `id(String)`.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.sse.id = Some(id.into());
        self
    }
    /// Spring: `event(String)`.
    pub fn event(mut self, event: impl Into<String>) -> Self {
        self.sse.event = Some(event.into());
        self
    }
    /// Spring: `retry(Duration)`.
    pub fn retry(mut self, retry: Duration) -> Self {
        self.sse.retry = Some(retry);
        self
    }
    /// Spring: `comment(String)`.
    pub fn comment(mut self, comment: impl Into<String>) -> Self {
        self.sse.comment = Some(comment.into());
        self
    }
    /// Spring: `data(T)`.
    pub fn data(mut self, data: T) -> Self {
        self.sse.data = Some(data);
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> ServerSentEvent<T> {
        self.sse
    }
}

/// An event as read from the wire, data still as text. Spring:
/// `ServerSentEventHttpMessageReader` before the data is decoded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawEvent {
    /// `id:`
    pub id: Option<String>,
    /// `event:`
    pub event: Option<String>,
    /// `retry:` in milliseconds.
    pub retry: Option<u64>,
    /// `:` comment lines, joined with `\n`.
    pub comment: Option<String>,
    /// `data:` lines, joined with `\n`.
    pub data: Option<String>,
}

impl RawEvent {
    /// Converts the data: `String` targets take the text, others are parsed as JSON.
    pub fn decode<T: DeserializeOwned + 'static>(self) -> Result<ServerSentEvent<T>, HandlerError> {
        let data = match self.data {
            None => None,
            Some(text) => Some(decode_text::<T>(&text)?),
        };
        Ok(ServerSentEvent {
            id: self.id,
            event: self.event,
            retry: self.retry.map(Duration::from_millis),
            comment: self.comment,
            data,
        })
    }
}

/// Decodes `text` into `T`: a `String` gets the text itself, anything else is JSON.
pub(crate) fn decode_text<T: DeserializeOwned + 'static>(text: &str) -> Result<T, HandlerError> {
    if TypeId::of::<T>() == TypeId::of::<String>() {
        Ok(serde_json::from_value(serde_json::Value::String(
            text.to_string(),
        ))?)
    } else {
        Ok(serde_json::from_str(text)?)
    }
}

/// Incremental parser for `text/event-stream`. Spring: `ServerSentEventHttpMessageReader`.
#[derive(Default)]
pub struct SseParser {
    buf: String,
    current: RawEvent,
    has_fields: bool,
}

impl SseParser {
    /// A new parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds a chunk and returns the events it completed.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<RawEvent> {
        self.buf.push_str(&String::from_utf8_lossy(chunk));
        let mut out = Vec::new();
        while let Some(pos) = self.buf.find('\n') {
            let mut line: String = self.buf.drain(..=pos).collect();
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
            if line.is_empty() {
                if self.has_fields {
                    out.push(std::mem::take(&mut self.current));
                    self.has_fields = false;
                }
                continue;
            }
            self.has_fields = true;
            if let Some(c) = line.strip_prefix(':') {
                let c = c.strip_prefix(' ').unwrap_or(c).to_string();
                self.current.comment = Some(match self.current.comment.take() {
                    Some(prev) => format!("{prev}\n{c}"),
                    None => c,
                });
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((f, v)) => (f.to_string(), v.strip_prefix(' ').unwrap_or(v).to_string()),
                None => (line.clone(), String::new()),
            };
            match field.as_str() {
                "id" => self.current.id = Some(value),
                "event" => self.current.event = Some(value),
                "retry" => self.current.retry = value.trim().parse().ok(),
                "data" => {
                    self.current.data = Some(match self.current.data.take() {
                        Some(prev) => format!("{prev}\n{value}"),
                        None => value,
                    })
                }
                _ => {}
            }
        }
        out
    }

    /// The last event when the stream ends without a trailing blank line.
    pub fn finish(&mut self) -> Option<RawEvent> {
        if !self.buf.is_empty() {
            let rest = std::mem::take(&mut self.buf);
            let mut evs = self.feed(format!("{rest}\n").as_bytes());
            if let Some(e) = evs.pop() {
                return Some(e);
            }
        }
        if self.has_fields {
            self.has_fields = false;
            return Some(std::mem::take(&mut self.current));
        }
        None
    }
}
