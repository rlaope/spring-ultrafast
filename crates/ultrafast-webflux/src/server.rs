//! The embedded reactive server and its container integration. Spring Boot:
//! `NettyReactiveWebServerFactory` / `ReactiveWebServerApplicationContext` (start on refresh,
//! graceful stop on close) and `RouterFunctionMapping` over every `RouterFunction` bean.
//!
//! Response bodies are streamed: hyper polls the body stream only when the connection can take
//! more data, so a slow client slows the producer down (backpressure), and a client that goes
//! away drops the stream.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream::StreamExt;
use http_body::Frame;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use ultrafast_context::core::BoxError;
use ultrafast_context::{
    ApplicationContext, BeanDefinition, InitializerRegistration, Lifecycle, LifecycleRegistration,
    SmartLifecycle, StandardEnvironment,
};
use ultrafast_web::{HttpHeaders, HttpMessageCodecs, HttpMethod};

use crate::controller::{ReactiveController, RouterBean, controller_routes, sort_routes};
use crate::error::HandlerError;
use crate::exchange::{BodyStream, ServerHttpRequest, ServerHttpResponse};
use crate::handler::{HandlerStrategies, HttpHandler, WebFilter, to_http_handler_with};
use crate::router::RouterFunction;

/// A hyper body over a [`BodyStream`]. Frames are produced only when hyper asks for them.
pub struct StreamBody {
    stream: Option<BodyStream>,
}

impl StreamBody {
    /// Wraps a stream.
    pub fn new(stream: BodyStream) -> Self {
        StreamBody {
            stream: Some(stream),
        }
    }
}

impl http_body::Body for StreamBody {
    type Data = Bytes;
    type Error = HandlerError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, HandlerError>>> {
        let Some(s) = self.stream.as_mut() else {
            return Poll::Ready(None);
        };
        match s.poll_next_unpin(cx) {
            Poll::Ready(Some(Ok(b))) => Poll::Ready(Some(Ok(Frame::data(b)))),
            Poll::Ready(Some(Err(e))) => {
                self.stream = None;
                Poll::Ready(Some(Err(e)))
            }
            Poll::Ready(None) => {
                self.stream = None;
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.stream.is_none()
    }
}

/// Converts a hyper request into a [`ServerHttpRequest`] whose body streams from the socket.
pub fn to_server_request(req: http::Request<Incoming>) -> ServerHttpRequest {
    let (parts, body) = req.into_parts();
    let mut headers = HttpHeaders::new();
    for (k, v) in parts.headers.iter() {
        headers.add(
            k.as_str(),
            String::from_utf8_lossy(v.as_bytes()).into_owned(),
        );
    }
    let target = parts
        .uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    let body: BodyStream = http_body_util::BodyStream::new(body)
        .filter_map(|f| async move {
            match f {
                Ok(frame) => frame.into_data().ok().map(Ok),
                Err(e) => Some(Err(Box::new(e) as HandlerError)),
            }
        })
        .boxed();
    ServerHttpRequest::new(
        HttpMethod::value_of(parts.method.as_str()),
        &target,
        headers,
        body,
    )
}

/// Converts the written response into a hyper response with a streaming body.
pub fn to_hyper(res: &ServerHttpResponse, head: bool) -> http::Response<StreamBody> {
    let status = res.status_code().map(|s| s.value()).unwrap_or(200);
    let mut b = http::Response::builder().status(status);
    for (k, vs) in res.headers().iter() {
        for v in vs {
            if let (Ok(name), Ok(val)) = (
                http::HeaderName::from_bytes(k.as_bytes()),
                http::HeaderValue::from_str(v),
            ) {
                b = b.header(name, val);
            }
        }
    }
    for c in res.cookies() {
        if let Ok(v) = http::HeaderValue::from_str(&c.to_string()) {
            b = b.header(http::header::SET_COOKIE, v);
        }
    }
    let body = match res.take_body() {
        Ok(s) if !head => s,
        _ => futures_util::stream::empty().boxed(),
    };
    b.body(StreamBody::new(body)).unwrap_or_else(|_| {
        http::Response::new(StreamBody::new(futures_util::stream::empty().boxed()))
    })
}

/// Handles one hyper request with an [`HttpHandler`]. A panic in a handler becomes a `500`.
pub async fn serve_one(
    handler: HttpHandler,
    req: http::Request<Incoming>,
) -> Result<http::Response<StreamBody>, Infallible> {
    let request = to_server_request(req);
    let head = request.method() == &HttpMethod::HEAD;
    let response = ServerHttpResponse::new();
    let r2 = response.clone();
    // A panicking handler must not take the connection task down: run it as its own task.
    if tokio::spawn(async move { handler.handle(request, r2).await })
        .await
        .is_err()
    {
        response.reset();
        response.set_status_code(ultrafast_web::HttpStatus::INTERNAL_SERVER_ERROR);
        response.set_complete();
    }
    Ok(to_hyper(&response, head))
}

struct Running {
    shutdown: oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
    addr: SocketAddr,
}

/// A running server bound to an address, independent of any container (tests, embedding).
/// Spring: `HttpServer` + `ReactorHttpHandlerAdapter`.
pub struct BoundServer {
    running: Option<Running>,
}

impl BoundServer {
    /// Binds `addr` (port `0`: any free port) and serves `handler` on its own runtime thread.
    pub fn start(
        handler: HttpHandler,
        addr: SocketAddr,
        timeout: Duration,
    ) -> Result<Self, BoxError> {
        let std_listener = std::net::TcpListener::bind(addr).map_err(|e| {
            format!(
                "Web server failed to start. Port {} was already in use or not bindable: {e}",
                addr.port()
            )
        })?;
        std_listener.set_nonblocking(true)?;
        let bound = std_listener.local_addr()?;
        let (tx, mut rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("ultrafast-reactive".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        eprintln!("ultrafast-webflux: cannot start runtime: {e}");
                        let _ = done_tx.send(());
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match TcpListener::from_std(std_listener) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("ultrafast-webflux: {e}");
                            return;
                        }
                    };
                    let graceful = GracefulShutdown::new();
                    let http = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
                    loop {
                        tokio::select! {
                            accepted = listener.accept() => {
                                let Ok((stream, _)) = accepted else { continue };
                                let h = handler.clone();
                                let svc = service_fn(move |req| serve_one(h.clone(), req));
                                let conn = http.serve_connection(TokioIo::new(stream), svc).into_owned();
                                let conn = graceful.watch(conn);
                                tokio::spawn(async move {
                                    let _ = conn.await;
                                });
                            }
                            _ = &mut rx => break,
                        }
                    }
                    drop(listener);
                    let _ = tokio::time::timeout(timeout, graceful.shutdown()).await;
                });
                let _ = done_tx.send(());
            })?;
        Ok(BoundServer {
            running: Some(Running {
                shutdown: tx,
                done: done_rx,
                addr: bound,
            }),
        })
    }

    /// The bound address.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.running.as_ref().map(|r| r.addr)
    }

    /// Stops accepting, lets in-flight exchanges finish (up to the timeout), and returns.
    pub fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            let _ = r.shutdown.send(());
            let _ = r.done.recv_timeout(Duration::from_secs(60));
        }
    }
}

impl Drop for BoundServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The reactive server bean. Starts on context refresh (phase `i32::MAX - 1024`), stops
/// gracefully on close. Properties: `server.port` (8080; `0` = any free port),
/// `server.address` (`0.0.0.0`), `server.shutdown.timeout-ms` (30000).
pub struct ReactiveWebServer {
    ctx: Arc<ApplicationContext>,
    env: Arc<StandardEnvironment>,
    server: Mutex<Option<BoundServer>>,
}

impl ReactiveWebServer {
    /// The server for a context (registered automatically by this crate's initializer).
    pub fn new(ctx: Arc<ApplicationContext>, env: Arc<StandardEnvironment>) -> Self {
        ReactiveWebServer {
            ctx,
            env,
            server: Mutex::new(None),
        }
    }

    /// The bound address once started (use with `server.port=0`).
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.server.lock().ok()?.as_ref()?.local_addr()
    }

    fn prop(&self, key: &str) -> Option<String> {
        self.env.get_property(key).ok().flatten()
    }
}

/// Builds the application's handler from the beans: every `RouterBean` (router functions) and
/// every `#[rest_controller]` of this crate (`ReactiveController`), behind every `WebFilter`
/// bean. Spring: `WebHttpHandlerBuilder.applicationContext(ctx)` with `RouterFunctionMapping`
/// and `RequestMappingHandlerMapping`.
pub fn build_http_handler(ctx: &ApplicationContext) -> Result<HttpHandler, BoxError> {
    let mut codecs = HttpMessageCodecs::with_defaults();
    for (_, c) in ctx.get_beans_of_type::<dyn ultrafast_web::HttpMessageCodec>()? {
        codecs.add_first(c);
    }
    // Spring: `RouterFunctionMapping` (order -1) runs before `RequestMappingHandlerMapping`
    // (order 0); the annotated handlers of all controllers are tried most specific path first.
    let mut routers: Vec<RouterFunction> = Vec::new();
    for (_, r) in ctx.get_beans_of_type::<dyn RouterBean>()? {
        routers.push(r.router_function());
    }
    let mut annotated = Vec::new();
    for (_, c) in ctx.get_beans_of_type::<dyn ReactiveController>()? {
        annotated.extend(controller_routes(c));
    }
    sort_routes(&mut annotated);
    routers.extend(annotated.into_iter().map(|(_, r)| r));
    let router = routers
        .into_iter()
        .reduce(|a, b| a.and(b))
        .ok_or("no RouterFunction or reactive controller beans")?;
    let mut strategies = HandlerStrategies::builder().codecs(codecs);
    for (_, f) in ctx.get_beans_of_type::<dyn WebFilter>()? {
        strategies = strategies.web_filter(f);
    }
    Ok(to_http_handler_with(router, strategies.build()))
}

impl Lifecycle for ReactiveWebServer {
    fn start(&self) -> Result<(), BoxError> {
        if self.is_running() {
            return Ok(());
        }
        let handler = build_http_handler(&self.ctx)?;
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
        let server = BoundServer::start(handler, addr, Duration::from_millis(timeout_ms))?;
        let bound = server.local_addr().map(|a| a.port()).unwrap_or(port);
        *self.server.lock().map_err(|e| e.to_string())? = Some(server);
        eprintln!("ultrafast-webflux: started on port {bound} (http)");
        Ok(())
    }

    fn stop(&self) -> Result<(), BoxError> {
        let server = self.server.lock().map_err(|e| e.to_string())?.take();
        if let Some(mut s) = server {
            s.stop();
        }
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.server.lock().map(|s| s.is_some()).unwrap_or(false)
    }
}

impl SmartLifecycle for ReactiveWebServer {
    fn get_phase(&self) -> i32 {
        // Spring Boot: `WebServerGracefulShutdownLifecycle.SMART_LIFECYCLE_PHASE - 1024`.
        i32::MAX - 1024
    }
}

/// Bean name of the reactive server.
pub const REACTIVE_WEB_SERVER_BEAN_NAME: &str = "reactiveWebServer";

/// Bean name of the servlet-stack server registered by `ultrafast-webmvc`.
const MVC_WEB_SERVER_BEAN_NAME: &str = "webServer";

fn server_enabled(env: &StandardEnvironment) -> bool {
    let is = |k: &str, v: &str| {
        env.get_property(k)
            .ok()
            .flatten()
            .is_some_and(|x| x.trim().eq_ignore_ascii_case(v))
    };
    !(is("spring.main.web-application-type", "none")
        || is("spring.main.web-application-type", "servlet")
        || is("ultrafast.web.enabled", "false"))
}

fn install(
    b: &mut ultrafast_context::ApplicationContextBuilder,
) -> Result<(), ultrafast_context::ContextError> {
    if !server_enabled(&b.get_environment()) {
        return Ok(());
    }
    let mut def = BeanDefinition::builder::<ReactiveWebServer>(REACTIVE_WEB_SERVER_BEAN_NAME)
        .factory(|bf| {
            let ctx = bf.inject::<ApplicationContext>(None, None)?;
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            Ok(Arc::new(ReactiveWebServer::new(ctx, env)))
        })
        .stereotype("web_server")
        .build();
    LifecycleRegistration::smart::<ReactiveWebServer>().attach(&mut def);
    let taken = std::mem::take(b);
    *b = taken
        .register_definition(def)
        .bean_factory_post_processor(Arc::new(DecideReactiveServer));
    Ok(())
}

/// Spring Boot deduces the `WebApplicationType`. Here:
/// - no router function and no reactive controller in the bean graph (a CLI app, or an MVC app
///   that merely links this crate through a workspace-unified cargo feature): the reactive
///   server definition is removed before any singleton is created;
/// - reactive endpoints present: the reactive server stays, and the servlet-stack `webServer`
///   (from `ultrafast-webmvc`) is removed when the app has no MVC controller, so the two never
///   both bind `server.port`. An app with both kinds of endpoints keeps both servers and must
///   give them different ports, like a Spring Boot app cannot run both stacks on one port.
struct DecideReactiveServer;

impl ultrafast_context::beans::BeanFactoryPostProcessor for DecideReactiveServer {
    fn post_process_bean_factory(
        &self,
        bf: &ultrafast_context::beans::DefaultListableBeanFactory,
    ) -> Result<(), ultrafast_context::beans::BeansError> {
        let reactive = !bf.get_bean_names_for_type::<dyn RouterBean>().is_empty()
            || !bf
                .get_bean_names_for_type::<dyn ReactiveController>()
                .is_empty();
        if !reactive {
            if bf.contains_bean_definition(REACTIVE_WEB_SERVER_BEAN_NAME) {
                bf.remove_bean_definition(REACTIVE_WEB_SERVER_BEAN_NAME)?;
            }
            return Ok(());
        }
        // MVC controllers carry the `controller` / `rest_controller` stereotypes; reactive
        // controllers carry `reactive_controller`.
        let mvc_controllers = !bf.get_bean_names_for_annotation("controller").is_empty()
            || !bf
                .get_bean_names_for_annotation("rest_controller")
                .is_empty();
        if !mvc_controllers && bf.contains_bean_definition(MVC_WEB_SERVER_BEAN_NAME) {
            bf.remove_bean_definition(MVC_WEB_SERVER_BEAN_NAME)?;
        }
        Ok(())
    }
}

ultrafast_context::__private::inventory::submit! {
    InitializerRegistration { order: 110, name: "ultrafast-webflux", init: install }
}
