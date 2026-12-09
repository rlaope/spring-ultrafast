//! Servlet starter adapter for the native MVC dispatcher.
use std::{
    convert::Infallible,
    future::Future,
    io::Write,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, Response, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::{rt::TokioIo, server::graceful::GracefulShutdown};
use tokio::net::TcpListener;
use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError, StandardEnvironment};
pub use ultrafast_webmvc as mvc;
use ultrafast_webmvc::{
    Dispatcher, ModelAndView, Request, WebMvcConfigurer, build_dispatcher,
    dispatcher::request_locale,
    handler::ResourceHandlerRegistry,
    server::{to_hyper, to_request},
};

use crate::{AutoConfiguration, BootError, Condition, Plan, SpringApplication, WebApplication};

#[derive(Clone, Default)]
pub struct WebResources {
    static_roots: Vec<PathBuf>,
    webjars: Option<PathBuf>,
    webjars_pattern: String,
}

impl WebResources {
    pub fn new() -> Self {
        Self {
            webjars_pattern: "/webjars/**".into(),
            ..Self::default()
        }
    }
    pub fn static_root(mut self, directory: impl Into<PathBuf>) -> Self {
        self.static_roots.push(directory.into());
        self
    }
    /// Location of extracted classpath resources under `META-INF/resources/webjars`.
    pub fn webjars(mut self, directory: impl Into<PathBuf>) -> Self {
        self.webjars = Some(directory.into());
        self
    }
}

impl WebMvcConfigurer for WebResources {
    fn add_resource_handlers(&self, registry: &mut ResourceHandlerRegistry) {
        if let Some(path) = &self.webjars {
            registry.add_resource_handler(&self.webjars_pattern, path);
        }
        for path in &self.static_roots {
            registry.add_resource_handler("/**", path);
        }
    }
}

pub fn register(plan: Plan, resources: WebResources) -> Plan {
    let resources = Arc::new(resources);
    let config = AutoConfiguration::new(
        "org.springframework.boot.webmvc.autoconfigure.WebMvcAutoConfiguration",
        move || {
            let resources = Arc::clone(&resources);
            vec![
                BeanDefinition::builder::<WebResources>("bootWebResources")
                    .factory(move |bf| {
                        let env = bf.inject::<StandardEnvironment>(None, None)?;
                        let mut resolved = (*resources).clone();
                        if let Some(pattern) = env
                            .get_property("spring.mvc.webjars-path-pattern")
                            .map_err(|e| BeansError::User(Box::new(e)))?
                        {
                            resolved.webjars_pattern = pattern;
                        }
                        Ok(Arc::new(resolved))
                    })
                    .provides::<dyn WebMvcConfigurer>(|v| v)
                    .build(),
            ]
        },
    )
    .validate_at_build(|env| ServerProperties::from_environment(env).map(|_| ()))
    .when(Condition::Web(Some(WebApplication::Servlet)));
    super::jackson::register(plan.configuration(config))
}

#[derive(Debug)]
struct ServerProperties {
    address: SocketAddr,
    context: String,
    error_path: String,
    include_path: bool,
    mvc_problem_details: bool,
    whitelabel: bool,
    compression: bool,
    minimum_bytes: usize,
    mime_types: Vec<String>,
    graceful: Duration,
}

impl ServerProperties {
    fn from_environment(env: &StandardEnvironment) -> Result<Self, BootError> {
        let address: IpAddr = env
            .get_property_or("server.address", "0.0.0.0")?
            .parse()
            .map_err(|_| BootError::Config("server.address must be an IP address".into()))?;
        let port = env.get_property_as_or("server.port", 8080_u16)?;
        let context = env.get_property_or("server.servlet.context-path", "")?;
        if !context.is_empty()
            && (!context.starts_with('/') || context.ends_with('/') || context.contains(['?', '#']))
        {
            return Err(BootError::Config(
                "server.servlet.context-path must start with '/' and not end with '/'".into(),
            ));
        }
        let error_path = env.get_property_or("spring.web.error.path", "/error")?;
        if !error_path.starts_with('/') || error_path.contains(['?', '#']) {
            return Err(BootError::Config(
                "spring.web.error.path must be an absolute request path".into(),
            ));
        }
        let include_path = match env
            .get_property_or("spring.web.error.include-path", "always")?
            .as_str()
        {
            "always" => true,
            "never" => false,
            _ => {
                return Err(BootError::Config(
                    "unsupported spring.web.error.include-path value".into(),
                ));
            }
        };
        for key in [
            "include-binding-errors",
            "include-stacktrace",
            "include-message",
        ] {
            if !env
                .get_property_or(&format!("spring.web.error.{key}"), "never")?
                .eq_ignore_ascii_case("never")
            {
                return Err(BootError::Config(format!(
                    "unsupported spring.web.error.{key}"
                )));
            }
        }
        if env.get_property_as_or("spring.web.error.include-exception", false)?
            || env.get_property_as_or("server.ssl.enabled", false)?
            || env.get_property_as_or("server.http2.enabled", false)?
            || env.contains_property("server.compression.excluded-user-agents")
        {
            return Err(BootError::Config("unsupported servlet option: exception details, TLS, HTTP/2 or compression excluded user agents".into()));
        }
        if !env.get_property_as_or("spring.web.resources.add-mappings", true)? {
            return Err(BootError::Config(
                "unsupported spring.web.resources.add-mappings=false".into(),
            ));
        }
        let mut mime_types = env.get_property_vec::<String>("server.compression.mime-types")?.unwrap_or_else(||
            "text/html,text/xml,text/plain,text/css,text/javascript,application/javascript,application/json,application/xml".split(',').map(str::to_owned).collect());
        mime_types.extend(
            env.get_property_vec::<String>("server.compression.additional-mime-types")?
                .unwrap_or_default(),
        );
        Ok(Self {
            address: SocketAddr::new(address, port),
            context,
            error_path,
            include_path,
            mvc_problem_details: env
                .get_property_as_or("spring.mvc.problemdetails.enabled", false)?,
            whitelabel: env.get_property_as_or("spring.web.error.whitelabel.enabled", true)?,
            compression: env.get_property_as_or("server.compression.enabled", false)?,
            minimum_bytes: bytes(
                &env.get_property_or("server.compression.min-response-size", "2KB")?,
            )?,
            mime_types,
            graceful: Duration::from_millis(
                env.get_property_as_or("server.shutdown.timeout-ms", 30_000_u64)?,
            ),
        })
    }
}

fn bytes(value: &str) -> Result<usize, BootError> {
    let value = value.trim();
    let cut = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let (size, suffix) = value.split_at(cut);
    let multiplier = match suffix.trim().to_ascii_uppercase().as_str() {
        "" | "B" => Some(1),
        "KB" => Some(1024),
        "MB" => Some(1024 * 1024),
        _ => None,
    };
    size.parse::<usize>()
        .ok()
        .zip(multiplier)
        .and_then(|(size, multiplier)| size.checked_mul(multiplier))
        .ok_or_else(|| BootError::Config("invalid server.compression.min-response-size".into()))
}

/// A bound native server. The caller owns the shutdown future (for example Ctrl-C).
pub struct ServletApplication {
    listener: TcpListener,
    app: Arc<Serving>,
}

struct Serving {
    context: Arc<ApplicationContext>,
    dispatcher: Dispatcher,
    options: ServerProperties,
}

impl SpringApplication {
    pub async fn run_servlet(mut self) -> Result<ServletApplication, BootError> {
        if self.plan.web_application() != WebApplication::Servlet {
            return Err(BootError::Config(
                "the Boot plan does not describe a servlet application".into(),
            ));
        }
        let startup = self.environment.load(false)?;
        if !startup
            .get_property_or("spring.main.web-application-type", "servlet")?
            .eq_ignore_ascii_case("servlet")
        {
            return Err(BootError::Config(
                "spring.main.web-application-type does not select servlet".into(),
            ));
        }
        let options = ServerProperties::from_environment(&startup)?;
        self.environment = self.environment.source(
            crate::Source::Devtools,
            [("ultrafast.web.enabled", "false")],
        );
        let context = self.run().await?;
        let prepared = async {
            let dispatcher = build_dispatcher(&context, &context.get_environment())
                .map_err(|e| BootError::Config(e.to_string()))?;
            Ok::<_, BootError>((TcpListener::bind(options.address).await?, dispatcher))
        }
        .await;
        match prepared {
            Ok((listener, dispatcher)) => Ok(ServletApplication {
                listener,
                app: Arc::new(Serving {
                    context: Arc::new(context),
                    dispatcher,
                    options,
                }),
            }),
            Err(error) => {
                context.close_async().await;
                Err(error)
            }
        }
    }
}

/// Owns the async server and JDBC reactor for a synchronous translated main.
/// Keep it alive for the lifetime of the Boot context and all its pools.
pub struct BlockingRuntime(
    tokio::runtime::Runtime,
    crate::runtime_threads::RuntimeThreads,
);

impl BlockingRuntime {
    pub fn new() -> Result<Self, BootError> {
        let threads = crate::runtime_threads::RuntimeThreads::default();
        threads.state("RUNNABLE");
        let started = threads.clone();
        let stopped = threads.clone();
        let parked = threads.clone();
        let resumed = threads.clone();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("ultrafast-servlet")
            .on_thread_start(move || started.state("RUNNABLE"))
            .on_thread_stop(move || stopped.remove_current())
            .on_thread_park(move || parked.state("WAITING"))
            .on_thread_unpark(move || resumed.state("RUNNABLE"))
            .enable_all()
            .build()?;
        Ok(Self(runtime, threads))
    }

    pub fn threads(&self) -> crate::runtime_threads::RuntimeThreads {
        self.1.clone()
    }

    pub fn handle(&self) -> tokio::runtime::Handle {
        self.0.handle().clone()
    }

    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.0.block_on(future)
    }
}

/// A listener prepared during translated Boot startup. It does not own Java
/// references and can be moved into the runtime after the Java frame returns.
pub struct BoundServlet {
    listener: std::net::TcpListener,
    options: ServerProperties,
}

impl BoundServlet {
    pub fn validate(environment: &StandardEnvironment) -> Result<(), BootError> {
        ServerProperties::from_environment(environment).map(|_| ())
    }

    pub fn bind(environment: &StandardEnvironment) -> Result<Self, BootError> {
        let options = ServerProperties::from_environment(environment)?;
        let listener = std::net::TcpListener::bind(options.address)?;
        listener.set_nonblocking(true)?;
        Ok(Self { listener, options })
    }

    /// Run the normal Boot servlet transport and MVC dispatcher on this thread.
    pub fn serve(
        self,
        runtime: &BlockingRuntime,
        context: Arc<ApplicationContext>,
        dispatcher: Dispatcher,
    ) -> Result<(), BootError> {
        runtime.block_on(async {
            let listener = TcpListener::from_std(self.listener)?;
            ServletApplication {
                listener,
                app: Arc::new(Serving {
                    context,
                    dispatcher,
                    options: self.options,
                }),
            }
            .serve(std::future::pending())
            .await
        })
    }
}

impl ServletApplication {
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub async fn serve(self, shutdown: impl Future<Output = ()>) -> Result<(), BootError> {
        tokio::pin!(shutdown);
        let graceful = GracefulShutdown::new();
        let mut tasks = tokio::task::JoinSet::new();
        let result = loop {
            tokio::select! {
                _ = &mut shutdown => break Ok(()),
                _ = tasks.join_next(), if !tasks.is_empty() => {},
                accepted = self.listener.accept() => {
                    let (stream, _) = match accepted { Ok(pair) => pair, Err(e) => break Err(BootError::Io(e)) };
                    let app = Arc::clone(&self.app);
                    let connection = http1::Builder::new().serve_connection(TokioIo::new(stream), service_fn(move |req| {
                        let app = Arc::clone(&app);
                        async move { Ok::<_, Infallible>(app.request(req).await) }
                    }));
                    let connection = graceful.watch(connection);
                    tasks.spawn(async move { if let Err(e) = connection.await { log::debug!("HTTP connection ended: {e}"); } });
                }
            }
        };
        drop(self.listener);
        let _ = tokio::time::timeout(self.app.options.graceful, graceful.shutdown()).await;
        tasks.shutdown().await;
        self.app.context.close_async().await;
        result
    }
}

impl Serving {
    async fn request(self: &Arc<Self>, req: http::Request<Incoming>) -> Response<Full<Bytes>> {
        let (mut parts, body) = req.into_parts();
        let path = parts.uri.path().to_owned();
        let head = parts.method == Method::HEAD;
        let html = prefers_html(&parts.headers);
        let gzip = accepts_gzip(&parts.headers);
        let path_in_context = path
            .strip_prefix(&self.options.context)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'));
        let Some(relative) = path_in_context else {
            return self.error(&path, StatusCode::NOT_FOUND, html, head, HeaderMap::new());
        };
        let relative = if relative.is_empty() { "/" } else { relative };
        if relative == self.options.error_path {
            return self.error(
                &path,
                StatusCode::INTERNAL_SERVER_ERROR,
                html,
                head,
                HeaderMap::new(),
            );
        }
        let request_target = parts
            .uri
            .query()
            .map_or_else(|| relative.to_owned(), |q| format!("{relative}?{q}"));
        let Ok(uri) = request_target.parse() else {
            return self.error(&path, StatusCode::BAD_REQUEST, html, head, HeaderMap::new());
        };
        parts.uri = uri;
        let collected = match Limited::new(body, self.dispatcher.max_body_size())
            .collect()
            .await
        {
            Ok(value) => value.to_bytes(),
            Err(e) => {
                let status = if e.is::<http_body_util::LengthLimitError>() {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                };
                return self.error(&path, status, html, head, HeaderMap::new());
            }
        };
        let request = to_request(parts, collected);
        let app = Arc::clone(self);
        let response = tokio::spawn(async move {
            ultrafast_tx::with_transaction_context(
                &app.context,
                app.dispatcher.dispatch_with_request(request),
            )
            .await
        })
        .await;
        let (response, request) = match response {
            Ok(result) => result,
            Err(_) => {
                return self.error(
                    &path,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    html,
                    head,
                    HeaderMap::new(),
                );
            }
        };
        let mut response = response;
        let mut resolved_problem = false;
        if self.options.mvc_problem_details
            && response.is_mvc_error()
            && let Ok(mut problem) =
                serde_json::from_slice::<ultrafast_webmvc::web::ProblemDetail>(response.body())
        {
            problem.set_instance(&path);
            if let Ok(bytes) = serde_json::to_vec(&problem) {
                response.set_body(bytes);
                resolved_problem = true;
            }
        }
        let (mut parts, full) = to_hyper(response).into_parts();
        if !resolved_problem && (parts.status.is_client_error() || parts.status.is_server_error()) {
            let generated = parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with("application/problem+json"));
            if generated {
                if html && let Some((media, body)) = self.error_view(&path, parts.status, &request)
                {
                    let language = request_locale(&request).unwrap_or_else(|| "en".into());
                    if let Ok(value) = HeaderValue::from_str(&language) {
                        parts.headers.insert(header::CONTENT_LANGUAGE, value);
                    }
                    return Self::error_response(parts.status, head, parts.headers, media, body);
                }
                return self.error(&path, parts.status, html, head, parts.headers);
            }
        }
        if !self.options.context.is_empty()
            && parts.status.is_redirection()
            && let Some(location) = parts
                .headers
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
            && location.starts_with('/')
            && !location.starts_with("//")
            && let Ok(value) = HeaderValue::from_str(&format!("{}{location}", self.options.context))
        {
            parts.headers.insert(header::LOCATION, value);
        }
        let bytes = match full.collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(impossible) => match impossible {},
        };
        if self.options.compression
            && !head
            && bytes.len() >= self.options.minimum_bytes
            && !parts.headers.contains_key(header::CONTENT_ENCODING)
            && !parts.headers.contains_key(header::CONTENT_RANGE)
            && parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|mime| {
                    self.options.mime_types.iter().any(|m| {
                        mime.split(';')
                            .next()
                            .is_some_and(|v| m.eq_ignore_ascii_case(v))
                    })
                })
        {
            parts
                .headers
                .append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            if gzip {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                if let Ok(encoded) = encoder.write_all(&bytes).and_then(|()| encoder.finish()) {
                    parts
                        .headers
                        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
                    parts.headers.remove(header::CONTENT_LENGTH);
                    return Response::from_parts(parts, Full::new(Bytes::from(encoded)));
                }
            }
        }
        Response::from_parts(parts, Full::new(bytes))
    }

    fn error_view(
        &self,
        path: &str,
        status: StatusCode,
        request: &Request,
    ) -> Option<(HeaderValue, Bytes)> {
        let status_code = status.as_u16();
        let mut view = ModelAndView::new("")
            .add_object(
                "timestamp",
                chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            )
            .add_object("status", status_code)
            .add_object("error", status.canonical_reason().unwrap_or("Http Status"));
        if self.options.include_path {
            view = view.add_object("path", path);
        }
        for name in [
            format!("error/{status_code}"),
            format!("error/{}xx", status_code / 100),
            "error".into(),
        ] {
            view.view_name = name;
            if let Some(rendered) = self.dispatcher.render_view(&view, request) {
                match rendered {
                    Ok(rendered) => {
                        return HeaderValue::from_str(&rendered.content_type.to_string())
                            .ok()
                            .map(|content_type| (content_type, rendered.body));
                    }
                    Err(error) => {
                        log::error!("Failed to render error view {}: {error}", view.view_name);
                        break;
                    }
                }
            }
        }
        None
    }

    fn error(
        &self,
        path: &str,
        status: StatusCode,
        html: bool,
        head: bool,
        headers: HeaderMap,
    ) -> Response<Full<Bytes>> {
        let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let reason = status.canonical_reason().unwrap_or("Http Status");
        let (media, body) = if html && self.options.whitelabel {
            let error_path = &self.options.error_path;
            let error_path = error_path
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            (
                "text/html;charset=UTF-8",
                format!(
                    "<html><body><h1>Whitelabel Error Page</h1><p>This application has no explicit mapping for {error_path}, so you are seeing this as a fallback.</p><div id='created'>{timestamp}</div><div>There was an unexpected error (type={reason}, status={}).</div></body></html>",
                    status.as_u16()
                ),
            )
        } else {
            let mut attrs =
                serde_json::json!({"timestamp":timestamp,"status":status.as_u16(),"error":reason});
            if self.options.include_path {
                attrs["path"] = path.into();
            }
            ("application/json", attrs.to_string())
        };
        Self::error_response(
            status,
            head,
            headers,
            HeaderValue::from_static(media),
            Bytes::from(body),
        )
    }

    fn error_response(
        status: StatusCode,
        head: bool,
        mut headers: HeaderMap,
        media: HeaderValue,
        body: Bytes,
    ) -> Response<Full<Bytes>> {
        headers.remove(header::CONTENT_LENGTH);
        headers.insert(header::CONTENT_TYPE, media);
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
        }
        let mut response = Response::new(Full::new(if head { Bytes::new() } else { body }));
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        response
    }
}

fn quality(part: &str) -> (&str, f32) {
    let mut pieces = part.trim().split(';');
    let value = pieces.next().unwrap_or_default();
    let q = pieces
        .find_map(|p| p.trim().strip_prefix("q="))
        .map_or(1.0, |s| s.parse::<f32>().unwrap_or(0.0));
    (value.trim(), q)
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    let mut explicit = None;
    let mut wildcard = false;
    for (encoding, q) in headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(quality)
    {
        if encoding.eq_ignore_ascii_case("gzip") {
            explicit = Some(q > 0.0);
        }
        if encoding == "*" {
            wildcard = q > 0.0;
        }
    }
    explicit.unwrap_or(wildcard)
}

fn prefers_html(headers: &HeaderMap) -> bool {
    let mut html: f32 = 0.0;
    let mut json: f32 = 0.0;
    for (media, q) in headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(quality)
    {
        match media {
            "text/html" => html = html.max(q),
            "application/json" => json = json.max(q),
            _ => {}
        }
    }
    html > 0.0 && html >= json
}
