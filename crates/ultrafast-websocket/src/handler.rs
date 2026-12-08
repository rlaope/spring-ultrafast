//! Sessions and handlers. Spring: `WebSocketSession`, `WebSocketHandler`,
//! `AbstractWebSocketHandler`, `SubProtocolCapable` and `ExceptionWebSocketHandlerDecorator`.

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_messaging::{Principal, SessionAttributes};
use ultrafast_web::HttpHeaders;

use crate::message::{
    BinaryMessage, CloseStatus, TextMessage, WebSocketExtension, WebSocketMessage,
};

/// A boxed error returned by handlers and sessions.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Spring: `org.springframework.web.socket.WebSocketSession`.
pub trait WebSocketSession: Send + Sync {
    /// Spring: `getId`.
    fn get_id(&self) -> String;
    /// Spring: `getUri` (path and query of the handshake request).
    fn get_uri(&self) -> Option<String>;
    /// Spring: `getHandshakeHeaders`.
    fn get_handshake_headers(&self) -> HttpHeaders;
    /// Spring: `getAttributes`: filled by handshake interceptors, shared with STOMP messages.
    fn get_attributes(&self) -> SessionAttributes;
    /// Spring: `getPrincipal`.
    fn get_principal(&self) -> Option<Arc<dyn Principal>>;
    /// Spring: `getAcceptedProtocol` (the negotiated sub-protocol).
    fn get_accepted_protocol(&self) -> Option<String>;
    /// Spring: `getExtensions`.
    fn get_extensions(&self) -> Vec<WebSocketExtension> {
        Vec::new()
    }
    /// Spring: `isOpen`.
    fn is_open(&self) -> bool;
    /// Spring: `sendMessage`. Never blocks: the frame is queued for the connection's writer.
    fn send_message(&self, message: WebSocketMessage) -> Result<(), BoxError>;
    /// Spring: `close(status)`.
    fn close(&self, status: CloseStatus) -> Result<(), BoxError>;
}

/// Spring: `org.springframework.web.socket.WebSocketHandler` with the dispatch of
/// `AbstractWebSocketHandler` (override `handle_text_message` and friends, or
/// `handle_message` itself) and `SubProtocolCapable#getSubProtocols`.
pub trait WebSocketHandler: Send + Sync {
    /// Spring: `afterConnectionEstablished`.
    fn after_connection_established(
        &self,
        _session: &Arc<dyn WebSocketSession>,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `handleMessage`: dispatches by message type.
    fn handle_message(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: WebSocketMessage,
    ) -> Result<(), BoxError> {
        match message {
            WebSocketMessage::Text(t) => self.handle_text_message(session, t),
            WebSocketMessage::Binary(b) => self.handle_binary_message(session, b),
            WebSocketMessage::Pong(p) => self.handle_pong_message(session, p),
            WebSocketMessage::Ping(_) => Ok(()),
        }
    }

    /// Spring: `AbstractWebSocketHandler#handleTextMessage`.
    fn handle_text_message(
        &self,
        _session: &Arc<dyn WebSocketSession>,
        _message: TextMessage,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `AbstractWebSocketHandler#handleBinaryMessage`.
    fn handle_binary_message(
        &self,
        _session: &Arc<dyn WebSocketSession>,
        _message: BinaryMessage,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `AbstractWebSocketHandler#handlePongMessage`.
    fn handle_pong_message(
        &self,
        _session: &Arc<dyn WebSocketSession>,
        _payload: Bytes,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `handleTransportError`.
    fn handle_transport_error(
        &self,
        _session: &Arc<dyn WebSocketSession>,
        _error: &(dyn std::error::Error + Send + Sync),
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `afterConnectionClosed`.
    fn after_connection_closed(
        &self,
        _session: &Arc<dyn WebSocketSession>,
        _status: &CloseStatus,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Spring: `supportsPartialMessages`.
    fn supports_partial_messages(&self) -> bool {
        false
    }

    /// Spring: `SubProtocolCapable#getSubProtocols` (empty: not sub-protocol capable).
    fn get_sub_protocols(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Spring: `org.springframework.web.socket.handler.ExceptionWebSocketHandlerDecorator`: an
/// error from the delegate closes the session with `SERVER_ERROR` instead of propagating.
/// The server wraps every handler in one.
pub struct ExceptionWebSocketHandlerDecorator {
    delegate: Arc<dyn WebSocketHandler>,
}

impl ExceptionWebSocketHandlerDecorator {
    /// Wraps `delegate`.
    pub fn new(delegate: Arc<dyn WebSocketHandler>) -> Self {
        ExceptionWebSocketHandlerDecorator { delegate }
    }

    /// Spring: `getDelegate`.
    pub fn get_delegate(&self) -> &Arc<dyn WebSocketHandler> {
        &self.delegate
    }

    /// Spring: `tryCloseWithError`.
    pub fn try_close_with_error(session: &Arc<dyn WebSocketSession>, error: &BoxError) {
        eprintln!(
            "ultrafast-websocket: closing session {} due to exception: {error}",
            session.get_id()
        );
        if session.is_open() {
            let _ = session.close(CloseStatus::SERVER_ERROR);
        }
    }

    fn guard(
        &self,
        session: &Arc<dyn WebSocketSession>,
        r: Result<(), BoxError>,
    ) -> Result<(), BoxError> {
        if let Err(e) = r {
            Self::try_close_with_error(session, &e);
        }
        Ok(())
    }
}

impl WebSocketHandler for ExceptionWebSocketHandlerDecorator {
    fn after_connection_established(
        &self,
        session: &Arc<dyn WebSocketSession>,
    ) -> Result<(), BoxError> {
        self.guard(session, self.delegate.after_connection_established(session))
    }

    fn handle_message(
        &self,
        session: &Arc<dyn WebSocketSession>,
        message: WebSocketMessage,
    ) -> Result<(), BoxError> {
        self.guard(session, self.delegate.handle_message(session, message))
    }

    fn handle_transport_error(
        &self,
        session: &Arc<dyn WebSocketSession>,
        error: &(dyn std::error::Error + Send + Sync),
    ) -> Result<(), BoxError> {
        self.guard(
            session,
            self.delegate.handle_transport_error(session, error),
        )
    }

    fn after_connection_closed(
        &self,
        session: &Arc<dyn WebSocketSession>,
        status: &CloseStatus,
    ) -> Result<(), BoxError> {
        if let Err(e) = self.delegate.after_connection_closed(session, status) {
            eprintln!(
                "ultrafast-websocket: unhandled exception after connection closed for {}: {e}",
                session.get_id()
            );
        }
        Ok(())
    }

    fn supports_partial_messages(&self) -> bool {
        self.delegate.supports_partial_messages()
    }

    fn get_sub_protocols(&self) -> Vec<String> {
        self.delegate.get_sub_protocols()
    }
}
