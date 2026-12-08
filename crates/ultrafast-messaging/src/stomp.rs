//! STOMP 1.2 support. Spring: `org.springframework.messaging.simp.stomp` (`StompCommand`,
//! `StompHeaderAccessor`, `StompDecoder`, `BufferingStompDecoder`, `StompEncoder`).

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::{Bytes, BytesMut};

use crate::accessor::{MessageHeaderAccessor, MessageHeaderInitializer, NATIVE_HEADERS};
use crate::error::{MessagingException, illegal_state};
use crate::headers::{AccessorKind, HeaderValue, MessageHeaders, MimeType, NativeHeaders};
use crate::message::Message;
use crate::simp::{SimpMessageHeaderAccessor, SimpMessageType};

/// Spring: `org.springframework.messaging.simp.stomp.StompCommand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::upper_case_acronyms)]
pub enum StompCommand {
    /// `STOMP` (a CONNECT alias).
    STOMP,
    /// `CONNECT`.
    CONNECT,
    /// `DISCONNECT`.
    DISCONNECT,
    /// `SUBSCRIBE`.
    SUBSCRIBE,
    /// `UNSUBSCRIBE`.
    UNSUBSCRIBE,
    /// `SEND`.
    SEND,
    /// `ACK`.
    ACK,
    /// `NACK`.
    NACK,
    /// `BEGIN`.
    BEGIN,
    /// `COMMIT`.
    COMMIT,
    /// `ABORT`.
    ABORT,
    /// `CONNECTED`.
    CONNECTED,
    /// `RECEIPT`.
    RECEIPT,
    /// `MESSAGE`.
    MESSAGE,
    /// `ERROR`.
    ERROR,
}

impl StompCommand {
    /// Spring: `StompCommand.valueOf(name)`.
    pub fn value_of(name: &str) -> Result<StompCommand, MessagingException> {
        use StompCommand::*;
        Ok(match name {
            "STOMP" => STOMP,
            "CONNECT" => CONNECT,
            "DISCONNECT" => DISCONNECT,
            "SUBSCRIBE" => SUBSCRIBE,
            "UNSUBSCRIBE" => UNSUBSCRIBE,
            "SEND" => SEND,
            "ACK" => ACK,
            "NACK" => NACK,
            "BEGIN" => BEGIN,
            "COMMIT" => COMMIT,
            "ABORT" => ABORT,
            "CONNECTED" => CONNECTED,
            "RECEIPT" => RECEIPT,
            "MESSAGE" => MESSAGE,
            "ERROR" => ERROR,
            other => {
                return Err(MessagingException::IllegalArgument(format!(
                    "No enum constant org.springframework.messaging.simp.stomp.StompCommand.{other}"
                )));
            }
        })
    }

    /// The command name.
    pub fn name(&self) -> &'static str {
        use StompCommand::*;
        match self {
            STOMP => "STOMP",
            CONNECT => "CONNECT",
            DISCONNECT => "DISCONNECT",
            SUBSCRIBE => "SUBSCRIBE",
            UNSUBSCRIBE => "UNSUBSCRIBE",
            SEND => "SEND",
            ACK => "ACK",
            NACK => "NACK",
            BEGIN => "BEGIN",
            COMMIT => "COMMIT",
            ABORT => "ABORT",
            CONNECTED => "CONNECTED",
            RECEIPT => "RECEIPT",
            MESSAGE => "MESSAGE",
            ERROR => "ERROR",
        }
    }

    /// Spring: `getMessageType`.
    pub fn get_message_type(&self) -> SimpMessageType {
        use StompCommand::*;
        match self {
            STOMP | CONNECT => SimpMessageType::CONNECT,
            DISCONNECT => SimpMessageType::DISCONNECT,
            SUBSCRIBE => SimpMessageType::SUBSCRIBE,
            UNSUBSCRIBE => SimpMessageType::UNSUBSCRIBE,
            SEND | MESSAGE => SimpMessageType::MESSAGE,
            _ => SimpMessageType::OTHER,
        }
    }

    /// Spring: `requiresDestination`.
    pub fn requires_destination(&self) -> bool {
        matches!(
            self,
            StompCommand::SUBSCRIBE | StompCommand::SEND | StompCommand::MESSAGE
        )
    }

    /// Spring: `requiresSubscriptionId`.
    pub fn requires_subscription_id(&self) -> bool {
        matches!(
            self,
            StompCommand::SUBSCRIBE | StompCommand::UNSUBSCRIBE | StompCommand::MESSAGE
        )
    }

    /// Spring: `requiresContentLength`.
    pub fn requires_content_length(&self) -> bool {
        self.is_body_allowed()
    }

    /// Spring: `isBodyAllowed`.
    pub fn is_body_allowed(&self) -> bool {
        matches!(
            self,
            StompCommand::SEND | StompCommand::MESSAGE | StompCommand::ERROR
        )
    }
}

impl fmt::Display for StompCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

static MESSAGE_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Spring: `org.springframework.messaging.simp.stomp.StompHeaderAccessor`: STOMP frame headers
/// (native headers) kept in sync with the `simp*` headers. Derefs to
/// [`SimpMessageHeaderAccessor`].
#[derive(Clone)]
pub struct StompHeaderAccessor(pub SimpMessageHeaderAccessor);

impl Deref for StompHeaderAccessor {
    type Target = SimpMessageHeaderAccessor;
    fn deref(&self) -> &SimpMessageHeaderAccessor {
        &self.0
    }
}

impl StompHeaderAccessor {
    /// Spring: `STOMP_ID_HEADER`.
    pub const STOMP_ID_HEADER: &'static str = "id";
    /// Spring: `STOMP_HOST_HEADER`.
    pub const STOMP_HOST_HEADER: &'static str = "host";
    /// Spring: `STOMP_ACCEPT_VERSION_HEADER`.
    pub const STOMP_ACCEPT_VERSION_HEADER: &'static str = "accept-version";
    /// Spring: `STOMP_MESSAGE_ID_HEADER`.
    pub const STOMP_MESSAGE_ID_HEADER: &'static str = "message-id";
    /// Spring: `STOMP_RECEIPT_HEADER`.
    pub const STOMP_RECEIPT_HEADER: &'static str = "receipt";
    /// Spring: `STOMP_RECEIPT_ID_HEADER`.
    pub const STOMP_RECEIPT_ID_HEADER: &'static str = "receipt-id";
    /// Spring: `STOMP_SUBSCRIPTION_HEADER`.
    pub const STOMP_SUBSCRIPTION_HEADER: &'static str = "subscription";
    /// Spring: `STOMP_VERSION_HEADER`.
    pub const STOMP_VERSION_HEADER: &'static str = "version";
    /// Spring: `STOMP_MESSAGE_HEADER`.
    pub const STOMP_MESSAGE_HEADER: &'static str = "message";
    /// Spring: `STOMP_ACK_HEADER`.
    pub const STOMP_ACK_HEADER: &'static str = "ack";
    /// Spring: `STOMP_NACK_HEADER`.
    pub const STOMP_NACK_HEADER: &'static str = "nack";
    /// Spring: `STOMP_LOGIN_HEADER`.
    pub const STOMP_LOGIN_HEADER: &'static str = "login";
    /// Spring: `STOMP_PASSCODE_HEADER`.
    pub const STOMP_PASSCODE_HEADER: &'static str = "passcode";
    /// Spring: `STOMP_DESTINATION_HEADER`.
    pub const STOMP_DESTINATION_HEADER: &'static str = "destination";
    /// Spring: `STOMP_CONTENT_TYPE_HEADER`.
    pub const STOMP_CONTENT_TYPE_HEADER: &'static str = "content-type";
    /// Spring: `STOMP_CONTENT_LENGTH_HEADER`.
    pub const STOMP_CONTENT_LENGTH_HEADER: &'static str = "content-length";
    /// Spring: `STOMP_HEARTBEAT_HEADER`.
    pub const STOMP_HEARTBEAT_HEADER: &'static str = "heart-beat";
    /// Spring: the private `COMMAND_HEADER`.
    pub const COMMAND_HEADER: &'static str = "stompCommand";
    /// Spring: the private `CREDENTIALS_HEADER`.
    pub const CREDENTIALS_HEADER: &'static str = "stompCredentials";

    /// Spring: `StompHeaderAccessor.create(command)`.
    pub fn create(command: StompCommand) -> Self {
        Self::create_with(command, NativeHeaders::new())
    }

    /// Spring: `StompHeaderAccessor.create(command, nativeHeaders)`.
    pub fn create_with(command: StompCommand, native: NativeHeaders) -> Self {
        let a = StompHeaderAccessor(SimpMessageHeaderAccessor::new_typed(
            AccessorKind::Stomp,
            command.get_message_type(),
            Some(native),
        ));
        a.put(Self::COMMAND_HEADER, Some(command.into()));
        // An unparsable content-type is left out here; the decoder reports it.
        let _ = a.update_simp_message_headers_from_stomp_headers();
        a
    }

    /// Spring: `StompHeaderAccessor.createForHeartbeat()`.
    pub fn create_for_heartbeat() -> Self {
        StompHeaderAccessor(SimpMessageHeaderAccessor::new_typed(
            AccessorKind::Stomp,
            SimpMessageType::HEARTBEAT,
            None,
        ))
    }

    /// Spring: `StompHeaderAccessor.wrap(message)`: a mutable copy of the headers with the STOMP
    /// headers derived from the `simp*` ones.
    pub fn wrap<T>(message: &Message<T>) -> Self {
        Self::wrap_headers(message.get_headers())
    }

    /// [`Self::wrap`] for a header map.
    pub fn wrap_headers(headers: &MessageHeaders) -> Self {
        let a = StompHeaderAccessor(SimpMessageHeaderAccessor::wrap_headers_kind(
            AccessorKind::Stomp,
            headers,
        ));
        a.update_stomp_headers_from_simp_message_headers();
        a
    }

    /// Spring: `MessageHeaderAccessor.getAccessor(message, StompHeaderAccessor.class)`.
    pub fn get_accessor(headers: &MessageHeaders) -> Option<Self> {
        let a = MessageHeaderAccessor::get_accessor(headers)?;
        (a.kind() == AccessorKind::Stomp).then(|| StompHeaderAccessor(SimpMessageHeaderAccessor(a)))
    }

    /// Spring: `updateSimpMessageHeadersFromStompHeaders`.
    pub fn update_simp_message_headers_from_stomp_headers(&self) -> Result<(), MessagingException> {
        if self.get_native_headers().is_none() {
            return Ok(());
        }
        if let Some(d) = self.get_first_native_header(Self::STOMP_DESTINATION_HEADER) {
            self.0.set_destination(Some(&d));
        }
        if let Some(ct) = self.get_first_native_header(Self::STOMP_CONTENT_TYPE_HEADER) {
            let mt = MimeType::parse_media_type(&ct)
                .map_err(|e| MessagingException::InvalidMimeType(e.to_string()))?;
            self.0.0.set_content_type(mt);
        }
        match self.get_command() {
            Some(StompCommand::MESSAGE) => {
                if let Some(s) = self.get_first_native_header(Self::STOMP_SUBSCRIPTION_HEADER) {
                    self.0.set_subscription_id(Some(&s));
                }
            }
            Some(StompCommand::SUBSCRIBE | StompCommand::UNSUBSCRIBE) => {
                if let Some(s) = self.get_first_native_header(Self::STOMP_ID_HEADER) {
                    self.0.set_subscription_id(Some(&s));
                }
            }
            Some(StompCommand::CONNECT | StompCommand::STOMP) => self.protect_passcode(),
            _ => {}
        }
        Ok(())
    }

    fn update_stomp_headers_from_simp_message_headers(&self) {
        if let Some(d) = self.get_destination() {
            self.set_native_header(Self::STOMP_DESTINATION_HEADER, Some(&d));
        }
        if let Some(ct) = self.get_content_type() {
            self.set_native_header(Self::STOMP_CONTENT_TYPE_HEADER, Some(&ct.to_string()));
        }
        self.try_set_stomp_header_for_subscription_id();
    }

    /// Spring: `updateStompCommandAsClientMessage`.
    pub fn update_stomp_command_as_client_message(
        &self,
    ) -> Result<StompCommand, MessagingException> {
        let mt = self.get_message_type();
        if mt != Some(SimpMessageType::MESSAGE) {
            return Err(illegal_state(format!("Unexpected message type {mt:?}")));
        }
        match self.get_command() {
            None => {
                self.put(Self::COMMAND_HEADER, Some(StompCommand::SEND.into()));
                Ok(StompCommand::SEND)
            }
            Some(StompCommand::SEND) => Ok(StompCommand::SEND),
            Some(c) => Err(illegal_state(format!("Unexpected STOMP command {c}"))),
        }
    }

    /// Spring: `updateStompCommandAsServerMessage`: `SEND` (or none) becomes `MESSAGE`, the
    /// `subscription` header is set and a `message-id` generated when missing.
    pub fn update_stomp_command_as_server_message(&self) -> Result<(), MessagingException> {
        let mt = self.get_message_type();
        if mt != Some(SimpMessageType::MESSAGE) {
            return Err(illegal_state(format!("Unexpected message type {mt:?}")));
        }
        match self.get_command() {
            None | Some(StompCommand::SEND) => {
                self.put(Self::COMMAND_HEADER, Some(StompCommand::MESSAGE.into()));
            }
            Some(StompCommand::MESSAGE) => {}
            Some(c) => return Err(illegal_state(format!("Unexpected STOMP command {c}"))),
        }
        self.try_set_stomp_header_for_subscription_id();
        if self.get_message_id().is_none() {
            let id = format!(
                "{}-{}",
                self.get_session_id().unwrap_or_else(|| "null".into()),
                MESSAGE_ID_COUNTER.fetch_add(1, Ordering::SeqCst)
            );
            self.set_native_header(Self::STOMP_MESSAGE_ID_HEADER, Some(&id));
        }
        Ok(())
    }

    /// Spring: `getCommand`.
    pub fn get_command(&self) -> Option<StompCommand> {
        Self::command_of(&self.headers)
    }

    /// Spring: `StompHeaderAccessor.getCommand(headers)`.
    pub fn command_of(headers: &MessageHeaders) -> Option<StompCommand> {
        match headers.get(Self::COMMAND_HEADER)? {
            HeaderValue::Command(c) => Some(c),
            _ => None,
        }
    }

    /// Spring: `isHeartbeat`.
    pub fn is_heartbeat(&self) -> bool {
        self.get_message_type() == Some(SimpMessageType::HEARTBEAT)
    }

    /// Spring: `getHeartbeat`: the parsed `heart-beat` header, `[0, 0]` when absent.
    pub fn get_heartbeat(&self) -> [i64; 2] {
        let Some(raw) = self.get_first_native_header(Self::STOMP_HEARTBEAT_HEADER) else {
            return [0, 0];
        };
        match raw.split_once(',') {
            Some((a, b)) => [a.trim().parse().unwrap_or(0), b.trim().parse().unwrap_or(0)],
            None => [0, 0],
        }
    }

    /// Spring: `setAcceptVersion`.
    pub fn set_accept_version(&self, v: &str) {
        self.set_native_header(Self::STOMP_ACCEPT_VERSION_HEADER, Some(v));
    }

    /// Spring: `getAcceptVersion`.
    pub fn get_accept_version(&self) -> BTreeSet<String> {
        self.get_first_native_header(Self::STOMP_ACCEPT_VERSION_HEADER)
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Spring: `setHost`.
    pub fn set_host(&self, host: Option<&str>) {
        self.set_native_header(Self::STOMP_HOST_HEADER, host);
    }

    /// Spring: `getHost`.
    pub fn get_host(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_HOST_HEADER)
    }

    /// Spring: `setDestination` (also the native `destination`).
    pub fn set_destination(&self, destination: Option<&str>) {
        self.0.set_destination(destination);
        self.set_native_header(Self::STOMP_DESTINATION_HEADER, destination);
    }

    /// Spring: `setContentType` (also the native `content-type`).
    pub fn set_content_type(&self, ct: MimeType) {
        let s = ct.to_string();
        self.0.0.set_content_type(ct);
        self.set_native_header(Self::STOMP_CONTENT_TYPE_HEADER, Some(&s));
    }

    /// Spring: `setSubscriptionId` (also `subscription` or `id`, depending on the command).
    pub fn set_subscription_id(&self, id: Option<&str>) {
        self.0.set_subscription_id(id);
        self.try_set_stomp_header_for_subscription_id();
    }

    fn try_set_stomp_header_for_subscription_id(&self) {
        let Some(id) = self.get_subscription_id() else {
            return;
        };
        if self.get_command() == Some(StompCommand::MESSAGE) {
            self.set_native_header(Self::STOMP_SUBSCRIPTION_HEADER, Some(&id));
        } else if matches!(
            self.get_message_type(),
            Some(SimpMessageType::SUBSCRIBE | SimpMessageType::UNSUBSCRIBE)
        ) {
            self.set_native_header(Self::STOMP_ID_HEADER, Some(&id));
        }
    }

    /// Spring: `getContentLength`: `Err` when the header is not a number.
    pub fn get_content_length(&self) -> Result<Option<i32>, MessagingException> {
        Self::content_length_of(&self.to_native_header_map())
    }

    /// Spring: `StompHeaderAccessor.getContentLength(nativeHeaders)`.
    pub fn content_length_of(native: &NativeHeaders) -> Result<Option<i32>, MessagingException> {
        match native
            .get(Self::STOMP_CONTENT_LENGTH_HEADER)
            .and_then(|v| v.first())
        {
            None => Ok(None),
            Some(v) => v.trim().parse::<i32>().map(Some).map_err(|_| {
                MessagingException::IllegalArgument(format!("For input string: \"{v}\""))
            }),
        }
    }

    /// Spring: `setContentLength`.
    pub fn set_content_length(&self, len: i32) {
        self.set_native_header(Self::STOMP_CONTENT_LENGTH_HEADER, Some(&len.to_string()));
    }

    /// Spring: `setHeartbeat(cx, cy)`.
    pub fn set_heartbeat(&self, cx: i64, cy: i64) {
        self.set_native_header(Self::STOMP_HEARTBEAT_HEADER, Some(&format!("{cx},{cy}")));
    }

    /// Spring: `setAck`.
    pub fn set_ack(&self, ack: Option<&str>) {
        self.set_native_header(Self::STOMP_ACK_HEADER, ack);
    }

    /// Spring: `getAck`.
    pub fn get_ack(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_ACK_HEADER)
    }

    /// Spring: `setNack`.
    pub fn set_nack(&self, nack: Option<&str>) {
        self.set_native_header(Self::STOMP_NACK_HEADER, nack);
    }

    /// Spring: `getNack`.
    pub fn get_nack(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_NACK_HEADER)
    }

    /// Spring: `setLogin`.
    pub fn set_login(&self, login: Option<&str>) {
        self.set_native_header(Self::STOMP_LOGIN_HEADER, login);
    }

    /// Spring: `getLogin`.
    pub fn get_login(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_LOGIN_HEADER)
    }

    /// Spring: `setPasscode` (the native header then reads `PROTECTED`).
    pub fn set_passcode(&self, passcode: Option<&str>) {
        self.set_native_header(Self::STOMP_PASSCODE_HEADER, passcode);
        self.protect_passcode();
    }

    fn protect_passcode(&self) {
        if let Some(v) = self.get_first_native_header(Self::STOMP_PASSCODE_HEADER) {
            if v != "PROTECTED" {
                self.put(Self::CREDENTIALS_HEADER, Some(HeaderValue::Secret(v)));
                self.set_native_header(Self::STOMP_PASSCODE_HEADER, Some("PROTECTED"));
            }
        }
    }

    /// Spring: `getPasscode`.
    pub fn get_passcode(&self) -> Option<String> {
        Self::passcode_of(&self.headers)
    }

    /// Spring: `StompHeaderAccessor.getPasscode(headers)`.
    pub fn passcode_of(headers: &MessageHeaders) -> Option<String> {
        match headers.get(Self::CREDENTIALS_HEADER)? {
            HeaderValue::Secret(s) => Some(s),
            _ => None,
        }
    }

    /// Spring: `setReceiptId`.
    pub fn set_receipt_id(&self, id: Option<&str>) {
        self.set_native_header(Self::STOMP_RECEIPT_ID_HEADER, id);
    }

    /// Spring: `getReceiptId`.
    pub fn get_receipt_id(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_RECEIPT_ID_HEADER)
    }

    /// Spring: `setReceipt`.
    pub fn set_receipt(&self, id: Option<&str>) {
        self.set_native_header(Self::STOMP_RECEIPT_HEADER, id);
    }

    /// Spring: `getReceipt`.
    pub fn get_receipt(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_RECEIPT_HEADER)
    }

    /// Spring: `getMessage` (the `message` header of an ERROR frame).
    pub fn get_message(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_MESSAGE_HEADER)
    }

    /// Spring: `setMessage`.
    pub fn set_message(&self, content: Option<&str>) {
        self.set_native_header(Self::STOMP_MESSAGE_HEADER, content);
    }

    /// Spring: `getMessageId`.
    pub fn get_message_id(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_MESSAGE_ID_HEADER)
    }

    /// Spring: `setMessageId`.
    pub fn set_message_id(&self, id: Option<&str>) {
        self.set_native_header(Self::STOMP_MESSAGE_ID_HEADER, id);
    }

    /// Spring: `getVersion`.
    pub fn get_version(&self) -> Option<String> {
        self.get_first_native_header(Self::STOMP_VERSION_HEADER)
    }

    /// Spring: `setVersion`.
    pub fn set_version(&self, v: Option<&str>) {
        self.set_native_header(Self::STOMP_VERSION_HEADER, v);
    }

    fn append_session(&self) -> String {
        format!(
            " session={}",
            self.get_session_id().unwrap_or_else(|| "null".into())
        )
    }

    fn append_payload(&self, payload: &Bytes) -> String {
        let ct = self.get_content_type();
        let ct_s = ct.as_ref().map(|m| format!(" {m}")).unwrap_or_default();
        if payload.is_empty() || ct.is_none() || !self.is_readable_content_type() {
            return ct_s;
        }
        if payload.len() < 80 {
            format!("{ct_s} payload={}", String::from_utf8_lossy(payload))
        } else {
            format!(
                "{ct_s} payload={}...(truncated)",
                String::from_utf8_lossy(&payload[..80])
            )
        }
    }

    /// Spring: `getShortLogMessage`.
    pub fn get_short_log_message(&self, payload: &Bytes) -> String {
        let user = || {
            self.get_user()
                .map(|u| format!(" user={}", u.get_name()))
                .unwrap_or_default()
        };
        match self.get_command() {
            Some(StompCommand::SUBSCRIBE) => format!(
                "SUBSCRIBE {} id={}{}",
                self.get_destination().unwrap_or_else(|| "null".into()),
                self.get_subscription_id().unwrap_or_else(|| "null".into()),
                self.append_session()
            ),
            Some(StompCommand::UNSUBSCRIBE) => format!(
                "UNSUBSCRIBE id={}{}",
                self.get_subscription_id().unwrap_or_else(|| "null".into()),
                self.append_session()
            ),
            Some(StompCommand::SEND) => format!(
                "SEND {}{}{}",
                self.get_destination().unwrap_or_else(|| "null".into()),
                self.append_session(),
                self.append_payload(payload)
            ),
            Some(StompCommand::CONNECT) => format!("CONNECT{}{}", user(), self.append_session()),
            Some(StompCommand::STOMP) => format!("STOMP{}{}", user(), self.append_session()),
            Some(StompCommand::CONNECTED) => {
                let [a, b] = self.get_heartbeat();
                format!("CONNECTED heart-beat=[{a}, {b}]{}", self.append_session())
            }
            Some(StompCommand::DISCONNECT) => format!(
                "DISCONNECT{}{}",
                self.get_receipt()
                    .map(|r| format!(" receipt={r}"))
                    .unwrap_or_default(),
                self.append_session()
            ),
            _ => self.get_detailed_log_message(Some(payload)),
        }
    }

    /// Spring: `getDetailedLogMessage`.
    pub fn get_detailed_log_message(&self, payload: Option<&Bytes>) -> String {
        if self.is_heartbeat() {
            return format!(
                "heart-beat{}",
                self.get_session_id()
                    .map(|s| format!(" in session {s}"))
                    .unwrap_or_default()
            );
        }
        let Some(command) = self.get_command() else {
            return self.0.get_detailed_log_message(payload);
        };
        let mut s = format!("{} ", command.name());
        if let Some(n) = self.get_native_headers() {
            s.push_str(&crate::headers::native_headers_to_string(&n));
        }
        s.push_str(&self.append_session());
        if let Some(u) = self.get_user() {
            s.push_str(&format!(", user={}", u.get_name()));
        }
        if let Some(p) = payload {
            if command.is_body_allowed() {
                s.push_str(&self.append_payload(p));
            }
        }
        s
    }
}

impl fmt::Display for StompHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StompHeaderAccessor [headers={}]", self.headers)
    }
}

impl fmt::Debug for StompHeaderAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

// ------------------------------------------------------------------------------ decoding

/// A read cursor over bytes with Java `ByteBuffer`'s `position` / `mark` / `reset`.
#[derive(Debug, Clone)]
pub struct ByteBuffer<'a> {
    data: &'a [u8],
    pos: usize,
    mark: usize,
}

impl<'a> ByteBuffer<'a> {
    /// Spring: `ByteBuffer.wrap(bytes)`.
    pub fn wrap(data: &'a [u8]) -> Self {
        ByteBuffer {
            data,
            pos: 0,
            mark: 0,
        }
    }
    /// Spring: `position()`.
    pub fn position(&self) -> usize {
        self.pos
    }
    /// Spring: `remaining()`.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
    /// Spring: `hasRemaining()`.
    pub fn has_remaining(&self) -> bool {
        self.pos < self.data.len()
    }
    /// The unread bytes.
    pub fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }
    fn get(&mut self) -> u8 {
        let b = self.data[self.pos];
        self.pos += 1;
        b
    }
}

/// Spring: `StompDecoder.HEARTBEAT_PAYLOAD`.
pub const HEARTBEAT_PAYLOAD: &[u8] = b"\n";

fn conversion(msg: impl Into<String>) -> MessagingException {
    MessagingException::StompConversion(msg.into())
}

/// Spring: `org.springframework.messaging.simp.stomp.StompDecoder`: decodes one or more STOMP
/// frames from a buffer. The messages carry a mutable [`StompHeaderAccessor`].
#[derive(Default, Clone)]
pub struct StompDecoder {
    header_initializer: Option<std::sync::Arc<dyn MessageHeaderInitializer>>,
}

impl StompDecoder {
    /// A decoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setHeaderInitializer`.
    pub fn set_header_initializer(
        &mut self,
        i: Option<std::sync::Arc<dyn MessageHeaderInitializer>>,
    ) {
        self.header_initializer = i;
    }

    /// Spring: `decode(ByteBuffer)`: every complete frame; an incomplete trailing frame leaves
    /// the buffer positioned at its start.
    pub fn decode(
        &self,
        buf: &mut ByteBuffer<'_>,
    ) -> Result<Vec<Message<Bytes>>, MessagingException> {
        self.decode_with(buf, None)
    }

    /// Decodes a byte slice (convenience for [`Self::decode`]).
    pub fn decode_bytes(&self, bytes: &[u8]) -> Result<Vec<Message<Bytes>>, MessagingException> {
        self.decode(&mut ByteBuffer::wrap(bytes))
    }

    /// Spring: `decode(ByteBuffer, partialMessageHeaders)`: the native headers of an incomplete
    /// frame are copied into `partial`.
    pub fn decode_with(
        &self,
        buf: &mut ByteBuffer<'_>,
        mut partial: Option<&mut NativeHeaders>,
    ) -> Result<Vec<Message<Bytes>>, MessagingException> {
        let mut messages = Vec::new();
        while buf.has_remaining() {
            match self.decode_message(buf, partial.as_deref_mut())? {
                Some(m) => {
                    messages.push(m);
                    skip_eol(buf)?;
                    if !buf.has_remaining() {
                        break;
                    }
                }
                None => break,
            }
        }
        Ok(messages)
    }

    fn init_headers(&self, a: &StompHeaderAccessor) {
        if let Some(i) = &self.header_initializer {
            i.init_headers(a);
        }
    }

    fn decode_message(
        &self,
        buf: &mut ByteBuffer<'_>,
        partial: Option<&mut NativeHeaders>,
    ) -> Result<Option<Message<Bytes>>, MessagingException> {
        skip_eol(buf)?;
        buf.mark = buf.pos;
        let command = read_command(buf)?;
        if command.is_empty() {
            let a = StompHeaderAccessor::create_for_heartbeat();
            self.init_headers(&a);
            a.set_leave_mutable(true)?;
            return Ok(Some(Message::new(
                Bytes::from_static(HEARTBEAT_PAYLOAD),
                a.get_message_headers(),
            )));
        }
        let mut accessor = None;
        let mut payload = None;
        if buf.remaining() > 0 {
            let cmd = StompCommand::value_of(&command)?;
            let a = StompHeaderAccessor::create(cmd);
            self.init_headers(&a);
            read_headers(buf, &a, cmd)?;
            payload = read_payload(buf, &a)?;
            accessor = Some(a);
        }
        match (payload, accessor) {
            (Some(p), Some(a)) => {
                if !p.is_empty() {
                    if let Some(c) = a.get_command() {
                        if !c.is_body_allowed() {
                            return Err(conversion(format!(
                                "{c} shouldn't have a payload: length={}, headers={}",
                                p.len(),
                                crate::headers::native_headers_to_string(&a.to_native_header_map())
                            )));
                        }
                    }
                }
                a.update_simp_message_headers_from_stomp_headers()?;
                a.set_leave_mutable(true)?;
                Ok(Some(Message::new(Bytes::from(p), a.get_message_headers())))
            }
            (_, accessor) => {
                if let (Some(h), Some(a)) = (partial, accessor) {
                    for (k, v) in a.to_native_header_map() {
                        h.insert(k, v);
                    }
                }
                buf.pos = buf.mark;
                Ok(None)
            }
        }
    }
}

fn try_consume_eol(buf: &mut ByteBuffer<'_>) -> Result<bool, MessagingException> {
    if buf.remaining() > 0 {
        let b = buf.get();
        if b == b'\n' {
            return Ok(true);
        } else if b == b'\r' {
            if buf.remaining() > 0 && buf.get() == b'\n' {
                return Ok(true);
            }
            return Err(conversion("'\\r' must be followed by '\\n'"));
        }
        buf.pos -= 1;
    }
    Ok(false)
}

fn skip_eol(buf: &mut ByteBuffer<'_>) -> Result<(), MessagingException> {
    while try_consume_eol(buf)? {}
    Ok(())
}

fn read_command(buf: &mut ByteBuffer<'_>) -> Result<String, MessagingException> {
    let mut out = Vec::new();
    while buf.remaining() > 0 && !try_consume_eol(buf)? {
        out.push(buf.get());
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn read_headers(
    buf: &mut ByteBuffer<'_>,
    a: &StompHeaderAccessor,
    command: StompCommand,
) -> Result<(), MessagingException> {
    let unescape_on = !matches!(
        command,
        StompCommand::CONNECT | StompCommand::CONNECTED | StompCommand::STOMP
    );
    loop {
        let mut header = Vec::new();
        let mut complete = false;
        while buf.has_remaining() {
            if try_consume_eol(buf)? {
                complete = true;
                break;
            }
            header.push(buf.get());
        }
        if header.is_empty() || !complete {
            break;
        }
        let header = String::from_utf8_lossy(&header).into_owned();
        match header.find(':') {
            None | Some(0) => {
                if buf.remaining() > 0 {
                    return Err(conversion(format!(
                        "Illegal header: '{header}'. A header must be of the form <name>:[<value>]."
                    )));
                }
            }
            Some(i) => {
                let (name, value) = (&header[..i], &header[i + 1..]);
                let (name, value) = if unescape_on {
                    (unescape(name)?, unescape(value)?)
                } else {
                    (name.to_string(), value.to_string())
                };
                a.add_native_header(&name, Some(&value));
            }
        }
    }
    Ok(())
}

/// Spring: `StompDecoder#unescape` (`\r`, `\n`, `\c`, `\\`).
fn unescape(s: &str) -> Result<String, MessagingException> {
    if !s.contains('\\') {
        return Ok(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some((_, 'r')) => out.push('\r'),
            Some((_, 'n')) => out.push('\n'),
            Some((_, 'c')) => out.push(':'),
            Some((_, '\\')) => out.push('\\'),
            _ => {
                return Err(conversion(format!(
                    "Illegal escape sequence at index {i}: {s}"
                )));
            }
        }
    }
    Ok(out)
}

fn read_payload(
    buf: &mut ByteBuffer<'_>,
    a: &StompHeaderAccessor,
) -> Result<Option<Vec<u8>>, MessagingException> {
    // Spring ignores an unparsable content-length.
    let len = a.get_content_length().unwrap_or(None);
    match len {
        Some(n) if n >= 0 => {
            let n = n as usize;
            if buf.remaining() > n {
                let payload = buf.rest()[..n].to_vec();
                buf.pos += n;
                if buf.get() != 0 {
                    return Err(conversion("Frame must be terminated with a null octet"));
                }
                Ok(Some(payload))
            } else {
                Ok(None)
            }
        }
        _ => {
            let mut payload = Vec::new();
            while buf.remaining() > 0 {
                let b = buf.get();
                if b == 0 {
                    return Ok(Some(payload));
                }
                payload.push(b);
            }
            Ok(None)
        }
    }
}

/// Spring: `org.springframework.messaging.simp.stomp.BufferingStompDecoder`: buffers partial
/// frames across WebSocket messages up to a size limit.
pub struct BufferingStompDecoder {
    decoder: StompDecoder,
    buffer_size_limit: usize,
    chunks: VecDeque<Bytes>,
    buffer_size: usize,
    expected_content_length: Option<i32>,
}

impl BufferingStompDecoder {
    /// Spring: `new BufferingStompDecoder(decoder, bufferSizeLimit)`.
    pub fn new(decoder: StompDecoder, buffer_size_limit: usize) -> Self {
        assert!(
            buffer_size_limit > 0,
            "Buffer size limit must be greater than 0"
        );
        BufferingStompDecoder {
            decoder,
            buffer_size_limit,
            chunks: VecDeque::new(),
            buffer_size: 0,
            expected_content_length: None,
        }
    }

    /// Spring: `getStompDecoder`.
    pub fn get_stomp_decoder(&self) -> &StompDecoder {
        &self.decoder
    }

    /// Spring: `getBufferSizeLimit`.
    pub fn get_buffer_size_limit(&self) -> usize {
        self.buffer_size_limit
    }

    /// Spring: `getBufferSize`.
    pub fn get_buffer_size(&self) -> usize {
        self.buffer_size
    }

    /// Spring: `getExpectedContentLength`.
    pub fn get_expected_content_length(&self) -> Option<i32> {
        self.expected_content_length
    }

    /// The number of buffered chunks (Spring's tests read the private `chunks` field).
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Spring: `decode(ByteBuffer)`.
    pub fn decode(&mut self, chunk: &[u8]) -> Result<Vec<Message<Bytes>>, MessagingException> {
        if chunk.is_empty() {
            return Ok(Vec::new());
        }
        self.chunks.push_back(Bytes::copy_from_slice(chunk));
        self.buffer_size += chunk.len();
        self.check_buffer_limits()?;
        if let Some(cl) = self.expected_content_length {
            if (self.buffer_size as i64) < cl as i64 {
                return Ok(Vec::new());
            }
        }
        let data = self.assemble_chunks_and_reset();
        let mut headers = NativeHeaders::new();
        let mut buf = ByteBuffer::wrap(&data);
        let messages = self.decoder.decode_with(&mut buf, Some(&mut headers))?;
        if buf.has_remaining() {
            let rest = Bytes::copy_from_slice(buf.rest());
            self.buffer_size += rest.len();
            self.chunks.push_back(rest);
            self.expected_content_length = StompHeaderAccessor::content_length_of(&headers)?;
        }
        Ok(messages)
    }

    fn assemble_chunks_and_reset(&mut self) -> Bytes {
        let out = if self.chunks.len() == 1 {
            self.chunks.pop_front().unwrap_or_default()
        } else {
            let mut b = BytesMut::with_capacity(self.buffer_size);
            for c in self.chunks.drain(..) {
                b.extend_from_slice(&c);
            }
            b.freeze()
        };
        self.chunks.clear();
        self.buffer_size = 0;
        self.expected_content_length = None;
        out
    }

    fn check_buffer_limits(&self) -> Result<(), MessagingException> {
        if let Some(cl) = self.expected_content_length {
            if cl as i64 > self.buffer_size_limit as i64 {
                return Err(conversion(format!(
                    "STOMP 'content-length' header value {cl} exceeds configured buffer size limit {}",
                    self.buffer_size_limit
                )));
            }
        }
        if self.buffer_size > self.buffer_size_limit {
            return Err(conversion(format!(
                "The configured STOMP buffer size limit of {} bytes has been exceeded",
                self.buffer_size_limit
            )));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------ encoding

/// Spring: `org.springframework.messaging.simp.stomp.StompEncoder`.
#[derive(Debug, Default, Clone, Copy)]
pub struct StompEncoder;

/// Spring: `StompEncoder#escape`.
fn escape(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains(['\\', ':', '\n', '\r']) {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\c"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out)
}

impl StompEncoder {
    /// A new encoder.
    pub fn new() -> Self {
        StompEncoder
    }

    /// Spring: `encode(Message<byte[]>)`.
    pub fn encode(&self, message: &Message<Bytes>) -> Result<Vec<u8>, MessagingException> {
        self.encode_headers(message.get_headers(), message.get_payload())
    }

    /// Spring: `encode(headers, payload)`: a heartbeat is `\n`, every other frame needs a
    /// `stompCommand` header.
    pub fn encode_headers(
        &self,
        headers: &MessageHeaders,
        payload: &[u8],
    ) -> Result<Vec<u8>, MessagingException> {
        if SimpMessageHeaderAccessor::message_type_of(headers) == Some(SimpMessageType::HEARTBEAT) {
            return Ok(HEARTBEAT_PAYLOAD.to_vec());
        }
        let command = StompHeaderAccessor::command_of(headers)
            .ok_or_else(|| illegal_state(format!("Missing STOMP command: {headers}")))?;
        let mut out = Vec::with_capacity(64 + payload.len());
        out.extend_from_slice(command.name().as_bytes());
        out.push(b'\n');
        self.write_headers(command, headers, payload, &mut out);
        out.push(b'\n');
        out.extend_from_slice(payload);
        out.push(0);
        Ok(out)
    }

    fn write_headers(
        &self,
        command: StompCommand,
        headers: &MessageHeaders,
        payload: &[u8],
        out: &mut Vec<u8>,
    ) {
        let native = match headers.get(NATIVE_HEADERS) {
            Some(HeaderValue::Native(n)) => Some(n),
            _ => None,
        };
        if let Some(native) = native {
            let escape_on = !matches!(
                command,
                StompCommand::CONNECT | StompCommand::STOMP | StompCommand::CONNECTED
            );
            for (key, values) in &native {
                if key == StompHeaderAccessor::STOMP_CONTENT_LENGTH_HEADER {
                    continue;
                }
                let mut values = values.clone();
                if matches!(command, StompCommand::CONNECT | StompCommand::STOMP)
                    && key == StompHeaderAccessor::STOMP_PASSCODE_HEADER
                {
                    values = vec![StompHeaderAccessor::passcode_of(headers).unwrap_or_default()];
                }
                let k = if escape_on {
                    escape(key)
                } else {
                    std::borrow::Cow::Borrowed(key.as_str())
                };
                for v in values {
                    out.extend_from_slice(k.as_bytes());
                    out.push(b':');
                    if escape_on {
                        out.extend_from_slice(escape(&v).as_bytes());
                    } else {
                        out.extend_from_slice(v.as_bytes());
                    }
                    out.push(b'\n');
                }
            }
        }
        if command.requires_content_length() {
            out.extend_from_slice(format!("content-length:{}\n", payload.len()).as_bytes());
        }
    }
}

/// Spring: `org.springframework.messaging.simp.stomp.SplittingStompEncoder`: encodes a frame
/// and splits it into parts no larger than `buffer_size_limit` bytes.
#[derive(Debug, Clone, Copy)]
pub struct SplittingStompEncoder {
    encoder: StompEncoder,
    buffer_size_limit: usize,
}

impl SplittingStompEncoder {
    /// Spring: `new SplittingStompEncoder(encoder, bufferSizeLimit)`.
    pub fn new(
        encoder: StompEncoder,
        buffer_size_limit: usize,
    ) -> Result<Self, MessagingException> {
        if buffer_size_limit == 0 {
            return Err(MessagingException::IllegalArgument(
                "Buffer size limit must be greater than 0".into(),
            ));
        }
        Ok(SplittingStompEncoder {
            encoder,
            buffer_size_limit,
        })
    }

    /// Spring: `encode(headers, payload)`.
    pub fn encode(
        &self,
        headers: &MessageHeaders,
        payload: &[u8],
    ) -> Result<Vec<Vec<u8>>, MessagingException> {
        let bytes = self.encoder.encode_headers(headers, payload)?;
        Ok(bytes
            .chunks(self.buffer_size_limit)
            .map(<[u8]>::to_vec)
            .collect())
    }
}
