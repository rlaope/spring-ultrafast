//! WebSocket messages, close codes and extensions. Spring: `WebSocketMessage`, `TextMessage`,
//! `BinaryMessage`, `PingMessage`, `PongMessage`, `CloseStatus`, `WebSocketExtension` and
//! `WebSocketHttpHeaders`.

use std::fmt;

use bytes::Bytes;
use indexmap::IndexMap;
use ultrafast_web::HttpHeaders;

/// Spring: `org.springframework.web.socket.TextMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMessage {
    payload: String,
    last: bool,
}

impl TextMessage {
    /// Spring: `new TextMessage(payload)` (a complete message).
    pub fn new(payload: impl Into<String>) -> Self {
        TextMessage {
            payload: payload.into(),
            last: true,
        }
    }

    /// Spring: `new TextMessage(payload, isLast)` (a partial message when `last` is false).
    pub fn with_last(payload: impl Into<String>, last: bool) -> Self {
        TextMessage {
            payload: payload.into(),
            last,
        }
    }

    /// Spring: `new TextMessage(byte[])` (UTF-8; invalid sequences are replaced).
    pub fn from_bytes(bytes: &[u8]) -> Self {
        TextMessage::new(String::from_utf8_lossy(bytes).into_owned())
    }

    /// Spring: `getPayload`.
    pub fn get_payload(&self) -> &str {
        &self.payload
    }

    /// Spring: `asBytes`.
    pub fn as_bytes(&self) -> &[u8] {
        self.payload.as_bytes()
    }

    /// Spring: `getPayloadLength` (UTF-8 bytes).
    pub fn get_payload_length(&self) -> usize {
        self.payload.len()
    }

    /// Spring: `isLast`.
    pub fn is_last(&self) -> bool {
        self.last
    }
}

impl fmt::Display for TextMessage {
    /// Spring: `AbstractWebSocketMessage#toString` with `TextMessage#toStringPayload` (the
    /// first 10 characters).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown: String = if self.payload.chars().count() > 10 {
            format!("{}..", self.payload.chars().take(10).collect::<String>())
        } else {
            self.payload.clone()
        };
        write!(
            f,
            "TextMessage payload=[{shown}], byteCount={}, last={}]",
            self.get_payload_length(),
            self.last
        )
    }
}

/// Spring: `org.springframework.web.socket.BinaryMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryMessage {
    payload: Bytes,
    last: bool,
}

impl BinaryMessage {
    /// Spring: `new BinaryMessage(payload)`.
    pub fn new(payload: impl Into<Bytes>) -> Self {
        BinaryMessage {
            payload: payload.into(),
            last: true,
        }
    }

    /// Spring: `getPayload`.
    pub fn get_payload(&self) -> &Bytes {
        &self.payload
    }

    /// Spring: `getPayloadLength`.
    pub fn get_payload_length(&self) -> usize {
        self.payload.len()
    }

    /// Spring: `isLast`.
    pub fn is_last(&self) -> bool {
        self.last
    }
}

impl fmt::Display for BinaryMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "BinaryMessage payload=[byte[{}]], byteCount={}, last={}]",
            self.payload.len(),
            self.payload.len(),
            self.last
        )
    }
}

/// Spring: `org.springframework.web.socket.WebSocketMessage<?>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebSocketMessage {
    /// A text frame.
    Text(TextMessage),
    /// A binary frame.
    Binary(BinaryMessage),
    /// Spring: `PingMessage`.
    Ping(Bytes),
    /// Spring: `PongMessage`.
    Pong(Bytes),
}

impl WebSocketMessage {
    /// A text message.
    pub fn text(payload: impl Into<String>) -> Self {
        WebSocketMessage::Text(TextMessage::new(payload))
    }

    /// A binary message.
    pub fn binary(payload: impl Into<Bytes>) -> Self {
        WebSocketMessage::Binary(BinaryMessage::new(payload))
    }

    /// The payload as bytes.
    pub fn payload_bytes(&self) -> &[u8] {
        match self {
            WebSocketMessage::Text(t) => t.as_bytes(),
            WebSocketMessage::Binary(b) => b.get_payload(),
            WebSocketMessage::Ping(p) | WebSocketMessage::Pong(p) => p,
        }
    }

    /// The text payload, for a text message.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            WebSocketMessage::Text(t) => Some(t.get_payload()),
            _ => None,
        }
    }
}

impl fmt::Display for WebSocketMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WebSocketMessage::Text(t) => t.fmt(f),
            WebSocketMessage::Binary(b) => b.fmt(f),
            WebSocketMessage::Ping(p) => write!(f, "PingMessage byteCount={}", p.len()),
            WebSocketMessage::Pong(p) => write!(f, "PongMessage byteCount={}", p.len()),
        }
    }
}

/// Spring: `org.springframework.web.socket.CloseStatus`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseStatus {
    code: u16,
    reason: Option<String>,
}

impl CloseStatus {
    /// 1000: normal closure.
    pub const NORMAL: CloseStatus = CloseStatus::of(1000);
    /// 1001: the endpoint is going away (server shutdown, page navigation).
    pub const GOING_AWAY: CloseStatus = CloseStatus::of(1001);
    /// 1002: protocol error.
    pub const PROTOCOL_ERROR: CloseStatus = CloseStatus::of(1002);
    /// 1003: a data type that cannot be accepted.
    pub const NOT_ACCEPTABLE: CloseStatus = CloseStatus::of(1003);
    /// 1005: no status code was present.
    pub const NO_STATUS_CODE: CloseStatus = CloseStatus::of(1005);
    /// 1006: closed without a close frame.
    pub const NO_CLOSE_FRAME: CloseStatus = CloseStatus::of(1006);
    /// 1007: data inconsistent with the message type.
    pub const BAD_DATA: CloseStatus = CloseStatus::of(1007);
    /// 1008: policy violation.
    pub const POLICY_VIOLATION: CloseStatus = CloseStatus::of(1008);
    /// 1009: message too big.
    pub const TOO_BIG_TO_PROCESS: CloseStatus = CloseStatus::of(1009);
    /// 1010: a required extension was not negotiated.
    pub const REQUIRED_EXTENSION: CloseStatus = CloseStatus::of(1010);
    /// 1011: unexpected server condition.
    pub const SERVER_ERROR: CloseStatus = CloseStatus::of(1011);
    /// 1012: service restarted.
    pub const SERVICE_RESTARTED: CloseStatus = CloseStatus::of(1012);
    /// 1013: service overloaded.
    pub const SERVICE_OVERLOAD: CloseStatus = CloseStatus::of(1013);
    /// 1015: TLS handshake failure.
    pub const TLS_HANDSHAKE_FAILURE: CloseStatus = CloseStatus::of(1015);
    /// 4500: Spring's code for a session that is not reliable (send timeout, buffer limit).
    pub const SESSION_NOT_RELIABLE: CloseStatus = CloseStatus::of(4500);

    const fn of(code: u16) -> Self {
        CloseStatus { code, reason: None }
    }

    /// Spring: `new CloseStatus(code, reason)`.
    pub fn new(code: u16, reason: Option<&str>) -> Self {
        CloseStatus {
            code,
            reason: reason.filter(|r| !r.is_empty()).map(str::to_string),
        }
    }

    /// Spring: `withReason`.
    pub fn with_reason(&self, reason: &str) -> Self {
        CloseStatus::new(self.code, Some(reason))
    }

    /// Spring: `getCode`.
    pub fn get_code(&self) -> u16 {
        self.code
    }

    /// Spring: `getReason`.
    pub fn get_reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Spring: `equalsCode`.
    pub fn equals_code(&self, other: &CloseStatus) -> bool {
        self.code == other.code
    }
}

impl fmt::Display for CloseStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CloseStatus[code={}, reason={}]",
            self.code,
            self.reason.as_deref().unwrap_or("null")
        )
    }
}

/// Spring: `org.springframework.web.socket.WebSocketExtension`.
#[derive(Clone, Debug)]
pub struct WebSocketExtension {
    name: String,
    parameters: IndexMap<String, String>,
}

impl PartialEq for WebSocketExtension {
    fn eq(&self, other: &Self) -> bool {
        self.name.eq_ignore_ascii_case(&other.name) && self.parameters == other.parameters
    }
}

impl WebSocketExtension {
    /// Spring: `new WebSocketExtension(name)`.
    pub fn new(name: &str) -> Self {
        WebSocketExtension {
            name: name.to_string(),
            parameters: IndexMap::new(),
        }
    }

    /// Spring: `new WebSocketExtension(name, parameters)`.
    pub fn with_parameters(name: &str, parameters: IndexMap<String, String>) -> Self {
        WebSocketExtension {
            name: name.to_string(),
            parameters,
        }
    }

    /// Spring: `getName`.
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// Spring: `getParameters`.
    pub fn get_parameters(&self) -> &IndexMap<String, String> {
        &self.parameters
    }

    /// Spring: `parseExtensions`: a comma-separated `Sec-WebSocket-Extensions` value.
    pub fn parse_extensions(extensions: &str) -> Vec<WebSocketExtension> {
        extensions
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(Self::parse_extension)
            .collect()
    }

    fn parse_extension(extension: &str) -> WebSocketExtension {
        let mut parts = extension
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty());
        let name = parts.next().unwrap_or_default().to_string();
        let mut parameters = IndexMap::new();
        for p in parts {
            if let Some((k, v)) = p.split_once('=') {
                parameters.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        WebSocketExtension { name, parameters }
    }
}

impl fmt::Display for WebSocketExtension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)?;
        for (k, v) in &self.parameters {
            write!(f, ";{k}={v}")?;
        }
        Ok(())
    }
}

/// Spring: `org.springframework.web.socket.WebSocketHttpHeaders`: typed access to the
/// handshake headers.
#[derive(Clone, Debug, Default)]
pub struct WebSocketHttpHeaders(pub HttpHeaders);

impl WebSocketHttpHeaders {
    /// `Sec-WebSocket-Accept`
    pub const SEC_WEBSOCKET_ACCEPT: &'static str = "Sec-WebSocket-Accept";
    /// `Sec-WebSocket-Extensions`
    pub const SEC_WEBSOCKET_EXTENSIONS: &'static str = "Sec-WebSocket-Extensions";
    /// `Sec-WebSocket-Key`
    pub const SEC_WEBSOCKET_KEY: &'static str = "Sec-WebSocket-Key";
    /// `Sec-WebSocket-Protocol`
    pub const SEC_WEBSOCKET_PROTOCOL: &'static str = "Sec-WebSocket-Protocol";
    /// `Sec-WebSocket-Version`
    pub const SEC_WEBSOCKET_VERSION: &'static str = "Sec-WebSocket-Version";

    /// Empty headers.
    pub fn new() -> Self {
        Self::default()
    }

    fn tokens(&self, name: &str) -> Vec<String> {
        self.0
            .get(name)
            .map(|vs| {
                vs.iter()
                    .flat_map(|v| v.split(','))
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Spring: `getSecWebSocketExtensions`.
    pub fn get_sec_websocket_extensions(&self) -> Vec<WebSocketExtension> {
        self.0
            .get(Self::SEC_WEBSOCKET_EXTENSIONS)
            .map(|vs| {
                vs.iter()
                    .flat_map(|v| WebSocketExtension::parse_extensions(v))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Spring: `setSecWebSocketExtensions`.
    pub fn set_sec_websocket_extensions(&mut self, extensions: &[WebSocketExtension]) {
        let v: Vec<String> = extensions.iter().map(|e| e.to_string()).collect();
        self.0.set(Self::SEC_WEBSOCKET_EXTENSIONS, v.join(", "));
    }

    /// Spring: `getSecWebSocketProtocol`.
    pub fn get_sec_websocket_protocol(&self) -> Vec<String> {
        self.tokens(Self::SEC_WEBSOCKET_PROTOCOL)
    }

    /// Spring: `setSecWebSocketProtocol`.
    pub fn set_sec_websocket_protocol(&mut self, protocol: &str) {
        self.0.set(Self::SEC_WEBSOCKET_PROTOCOL, protocol);
    }

    /// Spring: `getSecWebSocketKey`.
    pub fn get_sec_websocket_key(&self) -> Option<String> {
        self.0
            .get_first(Self::SEC_WEBSOCKET_KEY)
            .map(str::to_string)
    }

    /// Spring: `setSecWebSocketKey`.
    pub fn set_sec_websocket_key(&mut self, key: &str) {
        self.0.set(Self::SEC_WEBSOCKET_KEY, key);
    }

    /// Spring: `getSecWebSocketVersion`.
    pub fn get_sec_websocket_version(&self) -> Option<String> {
        self.0
            .get_first(Self::SEC_WEBSOCKET_VERSION)
            .map(str::to_string)
    }

    /// Spring: `setSecWebSocketVersion`.
    pub fn set_sec_websocket_version(&mut self, version: &str) {
        self.0.set(Self::SEC_WEBSOCKET_VERSION, version);
    }

    /// Spring: `getUpgrade`.
    pub fn get_upgrade(&self) -> Option<String> {
        self.0.get_first("Upgrade").map(str::to_string)
    }

    /// Spring: `setUpgrade`.
    pub fn set_upgrade(&mut self, v: &str) {
        self.0.set("Upgrade", v);
    }

    /// Spring: `getConnection` (comma-separated tokens).
    pub fn get_connection(&self) -> Vec<String> {
        self.tokens("Connection")
    }

    /// Spring: `setConnection`.
    pub fn set_connection(&mut self, v: &str) {
        self.0.set("Connection", v);
    }
}
