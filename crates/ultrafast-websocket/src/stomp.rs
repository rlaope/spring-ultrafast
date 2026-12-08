//! STOMP over WebSocket. Spring: `SubProtocolHandler`, `StompSubProtocolHandler`,
//! `SubProtocolWebSocketHandler` and the session events (`SessionConnectEvent`, ...).

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use ultrafast_messaging::{
    BufferingStompDecoder, HeaderValue, Message, MessageBuilder, MessageChannel, MessageHandler,
    MessagingException, MimeType, Principal, SimpMessageHeaderAccessor, SimpMessageType,
    StompCommand, StompDecoder, StompEncoder, StompHeaderAccessor,
};

use crate::handler::{BoxError, WebSocketHandler, WebSocketSession};
use crate::message::{CloseStatus, WebSocketMessage};

/// Spring: `StompSubProtocolHandler.SUPPORTED_VERSIONS` (preference order).
pub const SUPPORTED_VERSIONS: [&str; 3] = ["1.2", "1.1", "1.0"];

/// Spring: `StompSubProtocolHandler.CONNECTED_USER_HEADER`.
pub const CONNECTED_USER_HEADER: &str = "user-name";

/// Spring: `StompSubProtocolHandler.MINIMUM_WEBSOCKET_MESSAGE_SIZE`.
pub const MINIMUM_WEBSOCKET_MESSAGE_SIZE: usize = 16 * 1024 + 256;

/// Spring: `org.springframework.web.socket.messaging.SubProtocolHandler`.
pub trait SubProtocolHandler: Send + Sync {
    /// Spring: `getSupportedProtocols`.
    fn get_supported_protocols(&self) -> Vec<String>;
    /// Spring: `handleMessageFromClient`.
    fn handle_message_from_client(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: &WebSocketMessage,
        output: &Arc<dyn MessageChannel>,
    );
    /// Spring: `handleMessageToClient`.
    fn handle_message_to_client(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: &Message<Bytes>,
    );
    /// Spring: `resolveSessionId`.
    fn resolve_session_id(&self, message: &Message<Bytes>) -> Option<String> {
        SimpMessageHeaderAccessor::session_id_of(message.get_headers())
    }
    /// Spring: `afterSessionStarted`.
    fn after_session_started(
        &self,
        session: &Arc<dyn WebSocketSession>,
        output: &Arc<dyn MessageChannel>,
    );
    /// Spring: `afterSessionEnded`.
    fn after_session_ended(
        &self,
        session: &Arc<dyn WebSocketSession>,
        status: &CloseStatus,
        output: &Arc<dyn MessageChannel>,
    );
}

/// The kind of a STOMP session event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEventKind {
    /// Spring: `SessionConnectEvent`.
    Connect,
    /// Spring: `SessionConnectedEvent`.
    Connected,
    /// Spring: `SessionSubscribeEvent`.
    Subscribe,
    /// Spring: `SessionUnsubscribeEvent`.
    Unsubscribe,
    /// Spring: `SessionDisconnectEvent`.
    Disconnect,
}

/// Spring: `AbstractSubProtocolEvent` and its subclasses, published through the application
/// context (listen with `#[event_listener]` on `StompSessionEvent`).
#[derive(Clone, Debug)]
pub struct StompSessionEvent {
    /// Which event.
    pub kind: SessionEventKind,
    /// The STOMP frame (CONNECT, CONNECTED, SUBSCRIBE, UNSUBSCRIBE or the synthetic DISCONNECT).
    pub message: Message<Bytes>,
    /// The session id.
    pub session_id: String,
    /// The session user.
    pub user: Option<Arc<dyn Principal>>,
    /// The close status (for `Disconnect`).
    pub close_status: Option<CloseStatus>,
}

/// Where [`StompSubProtocolHandler`] publishes [`StompSessionEvent`]s. Spring:
/// `ApplicationEventPublisher`.
pub type EventPublisher = Arc<dyn Fn(StompSessionEvent) + Send + Sync>;

struct SessionInfo {
    channel: Arc<dyn MessageChannel>,
    user: Option<Arc<dyn Principal>>,
}

/// Spring: `org.springframework.web.socket.messaging.StompSubProtocolHandler`: decodes STOMP
/// frames from WebSocket messages into messages on the client inbound channel, and encodes
/// messages from the client outbound channel into frames.
pub struct StompSubProtocolHandler {
    decoder: StompDecoder,
    encoder: StompEncoder,
    message_size_limit: usize,
    decoders: RwLock<HashMap<String, Arc<std::sync::Mutex<BufferingStompDecoder>>>>,
    sessions: RwLock<HashMap<String, SessionInfo>>,
    event_publisher: RwLock<Option<EventPublisher>>,
}

impl Default for StompSubProtocolHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl StompSubProtocolHandler {
    /// A handler with the default 64 KiB message size limit.
    pub fn new() -> Self {
        StompSubProtocolHandler {
            decoder: StompDecoder::new(),
            encoder: StompEncoder::new(),
            message_size_limit: 64 * 1024,
            decoders: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            event_publisher: RwLock::new(None),
        }
    }

    /// Spring: `setMessageSizeLimit`.
    pub fn set_message_size_limit(&mut self, limit: usize) {
        self.message_size_limit = limit;
    }

    /// Spring: `getMessageSizeLimit`.
    pub fn get_message_size_limit(&self) -> usize {
        self.message_size_limit
    }

    /// Spring: `setApplicationEventPublisher`.
    pub fn set_event_publisher(&self, publisher: Option<EventPublisher>) {
        *self
            .event_publisher
            .write()
            .unwrap_or_else(|e| e.into_inner()) = publisher;
    }

    fn publish(
        &self,
        kind: SessionEventKind,
        message: &Message<Bytes>,
        session: &Arc<dyn WebSocketSession>,
        close_status: Option<CloseStatus>,
    ) {
        let publisher = self
            .event_publisher
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(p) = publisher {
            let event = StompSessionEvent {
                kind,
                message: message.clone(),
                session_id: session.get_id(),
                user: self.get_user(session),
                close_status,
            };
            // Spring logs and swallows listener failures.
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p(event))).is_err() {
                eprintln!("ultrafast-websocket: error publishing {kind:?} event");
            }
        }
    }

    fn get_user(&self, session: &Arc<dyn WebSocketSession>) -> Option<Arc<dyn Principal>> {
        let sessions = self.sessions.read().unwrap_or_else(|e| e.into_inner());
        match sessions.get(&session.get_id()) {
            Some(info) => info.user.clone(),
            None => session.get_principal(),
        }
    }

    fn send_error_message(&self, session: &Arc<dyn WebSocketSession>, error: &str) {
        let a = StompHeaderAccessor::create(StompCommand::ERROR);
        a.set_message(Some(error));
        if let Ok(bytes) = self.encoder.encode_headers(&a.get_message_headers(), &[]) {
            let _ = session.send_message(WebSocketMessage::text(
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
        }
        let _ = session.close(CloseStatus::PROTOCOL_ERROR);
    }

    fn stomp_accessor_for(
        &self,
        message: &Message<Bytes>,
    ) -> Result<StompHeaderAccessor, MessagingException> {
        if let Some(a) = StompHeaderAccessor::get_accessor(message.get_headers()) {
            return Ok(a);
        }
        let stomp = StompHeaderAccessor::wrap(message);
        let h = message.get_headers();
        match SimpMessageHeaderAccessor::message_type_of(h) {
            Some(SimpMessageType::CONNECT_ACK) => self.connect_ack_to_connected(h),
            Some(SimpMessageType::DISCONNECT_ACK) => {
                let receipt = SimpMessageHeaderAccessor::message_header_of(
                    h,
                    SimpMessageHeaderAccessor::DISCONNECT_MESSAGE_HEADER,
                )
                .and_then(|m| StompHeaderAccessor::get_accessor(m.get_headers()))
                .and_then(|a| a.get_receipt());
                Ok(match receipt {
                    Some(r) => {
                        let a = StompHeaderAccessor::create(StompCommand::RECEIPT);
                        a.set_receipt_id(Some(&r));
                        a
                    }
                    None => {
                        let a = StompHeaderAccessor::create(StompCommand::ERROR);
                        a.set_message(Some("Session closed."));
                        a
                    }
                })
            }
            Some(SimpMessageType::HEARTBEAT) => Ok(StompHeaderAccessor::create_for_heartbeat()),
            _ => {
                if matches!(stomp.get_command(), None | Some(StompCommand::SEND)) {
                    stomp.update_stomp_command_as_server_message()?;
                }
                Ok(stomp)
            }
        }
    }

    /// Spring: `convertConnectAcktoStompConnected`.
    fn connect_ack_to_connected(
        &self,
        ack: &ultrafast_messaging::MessageHeaders,
    ) -> Result<StompHeaderAccessor, MessagingException> {
        let connect = SimpMessageHeaderAccessor::message_header_of(
            ack,
            SimpMessageHeaderAccessor::CONNECT_MESSAGE_HEADER,
        )
        .ok_or_else(|| {
            MessagingException::IllegalState(format!("Original STOMP CONNECT not found in {ack}"))
        })?;
        let connected = StompHeaderAccessor::create(StompCommand::CONNECTED);
        if let Some(c) = StompHeaderAccessor::get_accessor(connect.get_headers()) {
            let accept = c.get_accept_version();
            let version = SUPPORTED_VERSIONS
                .iter()
                .find(|v| accept.contains(**v))
                .ok_or_else(|| {
                    MessagingException::IllegalArgument(format!(
                        "Unsupported STOMP version '{accept:?}'"
                    ))
                })?;
            connected.set_version(Some(version));
        }
        match SimpMessageHeaderAccessor::heartbeat_of(ack) {
            Some([x, y]) => connected.set_heartbeat(x, y),
            None => connected.set_heartbeat(0, 0),
        }
        Ok(connected)
    }

    fn send_to_client(
        &self,
        session: &Arc<dyn WebSocketSession>,
        accessor: &StompHeaderAccessor,
        payload: &Bytes,
    ) {
        let mut command = accessor.get_command();
        let headers = accessor.get_message_headers();
        match self.encoder.encode_headers(&headers, payload) {
            Ok(bytes) => {
                let binary = !payload.is_empty()
                    && accessor.get_content_type().is_some_and(|ct| {
                        MimeType::application_octet_stream().is_compatible_with(&ct)
                    });
                let msg = if binary {
                    WebSocketMessage::binary(bytes)
                } else {
                    WebSocketMessage::text(String::from_utf8_lossy(&bytes).into_owned())
                };
                if session.send_message(msg).is_err() {
                    command = Some(StompCommand::ERROR);
                }
            }
            Err(e) => {
                eprintln!(
                    "ultrafast-websocket: failed to encode STOMP frame for session {}: {e}",
                    session.get_id()
                );
                command = Some(StompCommand::ERROR);
            }
        }
        if command == Some(StompCommand::ERROR) {
            let _ = session.close(CloseStatus::PROTOCOL_ERROR);
        }
    }

    fn create_disconnect_message(&self, session: &Arc<dyn WebSocketSession>) -> Message<Bytes> {
        let a = StompHeaderAccessor::create(StompCommand::DISCONNECT);
        a.set_session_id(Some(&session.get_id()));
        a.set_session_attributes(Some(session.get_attributes()));
        if let Some(u) = self.get_user(session) {
            a.set_user(Some(u));
        }
        MessageBuilder::create_message(Bytes::new(), a.get_message_headers())
    }
}

impl SubProtocolHandler for StompSubProtocolHandler {
    fn get_supported_protocols(&self) -> Vec<String> {
        vec!["v10.stomp".into(), "v11.stomp".into(), "v12.stomp".into()]
    }

    fn handle_message_from_client(
        &self,
        session: &Arc<dyn WebSocketSession>,
        ws_message: &WebSocketMessage,
        channel: &Arc<dyn MessageChannel>,
    ) {
        let bytes = match ws_message {
            WebSocketMessage::Text(_) | WebSocketMessage::Binary(_) => ws_message.payload_bytes(),
            _ => return,
        };
        let decoder = self
            .decoders
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session.get_id())
            .cloned();
        let Some(decoder) = decoder else {
            if session.is_open() {
                self.send_error_message(
                    session,
                    &format!("No decoder for session id '{}'", session.get_id()),
                );
            }
            return;
        };
        let messages = match decoder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .decode(bytes)
        {
            Ok(m) if m.is_empty() => return,
            Ok(m) => m,
            Err(e) => {
                eprintln!(
                    "ultrafast-websocket: failed to parse {ws_message} in session {}: {e}. Sending STOMP ERROR to client.",
                    session.get_id()
                );
                self.send_error_message(session, &e.to_string());
                return;
            }
        };
        let session_id = session.get_id();
        let mut channel_to_use = self
            .sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session_id)
            .map(|i| i.channel.clone());
        for message in messages {
            let Some(accessor) = StompHeaderAccessor::get_accessor(message.get_headers()) else {
                continue;
            };
            let command = accessor.get_command();
            let is_connect = matches!(
                command,
                Some(StompCommand::CONNECT) | Some(StompCommand::STOMP)
            );
            let mut sent = false;
            let result: Result<(), MessagingException> = (|| {
                if is_connect {
                    let mut sessions = self.sessions.write().unwrap_or_else(|e| e.into_inner());
                    if sessions.contains_key(&session_id) {
                        return Err(MessagingException::IllegalState(
                            "Session already exists".into(),
                        ));
                    }
                    sessions.insert(
                        session_id.clone(),
                        SessionInfo {
                            channel: channel.clone(),
                            user: session.get_principal(),
                        },
                    );
                    channel_to_use = Some(channel.clone());
                } else if channel_to_use.is_none() {
                    return Err(MessagingException::IllegalState(format!(
                        "Unknown session: {session_id}"
                    )));
                }
                accessor.set_session_id(Some(&session_id));
                accessor.set_session_attributes(Some(session.get_attributes()));
                accessor.set_user(self.get_user(session));
                accessor.set_header(
                    SimpMessageHeaderAccessor::HEART_BEAT_HEADER,
                    Some(HeaderValue::Heartbeat(accessor.get_heartbeat())),
                )?;
                if !channel.has_immutable_message_interceptor() {
                    accessor.set_immutable();
                }
                let target = channel_to_use.clone().unwrap_or_else(|| channel.clone());
                sent = target.send(message.clone())?;
                if sent {
                    // A channel interceptor may have authenticated the session.
                    if is_connect {
                        if let Some(u) = SimpMessageHeaderAccessor::user_of(message.get_headers()) {
                            if let Some(info) = self
                                .sessions
                                .write()
                                .unwrap_or_else(|e| e.into_inner())
                                .get_mut(&session_id)
                            {
                                info.user = Some(u);
                            }
                        }
                    }
                    match command {
                        _ if is_connect => {
                            self.publish(SessionEventKind::Connect, &message, session, None)
                        }
                        Some(StompCommand::SUBSCRIBE) => {
                            self.publish(SessionEventKind::Subscribe, &message, session, None)
                        }
                        Some(StompCommand::UNSUBSCRIBE) => {
                            self.publish(SessionEventKind::Unsubscribe, &message, session, None)
                        }
                        _ => {}
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                eprintln!(
                    "ultrafast-websocket: failed to send message to MessageChannel in session {session_id}: {e}"
                );
                self.send_error_message(session, &e.to_string());
            }
            if !sent && is_connect {
                self.sessions
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&session_id);
                break;
            }
        }
    }

    fn handle_message_to_client(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: &Message<Bytes>,
    ) {
        let mut accessor = match self.stomp_accessor_for(message) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("ultrafast-websocket: cannot send {message:?} to client: {e}");
                return;
            }
        };
        let to_mutable = |a: StompHeaderAccessor| {
            if a.is_mutable() {
                a
            } else {
                StompHeaderAccessor::wrap(message)
            }
        };
        match accessor.get_command() {
            Some(StompCommand::MESSAGE) => {
                if let Some(orig) = accessor
                    .get_first_native_header(SimpMessageHeaderAccessor::ORIGINAL_DESTINATION)
                {
                    accessor = to_mutable(accessor);
                    accessor.remove_native_header(SimpMessageHeaderAccessor::ORIGINAL_DESTINATION);
                    accessor.set_destination(Some(&orig));
                }
            }
            Some(StompCommand::CONNECTED) => {
                if let Some(user) = self.get_user(session) {
                    accessor = to_mutable(accessor);
                    accessor.set_native_header(CONNECTED_USER_HEADER, Some(&user.get_name()));
                }
                self.publish(SessionEventKind::Connected, message, session, None);
            }
            _ => {}
        }
        self.send_to_client(session, &accessor, message.get_payload());
    }

    fn after_session_started(
        &self,
        session: &Arc<dyn WebSocketSession>,
        _output: &Arc<dyn MessageChannel>,
    ) {
        let limit = self.message_size_limit.max(MINIMUM_WEBSOCKET_MESSAGE_SIZE);
        self.decoders
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                session.get_id(),
                Arc::new(std::sync::Mutex::new(BufferingStompDecoder::new(
                    self.decoder.clone(),
                    limit,
                ))),
            );
    }

    fn after_session_ended(
        &self,
        session: &Arc<dyn WebSocketSession>,
        status: &CloseStatus,
        output: &Arc<dyn MessageChannel>,
    ) {
        self.decoders
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&session.get_id());
        let message = self.create_disconnect_message(session);
        self.publish(
            SessionEventKind::Disconnect,
            &message,
            session,
            Some(status.clone()),
        );
        if let Err(e) = output.send(message) {
            eprintln!(
                "ultrafast-websocket: failed to send DISCONNECT for {}: {e}",
                session.get_id()
            );
        }
        self.sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&session.get_id());
    }
}

/// Spring: `org.springframework.web.socket.messaging.SubProtocolWebSocketHandler`: the
/// `WebSocketHandler` of a STOMP endpoint. Picks the [`SubProtocolHandler`] for the
/// negotiated sub-protocol, feeds client frames into the client inbound channel and, as the
/// subscriber of the client outbound channel, writes messages back to their session.
pub struct SubProtocolWebSocketHandler {
    client_inbound: Arc<dyn MessageChannel>,
    protocol_handlers: RwLock<Vec<Arc<dyn SubProtocolHandler>>>,
    lookup: RwLock<indexmap::IndexMap<String, Arc<dyn SubProtocolHandler>>>,
    default_handler: RwLock<Option<Arc<dyn SubProtocolHandler>>>,
    sessions: RwLock<HashMap<String, Arc<dyn WebSocketSession>>>,
}

impl SubProtocolWebSocketHandler {
    /// Spring: `new SubProtocolWebSocketHandler(clientInbound, clientOutbound)`; subscribe the
    /// handler to the client outbound channel.
    pub fn new(client_inbound: Arc<dyn MessageChannel>) -> Self {
        SubProtocolWebSocketHandler {
            client_inbound,
            protocol_handlers: RwLock::new(Vec::new()),
            lookup: RwLock::new(indexmap::IndexMap::new()),
            default_handler: RwLock::new(None),
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// Spring: `setProtocolHandlers`.
    pub fn set_protocol_handlers(
        &self,
        handlers: Vec<Arc<dyn SubProtocolHandler>>,
    ) -> Result<(), String> {
        self.protocol_handlers
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.lookup
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        for h in handlers {
            self.add_protocol_handler(h)?;
        }
        Ok(())
    }

    /// Spring: `addProtocolHandler`.
    pub fn add_protocol_handler(&self, handler: Arc<dyn SubProtocolHandler>) -> Result<(), String> {
        let protocols = handler.get_supported_protocols();
        if protocols.is_empty() {
            eprintln!("ultrafast-websocket: no sub-protocols for a SubProtocolHandler");
            return Ok(());
        }
        let mut lookup = self.lookup.write().unwrap_or_else(|e| e.into_inner());
        for p in protocols {
            if let Some(prev) = lookup.insert(p.clone(), handler.clone()) {
                if !Arc::ptr_eq(&prev, &handler) {
                    return Err(format!(
                        "Cannot map handler to protocol '{p}': already mapped to another handler."
                    ));
                }
            }
        }
        self.protocol_handlers
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .push(handler);
        Ok(())
    }

    /// Spring: `setDefaultProtocolHandler`.
    pub fn set_default_protocol_handler(
        &self,
        handler: Arc<dyn SubProtocolHandler>,
    ) -> Result<(), String> {
        *self
            .default_handler
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(handler.clone());
        if self
            .protocol_handlers
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            self.set_protocol_handlers(vec![handler])?;
        }
        Ok(())
    }

    /// Spring: `findProtocolHandler`.
    pub fn find_protocol_handler(
        &self,
        session: &Arc<dyn WebSocketSession>,
    ) -> Result<Arc<dyn SubProtocolHandler>, String> {
        let protocol = session.get_accepted_protocol().filter(|p| !p.is_empty());
        if let Some(p) = protocol {
            let lookup = self.lookup.read().unwrap_or_else(|e| e.into_inner());
            return lookup
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&p))
                .map(|(_, h)| h.clone())
                .ok_or_else(|| {
                    format!(
                        "No handler for '{p}' among {:?}",
                        lookup.keys().collect::<Vec<_>>()
                    )
                });
        }
        if let Some(d) = self
            .default_handler
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(d);
        }
        let handlers = self
            .protocol_handlers
            .read()
            .unwrap_or_else(|e| e.into_inner());
        if handlers.len() == 1 {
            return Ok(handlers[0].clone());
        }
        Err("Multiple protocol handlers configured and no protocol was negotiated. Consider configuring a default SubProtocolHandler.".into())
    }

    /// The open sessions (Spring: the `sessions` field).
    pub fn session_ids(&self) -> Vec<String> {
        self.sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    /// Closes every session with `GOING_AWAY` (Spring: `stop`).
    pub fn close_all(&self) {
        let sessions: Vec<_> = self
            .sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, s)| s)
            .collect();
        for s in sessions {
            let _ = s.close(CloseStatus::GOING_AWAY);
        }
    }
}

impl WebSocketHandler for SubProtocolWebSocketHandler {
    fn after_connection_established(
        &self,
        session: &Arc<dyn WebSocketSession>,
    ) -> Result<(), BoxError> {
        if !session.is_open() {
            return Ok(());
        }
        self.sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.get_id(), session.clone());
        let handler = self.find_protocol_handler(session)?;
        handler.after_session_started(session, &self.client_inbound);
        Ok(())
    }

    fn handle_message(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: WebSocketMessage,
    ) -> Result<(), BoxError> {
        let handler = self.find_protocol_handler(session)?;
        handler.handle_message_from_client(session, &message, &self.client_inbound);
        Ok(())
    }

    fn after_connection_closed(
        &self,
        session: &Arc<dyn WebSocketSession>,
        status: &CloseStatus,
    ) -> Result<(), BoxError> {
        self.sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&session.get_id());
        let handler = self.find_protocol_handler(session)?;
        handler.after_session_ended(session, status, &self.client_inbound);
        Ok(())
    }

    fn get_sub_protocols(&self) -> Vec<String> {
        self.lookup
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }
}

impl MessageHandler for SubProtocolWebSocketHandler {
    /// Spring: `handleMessage(Message)`: messages from the client outbound channel.
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        let Some(session_id) = SimpMessageHeaderAccessor::session_id_of(message.get_headers())
        else {
            return Ok(());
        };
        let session = self
            .sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&session_id)
            .cloned();
        let Some(session) = session else {
            // The broker may not have removed the session yet.
            return Ok(());
        };
        match self.find_protocol_handler(&session) {
            Ok(h) => h.handle_message_to_client(&session, &message),
            Err(e) => eprintln!("ultrafast-websocket: {e}"),
        }
        Ok(())
    }
}
