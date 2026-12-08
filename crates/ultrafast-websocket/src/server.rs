//! The server side: the upgrade strategy, the WebSocket session over tokio-tungstenite and
//! the web server that serves the webmvc dispatcher and WebSocket upgrades on one port.
//! Spring: `StandardWebSocketUpgradeStrategy` + `WebSocketHttpRequestHandler` mounted in the
//! servlet container that also runs the `DispatcherServlet`.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role};
use ultrafast_context::core::BoxError;
use ultrafast_context::{ApplicationContext, Lifecycle, SmartLifecycle, StandardEnvironment};
use ultrafast_messaging::{AntPathMatcher, PathMatcher, Principal, SessionAttributes};
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus};
use ultrafast_webmvc::Dispatcher;
use ultrafast_webmvc::server::{build_dispatcher, serve_one};

use crate::config::{WebSocketEndpoint, WebSocketMessageBroker};
use crate::handler::{ExceptionWebSocketHandlerDecorator, WebSocketHandler, WebSocketSession};
use crate::handshake::{
    DefaultHandshakeHandler, HandshakeInterceptor, HandshakeInterceptorChain,
    OriginHandshakeInterceptor, RequestUpgradeStrategy, ServerHttpRequest, ServerHttpResponse,
    Upgrade,
};
use crate::message::{
    BinaryMessage, CloseStatus, TextMessage, WebSocketHttpHeaders, WebSocketMessage,
};

static SESSION_IDS: AtomicU64 = AtomicU64::new(0);

enum Outbound {
    Message(WebSocketMessage),
    Close(CloseStatus),
}

/// A session over a tokio-tungstenite stream. Sends are queued to the connection's writer
/// task, so `send_message` never blocks (Spring: `ConcurrentWebSocketSessionDecorator`).
pub struct TungsteniteSession {
    id: String,
    uri: String,
    headers: HttpHeaders,
    attributes: SessionAttributes,
    principal: Option<Arc<dyn Principal>>,
    protocol: Option<String>,
    open: AtomicBool,
    tx: mpsc::UnboundedSender<Outbound>,
}

impl WebSocketSession for TungsteniteSession {
    fn get_id(&self) -> String {
        self.id.clone()
    }
    fn get_uri(&self) -> Option<String> {
        Some(self.uri.clone())
    }
    fn get_handshake_headers(&self) -> HttpHeaders {
        self.headers.clone()
    }
    fn get_attributes(&self) -> SessionAttributes {
        self.attributes.clone()
    }
    fn get_principal(&self) -> Option<Arc<dyn Principal>> {
        self.principal.clone()
    }
    fn get_accepted_protocol(&self) -> Option<String> {
        self.protocol.clone()
    }
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    fn send_message(&self, message: WebSocketMessage) -> Result<(), crate::handler::BoxError> {
        if !self.is_open() {
            return Err(format!("session {} is closed", self.id).into());
        }
        self.tx
            .send(Outbound::Message(message))
            .map_err(|_| format!("session {} is closed", self.id).into())
    }
    fn close(&self, status: CloseStatus) -> Result<(), crate::handler::BoxError> {
        if self.open.swap(false, Ordering::SeqCst) {
            let _ = self.tx.send(Outbound::Close(status));
        }
        Ok(())
    }
}

fn to_ws(message: WebSocketMessage) -> WsMessage {
    match message {
        WebSocketMessage::Text(t) => WsMessage::text(t.get_payload().to_string()),
        WebSocketMessage::Binary(b) => WsMessage::binary(b.get_payload().clone()),
        WebSocketMessage::Ping(p) => WsMessage::Ping(p),
        WebSocketMessage::Pong(p) => WsMessage::Pong(p),
    }
}

/// Runs one upgraded connection: the handler's callbacks on a reader loop, a writer task for
/// queued frames.
async fn run_session<S>(
    stream: WebSocketStream<S>,
    handler: Arc<dyn WebSocketHandler>,
    session: Arc<TungsteniteSession>,
    mut rx: mpsc::UnboundedReceiver<Outbound>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut source) = stream.split();
    let writer = tokio::spawn(async move {
        while let Some(out) = rx.recv().await {
            match out {
                Outbound::Message(m) => {
                    if sink.send(to_ws(m)).await.is_err() {
                        break;
                    }
                }
                Outbound::Close(status) => {
                    let _ = sink
                        .send(WsMessage::Close(Some(CloseFrame {
                            code: CloseCode::from(status.get_code()),
                            reason: status.get_reason().unwrap_or_default().into(),
                        })))
                        .await;
                    break;
                }
            }
        }
        let _ = sink.close().await;
    });
    let dyn_session: Arc<dyn WebSocketSession> = session.clone();
    let _ = handler.after_connection_established(&dyn_session);
    let mut status = CloseStatus::NO_CLOSE_FRAME;
    while session.is_open() {
        match source.next().await {
            Some(Ok(WsMessage::Text(t))) => {
                let m = WebSocketMessage::Text(TextMessage::new(t.as_str()));
                let _ = handler.handle_message(&dyn_session, m);
            }
            Some(Ok(WsMessage::Binary(b))) => {
                let m = WebSocketMessage::Binary(BinaryMessage::new(b));
                let _ = handler.handle_message(&dyn_session, m);
            }
            Some(Ok(WsMessage::Pong(p))) => {
                let _ = handler.handle_message(&dyn_session, WebSocketMessage::Pong(p));
            }
            Some(Ok(WsMessage::Ping(_))) | Some(Ok(WsMessage::Frame(_))) => {}
            Some(Ok(WsMessage::Close(frame))) => {
                status = frame
                    .map(|f| CloseStatus::new(u16::from(f.code), Some(f.reason.as_str())))
                    .unwrap_or(CloseStatus::NO_STATUS_CODE);
                break;
            }
            Some(Err(e)) => {
                let _ = handler.handle_transport_error(&dyn_session, &e);
                break;
            }
            None => break,
        }
    }
    if !session.is_open() && status == CloseStatus::NO_CLOSE_FRAME {
        status = CloseStatus::NORMAL;
    }
    session.open.store(false, Ordering::SeqCst);
    let _ = session.tx.send(Outbound::Close(status.clone()));
    let _ = handler.after_connection_closed(&dyn_session, &status);
    let _ = writer.await;
}

/// What a successful upgrade decision hands to the server.
type Accepted = (
    Upgrade,
    Option<Arc<dyn Principal>>,
    Arc<dyn WebSocketHandler>,
    SessionAttributes,
);

/// The result of a successful upgrade decision, consumed by the server.
#[derive(Default)]
struct Pending {
    upgrade: Option<Accepted>,
}

/// Spring: `RequestUpgradeStrategy` for hyper: writes the `101` headers; the server then
/// takes over the connection.
#[derive(Default)]
struct HyperUpgradeStrategy {
    pending: Mutex<Pending>,
}

impl RequestUpgradeStrategy for HyperUpgradeStrategy {
    fn upgrade(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        upgrade: &Upgrade,
        user: Option<Arc<dyn Principal>>,
        handler: &Arc<dyn WebSocketHandler>,
        attributes: &SessionAttributes,
    ) -> Result<(), crate::handler::BoxError> {
        let key = request
            .headers
            .get_first(WebSocketHttpHeaders::SEC_WEBSOCKET_KEY)
            .ok_or("missing Sec-WebSocket-Key")?;
        response.set_status_code(HttpStatus::SWITCHING_PROTOCOLS);
        response.headers.set("Upgrade", "websocket");
        response.headers.set("Connection", "Upgrade");
        response.headers.set(
            WebSocketHttpHeaders::SEC_WEBSOCKET_ACCEPT,
            derive_accept_key(key.as_bytes()),
        );
        if let Some(p) = &upgrade.sub_protocol {
            response
                .headers
                .set(WebSocketHttpHeaders::SEC_WEBSOCKET_PROTOCOL, p.clone());
        }
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade = Some((upgrade.clone(), user, handler.clone(), attributes.clone()));
        Ok(())
    }
}

/// One mapped WebSocket endpoint. Spring: a `WebSocketHttpRequestHandler` in the
/// `HandlerMapping` of `WebSocketHandlerRegistry`/`StompEndpointRegistry`.
#[derive(Clone)]
pub struct EndpointMapping {
    /// Ant-style path patterns.
    pub paths: Vec<String>,
    /// The handler (wrapped in [`ExceptionWebSocketHandlerDecorator`]).
    pub handler: Arc<dyn WebSocketHandler>,
    /// Handshake interceptors; an [`OriginHandshakeInterceptor`] is always last.
    pub interceptors: Vec<Arc<dyn HandshakeInterceptor>>,
}

impl EndpointMapping {
    /// A mapping with the origin check (`allowed_origins` empty: same origin only).
    pub fn new(
        paths: Vec<String>,
        handler: Arc<dyn WebSocketHandler>,
        mut interceptors: Vec<Arc<dyn HandshakeInterceptor>>,
        allowed_origins: &[String],
        allowed_origin_patterns: &[String],
    ) -> Self {
        let origin = OriginHandshakeInterceptor::new();
        let _ =
            origin.set_allowed_origins(Some(allowed_origins.iter().map(String::as_str).collect()));
        if !allowed_origin_patterns.is_empty() {
            origin.set_allowed_origin_patterns(
                allowed_origin_patterns.iter().map(String::as_str).collect(),
            );
        }
        interceptors.push(Arc::new(origin));
        EndpointMapping {
            paths,
            handler: Arc::new(ExceptionWebSocketHandlerDecorator::new(handler)),
            interceptors,
        }
    }
}

/// Serves WebSocket upgrades for the mapped endpoints and everything else through the
/// webmvc [`Dispatcher`].
#[derive(Clone)]
pub struct WebSocketDispatcher {
    endpoints: Arc<Vec<EndpointMapping>>,
    dispatcher: Dispatcher,
    matcher: Arc<AntPathMatcher>,
}

fn simple_response(
    status: u16,
    headers: &HttpHeaders,
    body: Vec<u8>,
) -> http::Response<Full<Bytes>> {
    let mut b = http::Response::builder().status(status);
    for (k, vs) in headers.iter() {
        for v in vs {
            if let (Ok(n), Ok(val)) = (
                http::HeaderName::from_bytes(k.as_bytes()),
                http::HeaderValue::from_str(v),
            ) {
                b = b.header(n, val);
            }
        }
    }
    b.body(Full::new(Bytes::from(body)))
        .unwrap_or_else(|_| http::Response::new(Full::new(Bytes::new())))
}

impl WebSocketDispatcher {
    /// A dispatcher over `endpoints` and the webmvc `dispatcher`.
    pub fn new(endpoints: Vec<EndpointMapping>, dispatcher: Dispatcher) -> Self {
        WebSocketDispatcher {
            endpoints: Arc::new(endpoints),
            dispatcher,
            matcher: Arc::new(AntPathMatcher::new()),
        }
    }

    fn find(&self, path: &str) -> Option<&EndpointMapping> {
        self.endpoints
            .iter()
            .find(|e| e.paths.iter().any(|p| self.matcher.matches(p, path)))
    }

    /// Serves one request.
    pub async fn serve(
        self,
        mut req: http::Request<Incoming>,
    ) -> Result<http::Response<Full<Bytes>>, Infallible> {
        let path = req.uri().path().to_string();
        let Some(endpoint) = self.find(&path).cloned() else {
            return serve_one(self.dispatcher, req).await;
        };
        let mut headers = HttpHeaders::new();
        for (k, v) in req.headers() {
            headers.add(
                k.as_str(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            );
        }
        let uri = req
            .uri()
            .path_and_query()
            .map(|p| p.as_str().to_string())
            .unwrap_or_else(|| path.clone());
        let request =
            ServerHttpRequest::new(HttpMethod::value_of(req.method().as_str()), &uri, headers);
        let mut response = ServerHttpResponse::new();
        let attributes = SessionAttributes::new();
        let chain =
            HandshakeInterceptorChain::new(endpoint.interceptors.clone(), endpoint.handler.clone());
        let strategy = Arc::new(HyperUpgradeStrategy::default());
        let handshake = DefaultHandshakeHandler::new(strategy.clone());
        let outcome: Result<bool, crate::handler::BoxError> = (|| {
            if !chain.apply_before_handshake(&request, &mut response, &attributes)? {
                return Ok(false);
            }
            let ok =
                handshake.do_handshake(&request, &mut response, &endpoint.handler, &attributes)?;
            chain.apply_after_handshake(&request, &mut response, None);
            Ok(ok)
        })();
        let ok = match outcome {
            Ok(ok) => ok,
            Err(e) => {
                chain.apply_after_handshake(&request, &mut response, Some(&e));
                eprintln!("ultrafast-websocket: handshake failed for {uri}: {e}");
                response.set_status_code(HttpStatus::INTERNAL_SERVER_ERROR);
                false
            }
        };
        let pending = strategy
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade
            .take();
        let (true, Some((upgrade, user, handler, attributes))) = (ok, pending) else {
            return Ok(simple_response(
                response.get_status(),
                &response.headers,
                response.body,
            ));
        };
        let on_upgrade = hyper::upgrade::on(&mut req);
        let session_headers = request.headers.clone();
        tokio::spawn(async move {
            let upgraded = match on_upgrade.await {
                Ok(u) => u,
                Err(e) => {
                    eprintln!("ultrafast-websocket: upgrade failed: {e}");
                    return;
                }
            };
            let stream =
                WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, None).await;
            let (tx, rx) = mpsc::unbounded_channel();
            let session = Arc::new(TungsteniteSession {
                id: format!("{:x}", SESSION_IDS.fetch_add(1, Ordering::SeqCst)),
                uri,
                headers: session_headers,
                attributes,
                principal: user,
                protocol: upgrade.sub_protocol,
                open: AtomicBool::new(true),
                tx,
            });
            run_session(stream, handler, session, rx).await;
        });
        Ok(simple_response(101, &response.headers, Vec::new()))
    }
}

/// Collects the endpoint mappings of a context: every `#[websocket]` handler bean and the STOMP
/// endpoints of the [`WebSocketMessageBroker`].
pub fn collect_endpoints(ctx: &ApplicationContext) -> Result<Vec<EndpointMapping>, BoxError> {
    let mut out = Vec::new();
    for (_, e) in ctx.get_beans_of_type::<dyn WebSocketEndpoint>()? {
        let origins = e.allowed_origins();
        let patterns = e.allowed_origin_patterns();
        let paths = e.paths();
        out.push(EndpointMapping::new(
            paths,
            e.handler(),
            Vec::new(),
            &origins,
            &patterns,
        ));
    }
    if let Ok(broker) = ctx.get_bean::<WebSocketMessageBroker>() {
        for ep in &broker.endpoints {
            let handler: Arc<dyn WebSocketHandler> = broker.sub_protocol_handler.clone();
            out.push(EndpointMapping::new(
                ep.paths.clone(),
                handler,
                ep.interceptors.clone(),
                &ep.allowed_origins,
                &ep.allowed_origin_patterns,
            ));
        }
    }
    Ok(out)
}

struct Running {
    shutdown: oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
    addr: SocketAddr,
}

/// The web server of an application with WebSocket endpoints. It replaces webmvc's
/// `webServer` bean (same name, same properties: `server.port`, `server.address`,
/// `server.shutdown.timeout-ms`) and serves the webmvc dispatcher and the WebSocket
/// upgrades on that one port, so no extra listener is opened.
pub struct WebSocketServer {
    ctx: Arc<ApplicationContext>,
    env: Arc<StandardEnvironment>,
    state: Mutex<Option<Running>>,
}

impl WebSocketServer {
    /// The server for a context (registered by this crate's initializer).
    pub fn new(ctx: Arc<ApplicationContext>, env: Arc<StandardEnvironment>) -> Self {
        WebSocketServer {
            ctx,
            env,
            state: Mutex::new(None),
        }
    }

    /// The bound address once started (use with `server.port=0`).
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.state.lock().ok()?.as_ref().map(|r| r.addr)
    }

    fn prop(&self, key: &str) -> Option<String> {
        self.env.get_property(key).ok().flatten()
    }
}

impl Lifecycle for WebSocketServer {
    fn start(&self) -> Result<(), BoxError> {
        if self.is_running() {
            return Ok(());
        }
        let dispatcher = build_dispatcher(&self.ctx, &self.env)?;
        let endpoints = collect_endpoints(&self.ctx)?;
        let ws = WebSocketDispatcher::new(endpoints, dispatcher);
        let port: u16 = self
            .prop("server.port")
            .map(|p| {
                p.trim()
                    .parse::<u16>()
                    .map_err(|e| format!("invalid server.port '{p}': {e}"))
            })
            .transpose()?
            .unwrap_or(8080);
        let host = self
            .prop("server.address")
            .unwrap_or_else(|| "0.0.0.0".to_string());
        let timeout_ms: u64 = self
            .prop("server.shutdown.timeout-ms")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(30_000);
        let addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .map_err(|e| format!("invalid server address {host}:{port}: {e}"))?;
        let std_listener = std::net::TcpListener::bind(addr).map_err(|e| {
            format!(
                "Web server failed to start. Port {port} was already in use or not bindable: {e}"
            )
        })?;
        std_listener.set_nonblocking(true)?;
        let bound = std_listener.local_addr()?;
        let (tx, mut rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("ultrafast-http".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        eprintln!("ultrafast-websocket: cannot start runtime: {e}");
                        let _ = done_tx.send(());
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match TcpListener::from_std(std_listener) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("ultrafast-websocket: {e}");
                            return;
                        }
                    };
                    let graceful = GracefulShutdown::new();
                    let http = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
                    loop {
                        tokio::select! {
                            accepted = listener.accept() => {
                                let Ok((stream, _)) = accepted else { continue };
                                let d = ws.clone();
                                let svc = service_fn(move |req| d.clone().serve(req));
                                let conn = http
                                    .serve_connection_with_upgrades(TokioIo::new(stream), svc)
                                    .into_owned();
                                let conn = graceful.watch(conn);
                                tokio::spawn(async move {
                                    let _ = conn.await;
                                });
                            }
                            _ = &mut rx => break,
                        }
                    }
                    drop(listener);
                    let _ = tokio::time::timeout(
                        Duration::from_millis(timeout_ms),
                        graceful.shutdown(),
                    )
                    .await;
                });
                let _ = done_tx.send(());
            })?;
        *self.state.lock().map_err(|e| e.to_string())? = Some(Running {
            shutdown: tx,
            done: done_rx,
            addr: bound,
        });
        eprintln!(
            "ultrafast-webmvc: started on port {} (http, websocket)",
            bound.port()
        );
        Ok(())
    }

    fn stop(&self) -> Result<(), BoxError> {
        let running = self.state.lock().map_err(|e| e.to_string())?.take();
        if let Some(r) = running {
            let _ = r.shutdown.send(());
            let _ = r.done.recv_timeout(Duration::from_secs(60));
        }
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.state.lock().map(|s| s.is_some()).unwrap_or(false)
    }
}

impl SmartLifecycle for WebSocketServer {
    fn get_phase(&self) -> i32 {
        i32::MAX - 1024
    }
}
