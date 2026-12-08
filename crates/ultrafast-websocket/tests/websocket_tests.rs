#![allow(non_snake_case)]
//! Ports of Spring's `TextMessageTests`, `WebSocketExtensionTests`,
//! `OriginHandshakeInterceptorTests`, `HandshakeInterceptorChainTests`,
//! `DefaultHandshakeHandlerTests`, `ExceptionWebSocketHandlerDecoratorTests`,
//! `StompSubProtocolHandlerTests` and `SubProtocolWebSocketHandlerTests`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use ultrafast_messaging::{
    ChannelInterceptor, ExecutorSubscribableChannel, ImmutableMessageChannelInterceptor, Message,
    MessageBuilder, MessageChannel, MessageHandler, MessageHeaderAccessor, MessagingException,
    MimeType, Principal, SessionAttributes, SimpMessageHeaderAccessor, SimpMessageType,
    SimplePrincipal, StompCommand, StompEncoder, StompHeaderAccessor, StubMessageChannel,
    SubscribableChannel,
};
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus};
use ultrafast_websocket::{
    BoxError, CloseStatus, DefaultHandshakeHandler, ExceptionWebSocketHandlerDecorator,
    HandshakeInterceptor, HandshakeInterceptorChain, OriginHandshakeInterceptor,
    RequestUpgradeStrategy, ServerHttpRequest, ServerHttpResponse, SessionEventKind,
    StompSessionEvent, StompSubProtocolHandler, SubProtocolHandler, SubProtocolWebSocketHandler,
    TextMessage, Upgrade, WebSocketExtension, WebSocketHandler, WebSocketHttpHeaders,
    WebSocketMessage, WebSocketSession,
};

// ------------------------------------------------------------------- test session

struct TestWebSocketSession {
    id: String,
    principal: Mutex<Option<Arc<dyn Principal>>>,
    protocol: Mutex<Option<String>>,
    open: AtomicBool,
    attributes: SessionAttributes,
    sent: Mutex<Vec<WebSocketMessage>>,
    close_status: Mutex<Option<CloseStatus>>,
}

impl TestWebSocketSession {
    fn new(id: &str) -> Arc<Self> {
        Arc::new(TestWebSocketSession {
            id: id.into(),
            principal: Mutex::new(None),
            protocol: Mutex::new(None),
            open: AtomicBool::new(true),
            attributes: SessionAttributes::new(),
            sent: Mutex::new(Vec::new()),
            close_status: Mutex::new(None),
        })
    }
    fn set_principal(&self, p: Arc<dyn Principal>) {
        *self.principal.lock().unwrap() = Some(p);
    }
    fn set_accepted_protocol(&self, p: &str) {
        *self.protocol.lock().unwrap() = Some(p.into());
    }
    fn sent(&self) -> Vec<WebSocketMessage> {
        self.sent.lock().unwrap().clone()
    }
    fn sent_text(&self, i: usize) -> String {
        self.sent()[i]
            .as_text()
            .expect("a text message")
            .to_string()
    }
    fn close_status(&self) -> Option<CloseStatus> {
        self.close_status.lock().unwrap().clone()
    }
}

impl WebSocketSession for TestWebSocketSession {
    fn get_id(&self) -> String {
        self.id.clone()
    }
    fn get_uri(&self) -> Option<String> {
        None
    }
    fn get_handshake_headers(&self) -> HttpHeaders {
        HttpHeaders::new()
    }
    fn get_attributes(&self) -> SessionAttributes {
        self.attributes.clone()
    }
    fn get_principal(&self) -> Option<Arc<dyn Principal>> {
        self.principal.lock().unwrap().clone()
    }
    fn get_accepted_protocol(&self) -> Option<String> {
        self.protocol.lock().unwrap().clone()
    }
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    fn send_message(&self, message: WebSocketMessage) -> Result<(), BoxError> {
        self.sent.lock().unwrap().push(message);
        Ok(())
    }
    fn close(&self, status: CloseStatus) -> Result<(), BoxError> {
        self.open.store(false, Ordering::SeqCst);
        *self.close_status.lock().unwrap() = Some(status);
        Ok(())
    }
}

fn dyn_session(s: &Arc<TestWebSocketSession>) -> Arc<dyn WebSocketSession> {
    s.clone()
}

/// A handler that does nothing (Spring: `mock(WebSocketHandler.class)` / `TextWebSocketHandler`).
struct NoopHandler(Vec<String>);

impl WebSocketHandler for NoopHandler {
    fn get_sub_protocols(&self) -> Vec<String> {
        self.0.clone()
    }
}

fn noop() -> Arc<dyn WebSocketHandler> {
    Arc::new(NoopHandler(Vec::new()))
}

// ------------------------------------------------------------------- TextMessageTests

#[test]
fn text_message_tests__to_string_with_ascii() {
    let expected = "foo,bar";
    let actual = TextMessage::new(expected);
    assert_eq!(actual.get_payload(), expected);
    assert!(actual.to_string().contains(expected));
}

#[test]
fn text_message_tests__to_string_with_multibyte_string() {
    let expected = "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}";
    let actual = TextMessage::new(expected);
    assert_eq!(actual.get_payload(), expected);
    assert!(actual.to_string().contains(expected));
}

// ----------------------------------------------------------- WebSocketExtensionTests

#[test]
fn web_socket_extension_tests__parse_header_single() {
    let extensions = WebSocketExtension::parse_extensions("x-test-extension ; foo=bar ; bar=baz");
    assert_eq!(extensions.len(), 1);
    let extension = &extensions[0];
    assert_eq!(extension.get_name(), "x-test-extension");
    assert_eq!(extension.get_parameters().len(), 2);
    assert_eq!(extension.get_parameters()["foo"], "bar");
    assert_eq!(extension.get_parameters()["bar"], "baz");
}

#[test]
fn web_socket_extension_tests__parse_header_multiple() {
    let extensions = WebSocketExtension::parse_extensions("x-foo-extension, x-bar-extension");
    let names: Vec<&str> = extensions.iter().map(|e| e.get_name()).collect();
    assert_eq!(names, ["x-foo-extension", "x-bar-extension"]);
}

// --------------------------------------------------- OriginHandshakeInterceptorTests

/// Spring's `AbstractHttpRequestTests` request: `http://localhost:80` (MockHttpServletRequest).
fn request_with_origin(origin: &str, server_name: &str) -> ServerHttpRequest {
    let mut headers = HttpHeaders::new();
    headers.add(HttpHeaders::ORIGIN, origin);
    headers.add("Host", server_name);
    ServerHttpRequest::new(HttpMethod::GET, "/", headers)
}

fn before(i: &OriginHandshakeInterceptor, req: &ServerHttpRequest) -> (bool, ServerHttpResponse) {
    let mut res = ServerHttpResponse::new();
    let ok = i
        .before_handshake(req, &mut res, &noop(), &SessionAttributes::new())
        .unwrap();
    (ok, res)
}

fn forbidden(res: &ServerHttpResponse) -> bool {
    res.get_status() == HttpStatus::FORBIDDEN.value()
}

#[test]
fn origin_handshake_interceptor_tests__invalid_input() {
    assert!(OriginHandshakeInterceptor::with_allowed_origins(None).is_err());
}

#[test]
fn origin_handshake_interceptor_tests__origin_value_match() {
    let req = request_with_origin("https://mydomain1.example", "localhost");
    let i =
        OriginHandshakeInterceptor::with_allowed_origins(Some(vec!["https://mydomain1.example"]))
            .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(ok);
    assert!(!forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__origin_value_no_match() {
    let req = request_with_origin("https://mydomain1.example", "localhost");
    let i =
        OriginHandshakeInterceptor::with_allowed_origins(Some(vec!["https://mydomain2.example"]))
            .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(!ok);
    assert!(forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__origin_list_match() {
    let req = request_with_origin("https://mydomain2.example", "localhost");
    let i = OriginHandshakeInterceptor::with_allowed_origins(Some(vec![
        "https://mydomain1.example",
        "https://mydomain2.example",
        "http://mydomain3.example",
    ]))
    .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(ok);
    assert!(!forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__origin_list_no_match() {
    let req = request_with_origin("http://www.mydomain4.example/", "localhost");
    let i = OriginHandshakeInterceptor::with_allowed_origins(Some(vec![
        "https://mydomain1.example",
        "https://mydomain2.example",
        "http://mydomain3.example",
    ]))
    .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(!ok);
    assert!(forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__origin_no_match_with_null_hostile_collection() {
    let req = request_with_origin("http://www.mydomain4.example/", "localhost");
    let i = OriginHandshakeInterceptor::new();
    i.set_allowed_origins(Some(vec!["https://mydomain1.example"]))
        .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(!ok);
    assert!(forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__origin_match_all() {
    let req = request_with_origin("https://mydomain1.example", "localhost");
    let i = OriginHandshakeInterceptor::new();
    i.set_allowed_origins(Some(vec!["*"])).unwrap();
    let (ok, res) = before(&i, &req);
    assert!(ok);
    assert!(!forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__same_origin_match_with_empty_allowed_origins() {
    let req = request_with_origin("http://mydomain2.example", "mydomain2.example");
    let i = OriginHandshakeInterceptor::with_allowed_origins(Some(vec![])).unwrap();
    let (ok, res) = before(&i, &req);
    assert!(ok);
    assert!(!forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__same_origin_match_with_allowed_origins() {
    let req = request_with_origin("http://mydomain2.example", "mydomain2.example");
    let i =
        OriginHandshakeInterceptor::with_allowed_origins(Some(vec!["http://mydomain1.example"]))
            .unwrap();
    let (ok, res) = before(&i, &req);
    assert!(ok);
    assert!(!forbidden(&res));
}

#[test]
fn origin_handshake_interceptor_tests__same_origin_no_match() {
    let req = request_with_origin("http://mydomain3.example", "mydomain2.example");
    let i = OriginHandshakeInterceptor::with_allowed_origins(Some(vec![])).unwrap();
    let (ok, res) = before(&i, &req);
    assert!(!ok);
    assert!(forbidden(&res));
}

// --------------------------------------------------- HandshakeInterceptorChainTests

#[derive(Default)]
struct RecordingInterceptor {
    name: &'static str,
    result: bool,
    calls: Arc<Mutex<Vec<String>>>,
}

impl HandshakeInterceptor for RecordingInterceptor {
    fn before_handshake(
        &self,
        _request: &ServerHttpRequest,
        _response: &mut ServerHttpResponse,
        _handler: &Arc<dyn WebSocketHandler>,
        _attributes: &SessionAttributes,
    ) -> Result<bool, BoxError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{}.before", self.name));
        Ok(self.result)
    }
    fn after_handshake(
        &self,
        _request: &ServerHttpRequest,
        _response: &mut ServerHttpResponse,
        _handler: &Arc<dyn WebSocketHandler>,
        error: Option<&BoxError>,
    ) {
        assert!(error.is_none());
        self.calls
            .lock()
            .unwrap()
            .push(format!("{}.after", self.name));
    }
}

fn chain(results: [bool; 3]) -> (HandshakeInterceptorChain, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let interceptors: Vec<Arc<dyn HandshakeInterceptor>> = ["i1", "i2", "i3"]
        .iter()
        .zip(results)
        .map(|(n, r)| {
            Arc::new(RecordingInterceptor {
                name: n,
                result: r,
                calls: calls.clone(),
            }) as Arc<dyn HandshakeInterceptor>
        })
        .collect();
    (HandshakeInterceptorChain::new(interceptors, noop()), calls)
}

fn plain_request() -> ServerHttpRequest {
    ServerHttpRequest::new(HttpMethod::GET, "/", HttpHeaders::new())
}

#[test]
fn handshake_interceptor_chain_tests__success() {
    let (chain, calls) = chain([true, true, true]);
    let mut res = ServerHttpResponse::new();
    assert!(
        chain
            .apply_before_handshake(&plain_request(), &mut res, &SessionAttributes::new())
            .unwrap()
    );
    assert_eq!(
        *calls.lock().unwrap(),
        ["i1.before", "i2.before", "i3.before"]
    );
}

#[test]
fn handshake_interceptor_chain_tests__apply_before_handshake_with_false_return_value() {
    let (chain, calls) = chain([true, false, true]);
    let mut res = ServerHttpResponse::new();
    assert!(
        !chain
            .apply_before_handshake(&plain_request(), &mut res, &SessionAttributes::new())
            .unwrap()
    );
    assert_eq!(
        *calls.lock().unwrap(),
        ["i1.before", "i2.before", "i1.after"]
    );
}

#[test]
fn handshake_interceptor_chain_tests__apply_after_handshake_only() {
    let (chain, calls) = chain([true, true, true]);
    let mut res = ServerHttpResponse::new();
    chain.apply_after_handshake(&plain_request(), &mut res, None);
    assert!(calls.lock().unwrap().is_empty());
}

// ------------------------------------------------------ DefaultHandshakeHandlerTests

#[derive(Default)]
struct RecordingStrategy {
    supported_extensions: Vec<WebSocketExtension>,
    upgrades: Mutex<Vec<Upgrade>>,
}

impl RequestUpgradeStrategy for RecordingStrategy {
    fn get_supported_extensions(&self, _request: &ServerHttpRequest) -> Vec<WebSocketExtension> {
        self.supported_extensions.clone()
    }
    fn upgrade(
        &self,
        _request: &ServerHttpRequest,
        _response: &mut ServerHttpResponse,
        upgrade: &Upgrade,
        _user: Option<Arc<dyn Principal>>,
        _handler: &Arc<dyn WebSocketHandler>,
        _attributes: &SessionAttributes,
    ) -> Result<(), BoxError> {
        self.upgrades.lock().unwrap().push(upgrade.clone());
        Ok(())
    }
}

fn init_headers() -> WebSocketHttpHeaders {
    let mut h = WebSocketHttpHeaders::new();
    h.set_upgrade("WebSocket");
    h.set_connection("Upgrade");
    h.set_sec_websocket_version("13");
    h.set_sec_websocket_key("82/ZS2YHjEnUN97HLL8tbw==");
    h
}

fn handshake(
    strategy: Arc<RecordingStrategy>,
    configure: impl FnOnce(&mut DefaultHandshakeHandler),
    headers: WebSocketHttpHeaders,
    handler: Arc<dyn WebSocketHandler>,
) -> Upgrade {
    let mut hh = DefaultHandshakeHandler::new(strategy.clone());
    configure(&mut hh);
    let req = ServerHttpRequest::new(HttpMethod::GET, "/", headers.0);
    let mut res = ServerHttpResponse::new();
    assert!(
        hh.do_handshake(&req, &mut res, &handler, &SessionAttributes::new())
            .unwrap()
    );
    strategy.upgrades.lock().unwrap().pop().expect("upgraded")
}

#[test]
fn default_handshake_handler_tests__supported_sub_protocols() {
    let mut headers = init_headers();
    headers.set_sec_websocket_protocol("STOMP");
    let upgrade = handshake(
        Arc::new(RecordingStrategy::default()),
        |h| h.set_supported_protocols(&["stomp", "mqtt"]),
        headers,
        noop(),
    );
    assert_eq!(upgrade.sub_protocol.as_deref(), Some("STOMP"));
    assert!(upgrade.extensions.is_empty());
}

#[test]
fn default_handshake_handler_tests__supported_extensions() {
    let extension1 = WebSocketExtension::new("ext1");
    let extension2 = WebSocketExtension::new("ext2");
    let strategy = Arc::new(RecordingStrategy {
        supported_extensions: vec![extension1.clone()],
        ..Default::default()
    });
    let mut headers = init_headers();
    headers.set_sec_websocket_extensions(&[extension1.clone(), extension2]);
    let upgrade = handshake(strategy, |_| {}, headers, noop());
    assert_eq!(upgrade.sub_protocol, None);
    assert_eq!(upgrade.extensions, vec![extension1]);
}

#[test]
fn default_handshake_handler_tests__sub_protocol_capable_handler() {
    let mut headers = init_headers();
    headers.set_sec_websocket_protocol("v11.stomp");
    let handler: Arc<dyn WebSocketHandler> =
        Arc::new(NoopHandler(vec!["v12.stomp".into(), "v11.stomp".into()]));
    let upgrade = handshake(
        Arc::new(RecordingStrategy::default()),
        |_| {},
        headers,
        handler,
    );
    assert_eq!(upgrade.sub_protocol.as_deref(), Some("v11.stomp"));
}

#[test]
fn default_handshake_handler_tests__sub_protocol_capable_handler_no_match() {
    let mut headers = init_headers();
    headers.set_sec_websocket_protocol("v10.stomp");
    let handler: Arc<dyn WebSocketHandler> =
        Arc::new(NoopHandler(vec!["v12.stomp".into(), "v11.stomp".into()]));
    let upgrade = handshake(
        Arc::new(RecordingStrategy::default()),
        |_| {},
        headers,
        handler,
    );
    assert_eq!(upgrade.sub_protocol, None);
}

// ------------------------------------------- ExceptionWebSocketHandlerDecoratorTests

struct FailingHandler;

impl WebSocketHandler for FailingHandler {
    fn after_connection_established(&self, _s: &Arc<dyn WebSocketSession>) -> Result<(), BoxError> {
        Err("error".into())
    }
    fn handle_message(
        &self,
        _s: &Arc<dyn WebSocketSession>,
        _m: WebSocketMessage,
    ) -> Result<(), BoxError> {
        Err("error".into())
    }
    fn handle_transport_error(
        &self,
        _s: &Arc<dyn WebSocketSession>,
        _e: &(dyn std::error::Error + Send + Sync),
    ) -> Result<(), BoxError> {
        Err("error".into())
    }
    fn after_connection_closed(
        &self,
        _s: &Arc<dyn WebSocketSession>,
        _c: &CloseStatus,
    ) -> Result<(), BoxError> {
        Err("error".into())
    }
}

fn decorator() -> (
    ExceptionWebSocketHandlerDecorator,
    Arc<TestWebSocketSession>,
) {
    (
        ExceptionWebSocketHandlerDecorator::new(Arc::new(FailingHandler)),
        TestWebSocketSession::new("s1"),
    )
}

#[test]
fn exception_web_socket_handler_decorator_tests__after_connection_established() {
    let (d, session) = decorator();
    d.after_connection_established(&dyn_session(&session))
        .unwrap();
    assert_eq!(session.close_status(), Some(CloseStatus::SERVER_ERROR));
}

#[test]
fn exception_web_socket_handler_decorator_tests__handle_message() {
    let (d, session) = decorator();
    d.handle_message(&dyn_session(&session), WebSocketMessage::text("payload"))
        .unwrap();
    assert_eq!(session.close_status(), Some(CloseStatus::SERVER_ERROR));
}

#[test]
fn exception_web_socket_handler_decorator_tests__handle_transport_error() {
    let (d, session) = decorator();
    let err = std::io::Error::other("transport error");
    d.handle_transport_error(&dyn_session(&session), &err)
        .unwrap();
    assert_eq!(session.close_status(), Some(CloseStatus::SERVER_ERROR));
}

#[test]
fn exception_web_socket_handler_decorator_tests__after_connection_closed() {
    let (d, session) = decorator();
    d.after_connection_closed(&dyn_session(&session), &CloseStatus::NORMAL)
        .unwrap();
    assert_eq!(session.close_status(), None);
}

// ------------------------------------------------------ StompSubProtocolHandlerTests

fn stomp_setup() -> (
    StompSubProtocolHandler,
    Arc<TestWebSocketSession>,
    StubMessageChannel,
) {
    let session = TestWebSocketSession::new("s1");
    session.set_principal(SimplePrincipal::named("joe"));
    (
        StompSubProtocolHandler::new(),
        session,
        StubMessageChannel::new(),
    )
}

fn channel_of(c: &StubMessageChannel) -> Arc<dyn MessageChannel> {
    Arc::new(c.clone())
}

fn empty(headers: &MessageHeaderAccessor) -> Message<Bytes> {
    MessageBuilder::create_message(Bytes::new(), headers.get_message_headers())
}

fn stomp_text(command: StompCommand, headers: &[&str]) -> WebSocketMessage {
    let mut s = format!("{}\n", command.name());
    for h in headers {
        s.push_str(h);
        s.push('\n');
    }
    s.push_str("\n\0");
    WebSocketMessage::text(s)
}

fn encode(a: &StompHeaderAccessor) -> WebSocketMessage {
    let m = MessageBuilder::create_message(Bytes::new(), a.get_message_headers());
    WebSocketMessage::text(String::from_utf8(StompEncoder::new().encode(&m).unwrap()).unwrap())
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_connected_frame() {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::CONNECTED);
    h.handle_message_to_client(&dyn_session(&session), &empty(&a));
    assert_eq!(session.sent().len(), 1);
    assert_eq!(session.sent_text(0), "CONNECTED\nuser-name:joe\n\n\0");
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_simp_connect_ack() {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::CONNECT);
    a.set_heartbeat(10000, 10000);
    a.set_accept_version("1.0,1.1,1.2");
    let connect = empty(&a);
    let ack = SimpMessageHeaderAccessor::create_with(SimpMessageType::CONNECT_ACK);
    ack.set_message_header(SimpMessageHeaderAccessor::CONNECT_MESSAGE_HEADER, connect);
    ack.set_heartbeat_header(Some([15000, 15000]));
    h.handle_message_to_client(&dyn_session(&session), &empty(&ack));
    assert_eq!(session.sent().len(), 1);
    assert_eq!(
        session.sent_text(0),
        "CONNECTED\nversion:1.2\nheart-beat:15000,15000\nuser-name:joe\n\n\0"
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_simp_connect_ack_default_heart_beat()
 {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::CONNECT);
    a.set_heartbeat(10000, 10000);
    a.set_accept_version("1.0");
    let connect = empty(&a);
    let ack = SimpMessageHeaderAccessor::create_with(SimpMessageType::CONNECT_ACK);
    ack.set_message_header(SimpMessageHeaderAccessor::CONNECT_MESSAGE_HEADER, connect);
    h.handle_message_to_client(&dyn_session(&session), &empty(&ack));
    assert_eq!(
        session.sent_text(0),
        "CONNECTED\nversion:1.0\nheart-beat:0,0\nuser-name:joe\n\n\0"
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_simp_disconnect_ack() {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::DISCONNECT);
    let disconnect = empty(&a);
    let ack = SimpMessageHeaderAccessor::create_with(SimpMessageType::DISCONNECT_ACK);
    ack.set_message_header(
        SimpMessageHeaderAccessor::DISCONNECT_MESSAGE_HEADER,
        disconnect,
    );
    h.handle_message_to_client(&dyn_session(&session), &empty(&ack));
    assert_eq!(session.sent().len(), 1);
    assert_eq!(
        session.sent_text(0),
        "ERROR\nmessage:Session closed.\ncontent-length:0\n\n\0"
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_simp_disconnect_ack_and_receipt()
{
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::DISCONNECT);
    a.set_receipt(Some("message-123"));
    let disconnect = empty(&a);
    let ack = SimpMessageHeaderAccessor::create_with(SimpMessageType::DISCONNECT_ACK);
    ack.set_message_header(
        SimpMessageHeaderAccessor::DISCONNECT_MESSAGE_HEADER,
        disconnect,
    );
    h.handle_message_to_client(&dyn_session(&session), &empty(&ack));
    assert_eq!(
        session.sent_text(0),
        "RECEIPT\nreceipt-id:message-123\n\n\0"
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_simp_heartbeat() {
    let (h, session, _) = stomp_setup();
    let a = SimpMessageHeaderAccessor::create_with(SimpMessageType::HEARTBEAT);
    a.set_session_id(Some("s1"));
    a.set_user(Some(SimplePrincipal::named("joe")));
    h.handle_message_to_client(&dyn_session(&session), &empty(&a));
    assert_eq!(session.sent().len(), 1);
    assert_eq!(session.sent_text(0), "\n");
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_user_destination() {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::MESSAGE);
    a.set_message_id(Some("mess0"));
    a.set_subscription_id(Some("sub0"));
    a.set_destination(Some("/queue/foo-user123"));
    a.set_native_header(
        SimpMessageHeaderAccessor::ORIGINAL_DESTINATION,
        Some("/user/queue/foo"),
    );
    h.handle_message_to_client(&dyn_session(&session), &empty(&a));
    assert_eq!(session.sent().len(), 1);
    let text = session.sent_text(0);
    assert!(text.contains("destination:/user/queue/foo\n"), "{text}");
    assert!(!text.contains(SimpMessageHeaderAccessor::ORIGINAL_DESTINATION));
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_to_client_with_binary_web_socket_message() {
    let (h, session, _) = stomp_setup();
    let a = StompHeaderAccessor::create(StompCommand::MESSAGE);
    a.set_message_id(Some("mess0"));
    a.set_subscription_id(Some("sub0"));
    a.set_content_type(MimeType::application_octet_stream());
    a.set_destination(Some("/queue/foo"));
    let headers = a.get_message_headers();
    let message = MessageBuilder::create_message(Bytes::from_static(&[0]), headers.clone());
    h.handle_message_to_client(&dyn_session(&session), &message);
    assert_eq!(session.sent().len(), 1);
    assert!(matches!(session.sent()[0], WebSocketMessage::Binary(_)));
    let message = MessageBuilder::create_message(Bytes::new(), headers);
    h.handle_message_to_client(&dyn_session(&session), &message);
    assert_eq!(session.sent().len(), 2);
    assert!(matches!(session.sent()[1], WebSocketMessage::Text(_)));
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_from_client() {
    let (h, session, channel) = stomp_setup();
    let ws = stomp_text(
        StompCommand::STOMP,
        &[
            "login:guest",
            "passcode:guest",
            "accept-version:1.1,1.0",
            "heart-beat:10000,10000",
        ],
    );
    let out = channel_of(&channel);
    h.after_session_started(&dyn_session(&session), &out);
    h.handle_message_from_client(&dyn_session(&session), &ws, &out);
    let messages = channel.get_messages();
    assert_eq!(messages.len(), 1);
    let actual = &messages[0];
    let hd = actual.get_headers();
    assert_eq!(
        SimpMessageHeaderAccessor::session_id_of(hd).as_deref(),
        Some("s1")
    );
    assert!(SimpMessageHeaderAccessor::session_attributes_of(hd).is_some());
    assert_eq!(
        SimpMessageHeaderAccessor::user_of(hd).unwrap().get_name(),
        "joe"
    );
    assert_eq!(
        SimpMessageHeaderAccessor::heartbeat_of(hd),
        Some([10000, 10000])
    );
    let stomp = StompHeaderAccessor::wrap(actual);
    assert_eq!(stomp.get_command(), Some(StompCommand::STOMP));
    assert_eq!(stomp.get_login().as_deref(), Some("guest"));
    assert_eq!(stomp.get_passcode().as_deref(), Some("guest"));
    assert_eq!(stomp.get_heartbeat(), [10000, 10000]);
    let accept: Vec<String> = stomp.get_accept_version().into_iter().collect();
    assert_eq!(accept, ["1.0", "1.1"]);
    assert!(session.sent().is_empty());
}

struct MutabilityProbe(Arc<Mutex<Option<bool>>>);

impl ChannelInterceptor for MutabilityProbe {
    fn pre_send(&self, message: Message<Bytes>, _c: &dyn MessageChannel) -> Option<Message<Bytes>> {
        let a = MessageHeaderAccessor::get_accessor(message.get_headers()).unwrap();
        *self.0.lock().unwrap() = Some(a.is_mutable());
        Some(message)
    }
}

fn mutability_with(immutable_interceptor: bool) -> Option<bool> {
    let session = TestWebSocketSession::new("s1");
    let mutable = Arc::new(Mutex::new(None));
    let channel = ExecutorSubscribableChannel::new();
    channel.add_interceptor(Arc::new(MutabilityProbe(mutable.clone())));
    if immutable_interceptor {
        channel.add_interceptor(Arc::new(ImmutableMessageChannelInterceptor));
    }
    let h = StompSubProtocolHandler::new();
    let out: Arc<dyn MessageChannel> = Arc::new(channel);
    h.after_session_started(&dyn_session(&session), &out);
    h.handle_message_from_client(
        &dyn_session(&session),
        &stomp_text(StompCommand::CONNECT, &[]),
        &out,
    );
    *mutable.lock().unwrap()
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_from_client_with_immutable_message_interceptor()
{
    assert_eq!(mutability_with(true), Some(true));
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_from_client_without_immutable_message_interceptor()
 {
    assert_eq!(mutability_with(false), Some(false));
}

struct AuthenticationInterceptor(&'static str);

impl ChannelInterceptor for AuthenticationInterceptor {
    fn pre_send(&self, message: Message<Bytes>, _c: &dyn MessageChannel) -> Option<Message<Bytes>> {
        StompHeaderAccessor::get_accessor(message.get_headers())
            .unwrap()
            .set_user(Some(SimplePrincipal::named(self.0)));
        Some(message)
    }
}

#[derive(Default)]
struct CollectingHandler(Mutex<Vec<Message<Bytes>>>);

impl MessageHandler for CollectingHandler {
    fn handle_message(&self, message: Message<Bytes>) -> Result<(), MessagingException> {
        self.0.lock().unwrap().push(message);
        Ok(())
    }
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_from_client_with_token_authentication() {
    let (_, session, _) = stomp_setup();
    let channel = ExecutorSubscribableChannel::new();
    channel.add_interceptor(Arc::new(AuthenticationInterceptor("__pete__@gmail.com")));
    channel.add_interceptor(Arc::new(ImmutableMessageChannelInterceptor));
    let collector = Arc::new(CollectingHandler::default());
    channel.subscribe(collector.clone());
    let h = StompSubProtocolHandler::new();
    let out: Arc<dyn MessageChannel> = Arc::new(channel);
    h.after_session_started(&dyn_session(&session), &out);
    h.handle_message_from_client(
        &dyn_session(&session),
        &stomp_text(StompCommand::CONNECT, &[]),
        &out,
    );
    let messages = collector.0.lock().unwrap().clone();
    assert_eq!(messages.len(), 1);
    let user = SimpMessageHeaderAccessor::user_of(messages[0].get_headers()).unwrap();
    assert_eq!(user.get_name(), "__pete__@gmail.com");
    let a = StompHeaderAccessor::create(StompCommand::CONNECTED);
    h.handle_message_to_client(&dyn_session(&session), &empty(&a));
    assert_eq!(session.sent().len(), 1);
    assert_eq!(
        session.sent_text(0),
        "CONNECTED\nuser-name:__pete__@gmail.com\n\n\0"
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__handle_message_from_client_with_invalid_stomp_command() {
    let (h, session, channel) = stomp_setup();
    let out = channel_of(&channel);
    h.after_session_started(&dyn_session(&session), &out);
    h.handle_message_from_client(
        &dyn_session(&session),
        &WebSocketMessage::text("FOO\n\n\0"),
        &out,
    );
    assert!(channel.get_messages().is_empty());
    assert_eq!(session.sent().len(), 1);
    assert!(session.sent_text(0).starts_with("ERROR"));
}

#[test]
fn stomp_sub_protocol_handler_tests__event_publication() {
    let (h, session, channel) = stomp_setup();
    let events: Arc<Mutex<Vec<SessionEventKind>>> = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    h.set_event_publisher(Some(Arc::new(move |e: StompSessionEvent| {
        ev.lock().unwrap().push(e.kind)
    })));
    let out = channel_of(&channel);
    let s = dyn_session(&session);
    h.after_session_started(&s, &out);
    h.handle_message_from_client(
        &s,
        &encode(&StompHeaderAccessor::create(StompCommand::CONNECT)),
        &out,
    );
    h.handle_message_to_client(
        &s,
        &empty(&StompHeaderAccessor::create(StompCommand::CONNECTED)),
    );
    h.handle_message_from_client(
        &s,
        &encode(&StompHeaderAccessor::create(StompCommand::SUBSCRIBE)),
        &out,
    );
    h.handle_message_from_client(
        &s,
        &encode(&StompHeaderAccessor::create(StompCommand::UNSUBSCRIBE)),
        &out,
    );
    h.after_session_ended(&s, &CloseStatus::BAD_DATA, &out);
    assert_eq!(
        *events.lock().unwrap(),
        [
            SessionEventKind::Connect,
            SessionEventKind::Connected,
            SessionEventKind::Subscribe,
            SessionEventKind::Unsubscribe,
            SessionEventKind::Disconnect,
        ]
    );
}

#[test]
fn stomp_sub_protocol_handler_tests__event_publication_with_exceptions() {
    let (h, session, channel) = stomp_setup();
    h.set_event_publisher(Some(Arc::new(|_e: StompSessionEvent| {
        panic!("listener failure")
    })));
    let out = channel_of(&channel);
    let s = dyn_session(&session);
    h.after_session_started(&s, &out);
    h.handle_message_from_client(
        &s,
        &encode(&StompHeaderAccessor::create(StompCommand::CONNECT)),
        &out,
    );
    let actual = channel.get_messages();
    assert_eq!(actual.len(), 1);
    assert_eq!(
        StompHeaderAccessor::wrap(&actual[0]).get_command(),
        Some(StompCommand::CONNECT)
    );
    channel.reset();
    h.handle_message_to_client(
        &s,
        &empty(&StompHeaderAccessor::create(StompCommand::CONNECTED)),
    );
    assert_eq!(session.sent().len(), 1);
    assert_eq!(session.sent_text(0), "CONNECTED\nuser-name:joe\n\n\0");
    h.after_session_ended(&s, &CloseStatus::BAD_DATA, &out);
    let actual = channel.get_messages();
    assert_eq!(actual.len(), 1);
    let a = StompHeaderAccessor::wrap(&actual[0]);
    assert_eq!(a.get_command(), Some(StompCommand::DISCONNECT));
    assert_eq!(a.get_session_id().as_deref(), Some("s1"));
    assert_eq!(a.get_user().unwrap().get_name(), "joe");
}

// --------------------------------------------------- SubProtocolWebSocketHandlerTests

struct MockProtocolHandler {
    protocols: Vec<String>,
    started: Mutex<Vec<String>>,
}

impl MockProtocolHandler {
    fn new(protocols: &[&str]) -> Arc<Self> {
        Arc::new(MockProtocolHandler {
            protocols: protocols.iter().map(|s| s.to_string()).collect(),
            started: Mutex::new(Vec::new()),
        })
    }
    fn started(&self) -> usize {
        self.started.lock().unwrap().len()
    }
}

impl SubProtocolHandler for MockProtocolHandler {
    fn get_supported_protocols(&self) -> Vec<String> {
        self.protocols.clone()
    }
    fn handle_message_from_client(
        &self,
        _s: &Arc<dyn WebSocketSession>,
        _m: &WebSocketMessage,
        _o: &Arc<dyn MessageChannel>,
    ) {
    }
    fn handle_message_to_client(&self, _s: &Arc<dyn WebSocketSession>, _m: &Message<Bytes>) {}
    fn after_session_started(&self, s: &Arc<dyn WebSocketSession>, _o: &Arc<dyn MessageChannel>) {
        self.started.lock().unwrap().push(s.get_id());
    }
    fn after_session_ended(
        &self,
        _s: &Arc<dyn WebSocketSession>,
        _c: &CloseStatus,
        _o: &Arc<dyn MessageChannel>,
    ) {
    }
}

struct SubProtocolFixture {
    handler: SubProtocolWebSocketHandler,
    stomp: Arc<MockProtocolHandler>,
    mqtt: Arc<MockProtocolHandler>,
    default: Arc<MockProtocolHandler>,
    session: Arc<TestWebSocketSession>,
}

fn sub_protocol_fixture() -> SubProtocolFixture {
    SubProtocolFixture {
        handler: SubProtocolWebSocketHandler::new(Arc::new(StubMessageChannel::new())),
        stomp: MockProtocolHandler::new(&["v10.stomp", "v11.stomp", "v12.stomp"]),
        mqtt: MockProtocolHandler::new(&["MQTT"]),
        default: MockProtocolHandler::new(&["default"]),
        session: TestWebSocketSession::new("1"),
    }
}

impl SubProtocolFixture {
    fn both(&self) {
        self.handler
            .set_protocol_handlers(vec![self.stomp.clone(), self.mqtt.clone()])
            .unwrap();
    }
    fn establish(&self) -> Result<(), BoxError> {
        self.handler
            .after_connection_established(&dyn_session(&self.session))
    }
}

#[test]
fn sub_protocol_web_socket_handler_tests__sub_protocol_match() {
    let f = sub_protocol_fixture();
    f.both();
    f.session.set_accepted_protocol("v12.sToMp");
    f.establish().unwrap();
    assert_eq!(f.stomp.started(), 1);
    assert_eq!(f.mqtt.started(), 0);
}

#[test]
fn sub_protocol_web_socket_handler_tests__sub_protocol_default_handler_only() {
    let f = sub_protocol_fixture();
    f.handler
        .set_default_protocol_handler(f.stomp.clone())
        .unwrap();
    f.session.set_accepted_protocol("v12.sToMp");
    f.establish().unwrap();
    assert_eq!(f.stomp.started(), 1);
}

#[test]
fn sub_protocol_web_socket_handler_tests__sub_protocol_no_match() {
    let f = sub_protocol_fixture();
    f.handler
        .set_default_protocol_handler(f.default.clone())
        .unwrap();
    f.both();
    f.session.set_accepted_protocol("wamp");
    assert!(f.establish().is_err());
}

#[test]
fn sub_protocol_web_socket_handler_tests__null_sub_protocol() {
    let f = sub_protocol_fixture();
    f.handler
        .set_default_protocol_handler(f.default.clone())
        .unwrap();
    f.establish().unwrap();
    assert_eq!(f.default.started(), 1);
    assert_eq!(f.stomp.started(), 0);
    assert_eq!(f.mqtt.started(), 0);
}

#[test]
fn sub_protocol_web_socket_handler_tests__empty_sub_protocol() {
    let f = sub_protocol_fixture();
    f.session.set_accepted_protocol("");
    f.handler
        .set_default_protocol_handler(f.default.clone())
        .unwrap();
    f.establish().unwrap();
    assert_eq!(f.default.started(), 1);
    assert_eq!(f.stomp.started(), 0);
    assert_eq!(f.mqtt.started(), 0);
}

#[test]
fn sub_protocol_web_socket_handler_tests__no_sub_protocol_one_handler() {
    let f = sub_protocol_fixture();
    f.handler
        .set_protocol_handlers(vec![f.stomp.clone()])
        .unwrap();
    f.establish().unwrap();
    assert_eq!(f.stomp.started(), 1);
}

#[test]
fn sub_protocol_web_socket_handler_tests__no_sub_protocol_two_handlers() {
    let f = sub_protocol_fixture();
    f.both();
    assert!(f.establish().is_err());
}

#[test]
fn sub_protocol_web_socket_handler_tests__no_sub_protocol_no_default_handler() {
    let f = sub_protocol_fixture();
    f.both();
    assert!(f.establish().is_err());
}
