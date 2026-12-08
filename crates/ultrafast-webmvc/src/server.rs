//! The embedded HTTP server and its container integration. Spring Boot:
//! `TomcatWebServer` + `WebServerStartStopLifecycle` (start on refresh, graceful stop on
//! close) and `DispatcherServletAutoConfiguration`.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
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
use ultrafast_tx::with_transaction_context;
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus};

use crate::dispatcher::{DEFAULT_MAX_BODY_SIZE, Dispatcher, DispatcherBuilder};
use crate::error::MvcError;
use crate::handler::{
    Controller, CorsRegistry, ExceptionHandlers, InterceptorRegistry, ResourceHandlerRegistry,
    WebMvcConfigurer,
};
use crate::request::{Request, Response};

/// Converts a hyper request (body already collected) into a [`Request`].
pub fn to_request(parts: http::request::Parts, body: Bytes) -> Request {
    let mut headers = HttpHeaders::new();
    for (k, v) in parts.headers.iter() {
        headers.add(
            k.as_str(),
            String::from_utf8_lossy(v.as_bytes()).into_owned(),
        );
    }
    let uri = parts
        .uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    Request::new(
        HttpMethod::value_of(parts.method.as_str()),
        &uri,
        headers,
        body,
    )
}

/// Converts a [`Response`] into a hyper response. Invalid header values are dropped.
pub fn to_hyper(res: Response) -> http::Response<Full<Bytes>> {
    let mut b = http::Response::builder().status(res.status().value());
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
    b.body(Full::new(res.body().clone()))
        .unwrap_or_else(|_| http::Response::new(Full::new(Bytes::new())))
}

/// Handles one hyper request: body limit, dispatch, panic safety.
pub async fn serve_one(
    dispatcher: Dispatcher,
    req: http::Request<Incoming>,
) -> Result<http::Response<Full<Bytes>>, Infallible> {
    serve_with_transaction_context(dispatcher, req, None).await
}

async fn serve_with_transaction_context(
    dispatcher: Dispatcher,
    req: http::Request<Incoming>,
    context: Option<Arc<ApplicationContext>>,
) -> Result<http::Response<Full<Bytes>>, Infallible> {
    let (parts, body) = req.into_parts();
    let limit = dispatcher.max_body_size();
    let body = match Limited::new(body, limit).collect().await {
        Ok(c) => c.to_bytes(),
        Err(e) => {
            let too_large = e
                .downcast_ref::<http_body_util::LengthLimitError>()
                .is_some();
            let err = if too_large {
                MvcError::PayloadTooLarge(limit)
            } else {
                MvcError::NotReadable(e.to_string())
            };
            let mut res = Response::new();
            res.set_status(err.status());
            res.headers_mut()
                .set_content_type(&ultrafast_web::MediaType::application_problem_json());
            res.set_header("Connection", "close");
            res.set_body(serde_json::to_vec(&err.problem_detail()).unwrap_or_default());
            return Ok(to_hyper(res));
        }
    };
    let request = to_request(parts, body);
    let path = request.path().to_string();
    // A panicking handler must not take the connection task down: run it as its own task.
    let res = match tokio::spawn(async move {
        let dispatch = dispatcher.dispatch(request);
        // Tokio task-local scopes must be set inside the spawned dispatch task.
        match context.as_deref() {
            Some(ctx) => with_transaction_context(ctx, dispatch).await,
            None => dispatch.await,
        }
    })
    .await
    {
        Ok(r) => r,
        Err(_) => {
            let mut res = Response::new();
            res.set_status(HttpStatus::INTERNAL_SERVER_ERROR);
            let mut p = ultrafast_web::ProblemDetail::for_status(HttpStatus::INTERNAL_SERVER_ERROR);
            p.set_instance(&path);
            res.headers_mut()
                .set_content_type(&ultrafast_web::MediaType::application_problem_json());
            res.set_body(serde_json::to_vec(&p).unwrap_or_default());
            res
        }
    };
    Ok(to_hyper(res))
}

struct Running {
    shutdown: oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
    addr: SocketAddr,
}

/// The HTTP server bean. Starts on context refresh (phase `i32::MAX - 1024`, before other
/// late lifecycles stop it last), stops gracefully on close. Reads `server.port`
/// (default 8080, `0` = any free port), `server.address` (default `0.0.0.0`),
/// `server.max-body-size` (bytes, default 10 MB), `spring.web.resources.static-locations`
/// (default `static`, relative to the working directory) and
/// `server.shutdown.timeout-ms` (default 30000).
pub struct WebServer {
    ctx: Arc<ApplicationContext>,
    env: Arc<StandardEnvironment>,
    state: Mutex<Option<Running>>,
    dispatcher: Mutex<Option<Dispatcher>>,
}

impl WebServer {
    /// The server for a context (registered automatically by this crate's initializer).
    pub fn new(ctx: Arc<ApplicationContext>, env: Arc<StandardEnvironment>) -> Self {
        WebServer {
            ctx,
            env,
            state: Mutex::new(None),
            dispatcher: Mutex::new(None),
        }
    }

    /// The bound address once started (use with `server.port=0`).
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.state.lock().ok()?.as_ref().map(|r| r.addr)
    }

    /// The dispatcher built from the context (built on first use).
    pub fn dispatcher(&self) -> Result<Dispatcher, BoxError> {
        let mut d = self.dispatcher.lock().map_err(|e| e.to_string())?;
        if let Some(d) = d.as_ref() {
            return Ok(d.clone());
        }
        let built = build_dispatcher(&self.ctx, &self.env)?;
        *d = Some(built.clone());
        Ok(built)
    }

    fn prop(&self, key: &str) -> Option<String> {
        self.env.get_property(key).ok().flatten()
    }
}

/// Builds the dispatcher from every bean that provides `dyn Controller`,
/// `dyn ExceptionHandlers` (advice) and `dyn WebMvcConfigurer`.
pub fn build_dispatcher(
    ctx: &ApplicationContext,
    env: &StandardEnvironment,
) -> Result<Dispatcher, BoxError> {
    let mut b = DispatcherBuilder::new();
    let configurers: Vec<Arc<dyn WebMvcConfigurer>> = ctx
        .get_beans_of_type::<dyn WebMvcConfigurer>()?
        .into_iter()
        .map(|(_, c)| c)
        .collect();
    let mut codecs = ultrafast_web::HttpMessageCodecs::with_defaults();
    for (_, c) in ctx.get_beans_of_type::<dyn ultrafast_web::HttpMessageCodec>()? {
        codecs.add_first(c);
    }
    let mut interceptors = InterceptorRegistry::default();
    let mut resources = ResourceHandlerRegistry::default();
    let mut cors = CorsRegistry::default();
    for c in &configurers {
        c.configure_codecs(&mut codecs);
        c.add_interceptors(&mut interceptors);
        c.add_resource_handlers(&mut resources);
        c.add_cors_mappings(&mut cors);
    }
    b = b.codecs(codecs);
    for i in interceptors.interceptors {
        b = b.interceptor(i);
    }
    for (p, c) in cors.mappings {
        b = b.cors(p, c);
    }
    let advice_names: Vec<String> = ctx.get_bean_names_for_annotation("controller_advice");
    for (name, c) in ctx.get_beans_of_type::<dyn Controller>()? {
        // A controller's own #[exception_handler] methods are local to it.
        let local = if advice_names.contains(&name) {
            Vec::new()
        } else {
            ctx.get_bean_named::<dyn ExceptionHandlers>(&name)
                .map(|h| h.exception_handlers())
                .unwrap_or_default()
        };
        b = b.controller(c, local)?;
    }
    for name in advice_names {
        b = b.advice(ctx.get_bean_named::<dyn ExceptionHandlers>(&name)?);
    }
    for (_, v) in ctx.get_beans_of_type::<dyn crate::reply::ViewResolver>()? {
        b = b.view_resolver(v);
    }
    for loc in resources.locations {
        b = b.resources(&loc.pattern, vec![loc.directory])?;
    }
    let static_locations = env
        .get_property("spring.web.resources.static-locations")
        .ok()
        .flatten()
        .unwrap_or_else(|| "static".to_string());
    let dirs: Vec<PathBuf> = static_locations
        .split(',')
        .map(|s| PathBuf::from(s.trim().trim_start_matches("file:")))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    b = b.resources("/**", dirs)?;
    let max = env
        .get_property("server.max-body-size")
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_MAX_BODY_SIZE);
    Ok(b.max_body_size(max).build())
}

impl Lifecycle for WebServer {
    fn start(&self) -> Result<(), BoxError> {
        if self.is_running() {
            return Ok(());
        }
        let dispatcher = self.dispatcher()?;
        let context = self
            .prop(CONTEXT_LOCAL_TRANSACTIONS_PROPERTY)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
            .then(|| Arc::clone(&self.ctx));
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
        // The server owns a runtime on its own thread, so it works whether the context was
        // refreshed from sync or async code.
        std::thread::Builder::new()
            .name("ultrafast-http".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        eprintln!("ultrafast-webmvc: cannot start runtime: {e}");
                        let _ = done_tx.send(());
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match TcpListener::from_std(std_listener) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("ultrafast-webmvc: {e}");
                            return;
                        }
                    };
                    let graceful = GracefulShutdown::new();
                    let http = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
                    loop {
                        tokio::select! {
                            accepted = listener.accept() => {
                                let Ok((stream, _)) = accepted else { continue };
                                let d = dispatcher.clone();
                                let ctx = context.clone();
                                let svc = service_fn(move |req| serve_with_transaction_context(d.clone(), req, ctx.clone()));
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
                    let _ = tokio::time::timeout(Duration::from_millis(timeout_ms), graceful.shutdown()).await;
                });
                let _ = done_tx.send(());
            })?;
        *self.state.lock().map_err(|e| e.to_string())? = Some(Running {
            shutdown: tx,
            done: done_rx,
            addr: bound,
        });
        eprintln!("ultrafast-webmvc: started on port {} (http)", bound.port());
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

impl SmartLifecycle for WebServer {
    fn get_phase(&self) -> i32 {
        // Spring Boot: `WebServerGracefulShutdownLifecycle.SMART_LIFECYCLE_PHASE - 1024`.
        i32::MAX - 1024
    }
}

/// Bean name of the server.
pub const WEB_SERVER_BEAN_NAME: &str = "webServer";

/// Enables request-local transaction manager resolution for Spring Boot `TestRestTemplate`
/// servers. Ordinary servers keep the existing global registry lookup by default.
pub const CONTEXT_LOCAL_TRANSACTIONS_PROPERTY: &str = "ultrafast.web.context-local-transactions";

/// Whether the server should be registered (`spring.main.web-application-type=none` or
/// `ultrafast.web.enabled=false` turn it off, e.g. for tests that dispatch directly).
fn server_enabled(env: &StandardEnvironment) -> bool {
    let off = |k: &str, v: &str| {
        env.get_property(k)
            .ok()
            .flatten()
            .is_some_and(|x| x.trim().eq_ignore_ascii_case(v))
    };
    !(off("spring.main.web-application-type", "none") || off("ultrafast.web.enabled", "false"))
}

fn install(
    b: &mut ultrafast_context::ApplicationContextBuilder,
) -> Result<(), ultrafast_context::ContextError> {
    if !server_enabled(&b.get_environment()) {
        return Ok(());
    }
    let mut def = BeanDefinition::builder::<WebServer>(WEB_SERVER_BEAN_NAME)
        .factory(|bf| {
            let ctx = bf.inject::<ApplicationContext>(None, None)?;
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            Ok(Arc::new(WebServer::new(ctx, env)))
        })
        .stereotype("web_server")
        .build();
    LifecycleRegistration::smart::<WebServer>().attach(&mut def);
    let taken = std::mem::take(b);
    *b = taken
        .register_definition(def)
        .bean_factory_post_processor(Arc::new(DropServerWithoutControllers));
    Ok(())
}

/// Spring Boot deduces `WebApplicationType` and only creates a web server for a web application.
/// The equivalent here: when the bean graph holds no controller (a CLI or batch app that merely
/// links this crate, e.g. through a workspace-unified cargo feature), the server definition is
/// removed before any singleton is created, so no port is opened and the bean list is unchanged.
struct DropServerWithoutControllers;

impl ultrafast_context::beans::BeanFactoryPostProcessor for DropServerWithoutControllers {
    fn post_process_bean_factory(
        &self,
        bf: &ultrafast_context::beans::DefaultListableBeanFactory,
    ) -> Result<(), ultrafast_context::beans::BeansError> {
        if bf.get_bean_names_for_type::<dyn Controller>().is_empty()
            && bf.contains_bean_definition(WEB_SERVER_BEAN_NAME)
        {
            bf.remove_bean_definition(WEB_SERVER_BEAN_NAME)?;
        }
        Ok(())
    }
}

ultrafast_context::__private::inventory::submit! {
    InitializerRegistration { order: 100, name: "ultrafast-webmvc", init: install }
}
