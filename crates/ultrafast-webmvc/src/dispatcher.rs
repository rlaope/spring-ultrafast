//! The request pipeline. Spring: `DispatcherServlet#doDispatch` with
//! `RequestMappingHandlerMapping` (lookup + `handleNoMatch`), `HandlerExecutionChain`
//! (interceptors), `RequestMappingHandlerAdapter` (invoke + return value handling),
//! `HandlerExceptionResolverComposite` (`@ExceptionHandler` methods, then
//! `ResponseEntityExceptionHandler`-style problem details) and the `/**` resource handler.

use std::cmp::Ordering;
use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::codec::{Negotiated, negotiate};
use ultrafast_web::{
    BodyKind, CorsConfiguration, HttpHeaders, HttpMessageCodecs, HttpMethod, HttpStatus,
    HttpStatusCode, MediaType, PathContainer, PathPattern, PathPatternParser, ProblemDetail,
};

use crate::args::Invocation;
use crate::condition::{RequestMappingInfo, accepted_media_types};
use crate::error::{HandlerError, MvcError, ResponseStatusError};
use crate::handler::{
    Controller, ExceptionHandlerMethod, ExceptionHandlers, HandlerMethod, MappedInterceptor,
};
use crate::reply::{ModelAndView, RenderedView, Reply, ReplyBody, ViewResolver};
use crate::request::{Request, Response};
use crate::resource::ResourceHandler;

type RequestDispatch = dyn Fn(&Dispatcher, Request) -> (Response, Arc<Request>) + Send + Sync;

/// A registered mapping: the combined info plus the handler.
#[derive(Clone, Debug)]
pub struct Mapping {
    /// Type-level + method-level conditions.
    pub info: RequestMappingInfo,
    /// The handler.
    pub handler: HandlerMethod,
    /// Exception handlers of the declaring controller (checked before advice).
    local_advice: Option<usize>,
}

/// Builds a [`Dispatcher`]. Spring: `WebMvcConfigurationSupport` assembling the handler
/// mapping, adapter and resolvers.
#[derive(Default)]
pub struct DispatcherBuilder {
    parser: PathPatternParser,
    mappings: Vec<Mapping>,
    advice: Vec<Vec<ExceptionHandlerMethod>>,
    local_advice: Vec<Vec<ExceptionHandlerMethod>>,
    interceptors: Vec<MappedInterceptor>,
    codecs: Option<HttpMessageCodecs>,
    resources: Vec<ResourceHandler>,
    view_resolvers: Vec<Arc<dyn ViewResolver>>,
    cors: Vec<(PathPattern, CorsConfiguration)>,
    request_dispatch: Option<Arc<RequestDispatch>>,
    max_body_size: Option<usize>,
}

impl DispatcherBuilder {
    /// An empty builder (default codecs, no static resources).
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers every handler method of a controller (and its local exception handlers).
    pub fn controller<C: Controller + ?Sized>(
        mut self,
        controller: Arc<C>,
        local: Vec<ExceptionHandlerMethod>,
    ) -> Result<Self, String> {
        let type_info = controller.type_mapping();
        let local_idx = if local.is_empty() {
            None
        } else {
            self.local_advice.push(local);
            Some(self.local_advice.len() - 1)
        };
        for h in controller.handler_methods() {
            let info = type_info.combine(&h.mapping)?;
            if let Some(existing) = self.mappings.iter().find(|m| m.info == info) {
                return Err(format!(
                    "Ambiguous mapping. Cannot map '{}' method {}: There is already '{}' bean method mapped.",
                    h.name, info, existing.handler.name
                ));
            }
            self.mappings.push(Mapping {
                info,
                handler: h,
                local_advice: local_idx,
            });
        }
        Ok(self)
    }

    /// Adds a programmatic route (Spring: `registerMapping`).
    pub fn route(mut self, info: RequestMappingInfo, handler: HandlerMethod) -> Self {
        self.mappings.push(Mapping {
            info,
            handler,
            local_advice: None,
        });
        self
    }

    /// Adds global exception handlers (an `@ControllerAdvice` bean).
    pub fn advice<A: ExceptionHandlers + ?Sized>(mut self, advice: Arc<A>) -> Self {
        self.advice.push(advice.exception_handlers());
        self
    }

    /// Adds an interceptor.
    pub fn interceptor(mut self, i: MappedInterceptor) -> Self {
        self.interceptors.push(i);
        self
    }

    /// Replaces the message codecs.
    pub fn codecs(mut self, codecs: HttpMessageCodecs) -> Self {
        self.codecs = Some(codecs);
        self
    }

    /// Serves `pattern` (e.g. `/**`) from `locations`.
    pub fn resources(
        mut self,
        pattern: &str,
        locations: Vec<std::path::PathBuf>,
    ) -> Result<Self, String> {
        let p = self.parser.parse(pattern).map_err(|e| e.to_string())?;
        self.resources.push(ResourceHandler::new(p, locations));
        Ok(self)
    }

    /// Serves embedded classpath files after controller mappings.
    pub fn packed_resources(
        mut self,
        pattern: &str,
        files: std::collections::BTreeMap<String, &'static [u8]>,
        cache_control: Option<Arc<str>>,
    ) -> Result<Self, String> {
        let pattern = self.parser.parse(pattern).map_err(|e| e.to_string())?;
        self.resources
            .push(ResourceHandler::packed(pattern, files, cache_control));
        Ok(self)
    }

    /// Adds a view resolver.
    pub fn view_resolver(mut self, v: Arc<dyn ViewResolver>) -> Self {
        self.view_resolvers.push(v);
        self
    }

    /// Adds a CORS mapping.
    pub fn cors(mut self, pattern: PathPattern, config: CorsConfiguration) -> Self {
        self.cors.push((pattern, config));
        self
    }

    /// Request body limit in bytes (enforced by the server; default 10 MB).
    pub fn max_body_size(mut self, bytes: usize) -> Self {
        self.max_body_size = Some(bytes);
        self
    }

    /// Install an outer synchronous dispatch owner before route lookup (including
    /// unmatched requests and resources). `dispatch_using` continues inside it.
    pub fn request_dispatch(
        mut self,
        dispatch: impl Fn(&Dispatcher, Request) -> (Response, Arc<Request>) + Send + Sync + 'static,
    ) -> Self {
        self.request_dispatch = Some(Arc::new(dispatch));
        self
    }

    /// Builds the dispatcher.
    pub fn build(mut self) -> Dispatcher {
        self.interceptors.sort_by_key(MappedInterceptor::get_order);
        // The welcome page and `/**` resource handler go last (lowest precedence), as Spring
        // Boot's `SimpleUrlHandlerMapping` for resources runs after the annotated mappings.
        Dispatcher {
            inner: Arc::new(Inner {
                mappings: self.mappings,
                advice: self.advice,
                local_advice: self.local_advice,
                interceptors: self.interceptors,
                codecs: Arc::new(self.codecs.unwrap_or_default()),
                resources: self.resources,
                view_resolvers: self.view_resolvers,
                cors: self.cors,
                request_dispatch: self.request_dispatch,
                max_body_size: self.max_body_size.unwrap_or(DEFAULT_MAX_BODY_SIZE),
            }),
        }
    }
}

/// Default request body limit: 10 MB.
pub const DEFAULT_MAX_BODY_SIZE: usize = 10 * 1024 * 1024;

struct Inner {
    mappings: Vec<Mapping>,
    advice: Vec<Vec<ExceptionHandlerMethod>>,
    local_advice: Vec<Vec<ExceptionHandlerMethod>>,
    interceptors: Vec<MappedInterceptor>,
    codecs: Arc<HttpMessageCodecs>,
    resources: Vec<ResourceHandler>,
    view_resolvers: Vec<Arc<dyn ViewResolver>>,
    cors: Vec<(PathPattern, CorsConfiguration)>,
    request_dispatch: Option<Arc<RequestDispatch>>,
    max_body_size: usize,
}

/// What the lookup found.
enum Target {
    Handler(Box<Mapping>),
    Options(Vec<HttpMethod>),
    Resource(ResourceHandler),
    Welcome(ResourceHandler),
}

/// The front controller. Spring: `DispatcherServlet`. Cheap to clone.
#[derive(Clone)]
pub struct Dispatcher {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Dispatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dispatcher")
            .field("mappings", &self.inner.mappings.len())
            .field("interceptors", &self.inner.interceptors.len())
            .finish()
    }
}

impl Dispatcher {
    /// A builder.
    pub fn builder() -> DispatcherBuilder {
        DispatcherBuilder::new()
    }

    /// The registered mappings (Spring: `getHandlerMethods`).
    pub fn mappings(&self) -> &[Mapping] {
        &self.inner.mappings
    }

    /// The request body limit.
    pub fn max_body_size(&self) -> usize {
        self.inner.max_body_size
    }

    /// The codecs.
    pub fn codecs(&self) -> &Arc<HttpMessageCodecs> {
        &self.inner.codecs
    }

    /// Spring: `DispatcherServlet#doDispatch` + `processHandlerException` +
    /// `processDispatchResult`. Never panics on bad input; a panicking handler is caught by the
    /// server and turned into a 500.
    pub async fn dispatch(&self, req: Request) -> Response {
        self.dispatch_with_request(req).await.0
    }

    /// Keep the dispatch request (including its resolved locale/session) for an error view.
    pub async fn dispatch_with_request(&self, req: Request) -> (Response, Arc<Request>) {
        if let Some(dispatch) = &self.inner.request_dispatch {
            return dispatch(self, req);
        }
        self.dispatch_using(req, |_, _| None).await
    }

    /// Dispatch using a request-owned synchronous translated handler. The caller
    /// already owns the execution and the callback must not lock it again.
    pub async fn dispatch_using(
        &self,
        req: Request,
        mut invoke: impl FnMut(&HandlerMethod, &Invocation) -> Option<Result<Reply, HandlerError>>,
    ) -> (Response, Arc<Request>) {
        let is_head = *req.method() == HttpMethod::HEAD;
        let mut res = Response::new();
        let mut req = req;
        let lookup = PathContainer::parse_path(req.path());

        // CORS (Spring: `AbstractHandlerMapping#getCorsHandlerExecutionChain`).
        if let Some(pre) = self.apply_cors(&req, &lookup, &mut res) {
            return (pre, Arc::new(req));
        }

        let target = self.lookup(&mut req, &lookup);
        let req = Arc::new(req);
        let target = match target {
            Ok(t) => t,
            Err(e) => {
                self.resolve_error(e, &req, &mut res, None).await;
                return (finish(res, is_head), req);
            }
        };

        let response = match target {
            Target::Options(allowed) => {
                // Spring: `HttpOptionsHandler` (`Allow`, empty `Accept-Patch`).
                res.headers_mut().set_allow(&allowed);
                res.headers_mut().set("Accept-Patch", "");
                res.headers_mut().set("Accept-Query", "");
                res.headers_mut().set_content_length(0);
                finish(res, is_head)
            }
            Target::Resource(rh) => {
                let result = rh.handle(&req, &lookup);
                match result {
                    Ok(reply) => {
                        if let Err(e) = self.write_reply(reply, None, &req, &mut res) {
                            self.resolve_error(e, &req, &mut res, None).await;
                        }
                    }
                    Err(e) => {
                        self.resolve_error(e, &req, &mut res, None).await;
                    }
                }
                finish(res, is_head)
            }
            Target::Welcome(rh) => {
                let result = rh.handle_path(&req, "index.html");
                match result {
                    Ok(reply) => {
                        // Spring renders the welcome page as a view, and
                        // `DispatcherServlet#render` sets the response locale from the request.
                        let locale = request_locale(&req);
                        if let Some(lang) = &locale {
                            res.set_header("Content-Language", lang.clone());
                        }
                        if let Err(e) = self.write_reply(reply, None, &req, &mut res) {
                            self.resolve_error(e, &req, &mut res, None).await;
                        } else if let Some(lang) = &locale {
                            apply_locale_charset(lang, &mut res);
                        }
                    }
                    Err(e) => {
                        self.resolve_error(e, &req, &mut res, None).await;
                    }
                }
                finish(res, is_head)
            }
            Target::Handler(m) => {
                self.invoke_chain(*m, &req, &lookup, &mut res, &mut invoke)
                    .await;
                finish(res, is_head)
            }
        };
        (response, req)
    }

    /// Ask the configured view chain to resolve an MVC or container error view.
    pub fn render_view(
        &self,
        view: &ModelAndView,
        request: &Request,
    ) -> Option<Result<RenderedView, HandlerError>> {
        self.inner
            .view_resolvers
            .iter()
            .find_map(|resolver| resolver.render(view, request))
    }

    async fn invoke_chain(
        &self,
        m: Mapping,
        req: &Arc<Request>,
        lookup: &PathContainer,
        res: &mut Response,
        invoke: &mut impl FnMut(&HandlerMethod, &Invocation) -> Option<Result<Reply, HandlerError>>,
    ) {
        let interceptors: Vec<&MappedInterceptor> = self
            .inner
            .interceptors
            .iter()
            .filter(|i| i.matches(lookup))
            .collect();
        // preHandle in order; afterCompletion for those that returned true, in reverse.
        let mut applied = 0;
        for i in &interceptors {
            match i.interceptor().pre_handle(req, res, &m.handler) {
                Ok(true) => applied += 1,
                Ok(false) => {
                    after_completion(&interceptors[..applied], req, res, &m.handler, None);
                    return;
                }
                Err(e) => {
                    self.resolve_error(e, req, res, Some(&m)).await;
                    after_completion(&interceptors[..applied], req, res, &m.handler, None);
                    return;
                }
            }
        }
        let inv = Invocation::new(req.clone(), self.inner.codecs.clone());
        let result = match invoke(&m.handler, &inv) {
            Some(result) => result,
            None => (m.handler.invoke)(inv).await,
        };
        if let Some((_, cookie)) = req.new_session() {
            res.headers_mut().add("Set-Cookie", cookie);
        }
        let mut error: Option<HandlerError> = None;
        match result {
            Ok(reply) => {
                let mut ok = true;
                for i in interceptors[..applied].iter().rev() {
                    if let Err(e) = i.interceptor().post_handle(req, res, &m.handler) {
                        self.resolve_error(e, req, res, Some(&m)).await;
                        ok = false;
                        break;
                    }
                }
                if ok && let Err(e) = self.write_reply(reply, m.handler.response_status, req, res) {
                    error = Some(self.resolve_error(e, req, res, Some(&m)).await);
                }
            }
            Err(e) => {
                error = Some(self.resolve_error(e, req, res, Some(&m)).await);
            }
        }
        let unresolved = error.as_ref();
        after_completion(&interceptors[..applied], req, res, &m.handler, unresolved);
    }

    /// Spring: `RequestMappingInfoHandlerMapping#lookupHandlerMethod` + `handleNoMatch`.
    fn lookup(&self, req: &mut Request, lookup: &PathContainer) -> Result<Target, HandlerError> {
        let mut matches: Vec<(RequestMappingInfo, &Mapping)> = self
            .inner
            .mappings
            .iter()
            .filter_map(|m| m.info.get_matching_condition(req, lookup).map(|i| (i, m)))
            .collect();
        if !matches.is_empty() {
            let r: &Request = req;
            matches.sort_by(|a, b| a.0.compare_to(&b.0, r));
            if matches.len() > 1 && *req.method() != HttpMethod::OPTIONS {
                let (a, b) = (&matches[0], &matches[1]);
                if a.0.compare_to(&b.0, r) == Ordering::Equal {
                    return Err(format!(
                        "Ambiguous handler methods mapped for '{}': {{{}, {}}}",
                        req.path(),
                        a.1.handler.name,
                        b.1.handler.name
                    )
                    .into());
                }
            }
            let (info, mapping) = (matches[0].0.clone(), matches[0].1.clone());
            let pattern = &info.patterns.get_patterns()[0];
            if let Some(mi) = pattern.match_and_extract(lookup) {
                req.path_variables = mi.get_uri_variables().clone();
            }
            req.path_within_mapping = Some(
                pattern
                    .extract_path_within_pattern(lookup)
                    .value()
                    .to_string(),
            );
            return Ok(Target::Handler(Box::new(mapping)));
        }
        self.handle_no_match(req, lookup)
    }

    /// Spring: `handleNoMatch` / `PartialMatchHelper`.
    fn handle_no_match(
        &self,
        req: &Request,
        lookup: &PathContainer,
    ) -> Result<Target, HandlerError> {
        let partial: Vec<&Mapping> = self
            .inner
            .mappings
            .iter()
            .filter(|m| m.info.patterns.get_matching_condition(lookup).is_some())
            .collect();
        if !partial.is_empty() {
            let method_ok: Vec<&&Mapping> = partial
                .iter()
                .filter(|m| m.info.methods.get_matching_condition(req).is_some())
                .collect();
            if method_ok.is_empty() {
                let mut allowed: Vec<HttpMethod> = Vec::new();
                for m in &partial {
                    for x in m.info.methods.get_methods() {
                        if !allowed.contains(x) {
                            allowed.push(x.clone());
                        }
                    }
                }
                if *req.method() == HttpMethod::OPTIONS {
                    return Ok(Target::Options(options_allow(&allowed)));
                }
                return Err(MvcError::MethodNotSupported {
                    method: req.method().clone(),
                    supported: allowed,
                }
                .into());
            }
            let consumes_ok: Vec<&&&Mapping> = method_ok
                .iter()
                .filter(|m| m.info.consumes.get_matching_condition(req).is_some())
                .collect();
            if consumes_ok.is_empty() {
                let mut types: Vec<MediaType> = Vec::new();
                for m in &method_ok {
                    for t in m.info.consumes.get_consumable_media_types() {
                        if !types.contains(&t) {
                            types.push(t);
                        }
                    }
                }
                return Err(MvcError::MediaTypeNotSupported {
                    content_type: req.content_type().ok().flatten().map(|c| c.to_string()),
                    supported: types,
                    method: req.method().clone(),
                }
                .into());
            }
            let produces_ok = consumes_ok
                .iter()
                .any(|m| m.info.produces.get_matching_condition(req).is_some());
            if !produces_ok {
                let mut types: Vec<MediaType> = Vec::new();
                for m in &consumes_ok {
                    for t in m.info.produces.get_producible_media_types() {
                        if !types.contains(&t) {
                            types.push(t);
                        }
                    }
                }
                return Err(MvcError::NotAcceptable { supported: types }.into());
            }
            let params: Vec<String> = consumes_ok
                .iter()
                .filter(|m| m.info.params.get_matching_condition(req).is_none())
                .map(|m| {
                    m.info
                        .params
                        .get_expressions()
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .collect();
            if !params.is_empty() {
                return Err(MvcError::UnsatisfiedParams(format!(
                    "\"{}\"",
                    params.join("\" OR \"")
                ))
                .into());
            }
        }
        // Spring Boot's `WelcomePageHandlerMapping`: `GET /` serves `index.html` from the
        // static locations.
        if lookup.value() == "/" && matches!(req.method(), HttpMethod::GET | HttpMethod::HEAD) {
            for rh in &self.inner.resources {
                if rh.has_index() {
                    return Ok(Target::Welcome(rh.clone()));
                }
            }
        }
        // Static resources (Spring Boot's `/**` handler); a resource handler 404 is
        // `NoResourceFoundException`.
        for rh in &self.inner.resources {
            if rh.pattern().matches(lookup) {
                return Ok(Target::Resource(rh.clone()));
            }
        }
        Err(MvcError::NoResourceFound {
            method: req.method().clone(),
            uri: req.path().to_string(),
            path: normalize_lookup(lookup.value()),
        }
        .into())
    }

    fn apply_cors(
        &self,
        req: &Request,
        lookup: &PathContainer,
        res: &mut Response,
    ) -> Option<Response> {
        let origin = req.header(HttpHeaders::ORIGIN)?;
        let config = self
            .inner
            .cors
            .iter()
            .find(|(p, _)| p.matches(lookup))
            .map(|(_, c)| c)?;
        let pre_flight = *req.method() == HttpMethod::OPTIONS
            && req
                .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)
                .is_some();
        let rejected = || {
            let mut r = Response::new();
            r.set_status(HttpStatus::FORBIDDEN);
            r.set_body(Bytes::from_static(b"Invalid CORS request"));
            Some(r)
        };
        let allow_origin = match config.check_origin(Some(origin)) {
            Ok(Some(o)) => o,
            _ => return rejected(),
        };
        let h = res.headers_mut();
        h.add(HttpHeaders::VARY, "Origin");
        h.add(HttpHeaders::VARY, "Access-Control-Request-Method");
        h.add(HttpHeaders::VARY, "Access-Control-Request-Headers");
        if pre_flight {
            let method =
                HttpMethod::value_of(req.header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)?);
            let Some(methods) = config.check_http_method(Some(&method)) else {
                return rejected();
            };
            let req_headers: Vec<String> = req
                .header(HttpHeaders::ACCESS_CONTROL_REQUEST_HEADERS)
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let refs: Vec<&str> = req_headers.iter().map(String::as_str).collect();
            let allowed_headers = config.check_headers(Some(&refs));
            if !refs.is_empty() && allowed_headers.is_none() {
                return rejected();
            }
            let mut r = Response::new();
            let h = r.headers_mut();
            h.add_all(res.headers());
            h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN, allow_origin);
            h.set(
                HttpHeaders::ACCESS_CONTROL_ALLOW_METHODS,
                methods
                    .iter()
                    .map(HttpMethod::name)
                    .collect::<Vec<_>>()
                    .join(","),
            );
            if let Some(ah) = allowed_headers.filter(|a| !a.is_empty()) {
                h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_HEADERS, ah.join(", "));
            }
            if config.get_allow_credentials() == Some(true) {
                h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
            }
            if let Some(age) = config.get_max_age() {
                h.set(HttpHeaders::ACCESS_CONTROL_MAX_AGE, age.to_string());
            }
            return Some(r);
        }
        h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN, allow_origin);
        if let Some(exposed) = config.get_exposed_headers().filter(|e| !e.is_empty()) {
            h.set(
                HttpHeaders::ACCESS_CONTROL_EXPOSE_HEADERS,
                exposed.join(", "),
            );
        }
        if config.get_allow_credentials() == Some(true) {
            h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
        }
        None
    }

    /// Spring: `processHandlerException`: local `@ExceptionHandler`s, then advice, then the
    /// framework defaults. Returns the error for `afterCompletion`.
    async fn resolve_error(
        &self,
        error: HandlerError,
        req: &Request,
        res: &mut Response,
        mapping: Option<&Mapping>,
    ) -> HandlerError {
        res.reset_body();
        let local = mapping
            .and_then(|m| m.local_advice)
            .map(|i| &self.inner.local_advice[i]);
        let chains = local.into_iter().chain(self.inner.advice.iter());
        for handlers in chains {
            for h in handlers {
                if let Some(result) = (h.handle)(&error, req) {
                    match result {
                        Ok(reply) => match self.write_reply(reply, h.response_status, req, res) {
                            Ok(()) => return error,
                            Err(e2) => {
                                self.write_default_error(&e2, req, res);
                                return error;
                            }
                        },
                        Err(e2) => {
                            // An exception handler failed: fall back to the defaults for it.
                            self.write_default_error(&e2, req, res);
                            return error;
                        }
                    }
                }
            }
        }
        self.write_default_error(&error, req, res);
        error
    }

    /// Spring: `ResponseEntityExceptionHandler` for MVC exceptions (problem details), and
    /// Spring Boot's error handling for everything else (500).
    fn write_default_error(&self, error: &HandlerError, req: &Request, res: &mut Response) {
        res.reset_body();
        res.mark_default_error();
        let (problem, headers) = if let Some(e) = error.downcast_ref::<MvcError>() {
            res.mark_mvc_error();
            (e.problem_detail(), e.headers())
        } else if let Some(e) = error.downcast_ref::<ResponseStatusError>() {
            (e.problem_detail(), HttpHeaders::new())
        } else {
            (
                ProblemDetail::for_status(HttpStatus::INTERNAL_SERVER_ERROR),
                HttpHeaders::new(),
            )
        };
        let status = problem.get_status();
        let mut problem = problem;
        if problem.get_instance().is_none() && status >= 500 {
            problem.set_instance(req.path());
        }
        res.headers_mut().add_all(&headers);
        res.set_status(status);
        if status == 400 {
            // Tomcat closes the connection after a 400 error response.
            res.set_header("Connection", "close");
        }
        let body = serde_json::to_vec(&problem).unwrap_or_default();
        res.headers_mut()
            .set_content_type(&MediaType::application_problem_json());
        res.set_body(body);
    }

    /// Spring: the return value handlers (`writeWithMessageConverters`).
    fn write_reply(
        &self,
        reply: Reply,
        default_status: Option<HttpStatusCode>,
        req: &Request,
        res: &mut Response,
    ) -> Result<(), HandlerError> {
        let status = reply.status.or(default_status);
        if let Some(s) = status {
            res.set_status(s);
        }
        res.headers_mut().add_all(&reply.headers);
        match reply.body {
            ReplyBody::None => Ok(()),
            ReplyBody::Bytes {
                bytes,
                content_type,
            } => {
                if let Some(ct) = content_type {
                    res.headers_mut().set_content_type(&ct);
                }
                res.set_body(bytes);
                Ok(())
            }
            ReplyBody::Problem(mut p) => {
                if p.get_instance().is_none() && p.get_status() >= 500 {
                    p.set_instance(req.path());
                }
                // For ResponseEntity<ProblemDetail>, Spring keeps the entity's
                // HTTP status and serializes the problem's own status in the body.
                if status.is_none() {
                    res.set_status(p.get_status());
                }
                // Spring: Jackson's converter supports only `application/problem+json` for
                // ProblemDetail, and the processor falls back to it when nothing is compatible.
                let selected = MediaType::application_problem_json();
                res.headers_mut().set_content_type(&selected);
                res.set_body(
                    serde_json::to_vec(&p).map_err(|e| MvcError::NotWritable(e.to_string()))?,
                );
                Ok(())
            }
            ReplyBody::Value { value, kind } => self.write_value(value.as_ref(), kind, req, res),
            ReplyBody::View(mav) => {
                let rendered = self.render_view(&mav, req).ok_or_else(|| {
                    format!("Could not resolve view with name '{}'", mav.view_name)
                })??;
                res.headers_mut().set_content_type(&rendered.content_type);
                res.set_body(rendered.body);
                Ok(())
            }
        }
    }

    fn write_value(
        &self,
        value: &(dyn erased_serde::Serialize + Send + Sync),
        kind: BodyKind,
        req: &Request,
        res: &mut Response,
    ) -> Result<(), HandlerError> {
        let codecs = &self.inner.codecs;
        // A Content-Type set by the handler (ResponseEntity) wins (Spring: isContentTypePreset).
        let preset = res
            .headers()
            .get_content_type()
            .filter(MediaType::is_concrete);
        let selected = match preset {
            Some(ct) => ct,
            None => {
                let accepted = match accepted_media_types(req) {
                    Ok(a) => a,
                    Err(_) => {
                        let series = res.status().value() / 100;
                        if series == 4 || series == 5 {
                            vec![MediaType::all()]
                        } else {
                            return Err(MvcError::NotAcceptable {
                                supported: Vec::new(),
                            }
                            .into());
                        }
                    }
                };
                let producible = codecs.producible_media_types(kind);
                if producible.is_empty() {
                    return Err(MvcError::NotWritable(format!(
                        "No converter found for return value of kind {kind:?}"
                    ))
                    .into());
                }
                match negotiate(&accepted, &producible) {
                    Negotiated::Selected(m) => m,
                    Negotiated::NotAcceptable(p) => {
                        return Err(MvcError::NotAcceptable { supported: p }.into());
                    }
                }
            }
        };
        let codec = codecs
            .writer(kind, &selected)
            .ok_or_else(|| MvcError::NotAcceptable {
                supported: codecs.producible_media_types(kind),
            })?;
        let bytes = codec
            .write(value as &dyn erased_serde::Serialize, &selected)
            .map_err(|e| MvcError::NotWritable(e.to_string()))?;
        res.headers_mut()
            .set_content_type(&codec.content_type_for(&selected));
        res.set_body(bytes);
        Ok(())
    }
}

fn after_completion(
    interceptors: &[&MappedInterceptor],
    req: &Request,
    res: &Response,
    h: &HandlerMethod,
    e: Option<&HandlerError>,
) {
    for i in interceptors.iter().rev() {
        i.interceptor().after_completion(req, res, h, e);
    }
}

/// The servlet-resolved locale, or the preferred locale of `Accept-Language` if
/// no resolver ran. `None` when neither is present.
pub fn request_locale(req: &Request) -> Option<String> {
    if let Some(locale) = req.resolved_locale() {
        return Some(locale.to_owned());
    }
    let header = req.header("Accept-Language")?;
    let mut best: Option<(f64, String)> = None;
    for part in header.split(',') {
        let mut it = part.split(';');
        let tag = it.next().unwrap_or("").trim();
        if tag.is_empty() || tag == "*" {
            continue;
        }
        let q = it
            .filter_map(|p| p.trim().strip_prefix("q="))
            .find_map(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(1.0);
        if q <= 0.0 {
            continue;
        }
        if best.as_ref().is_none_or(|(bq, _)| q > *bq) {
            let mut sub = tag.split(['-', '_']);
            let lang = sub.next().unwrap_or("").to_ascii_lowercase();
            if lang.is_empty() || !lang.chars().all(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let normalized = match sub.next() {
                Some(r) if r.len() == 2 => format!("{lang}-{}", r.to_ascii_uppercase()),
                Some(r) if !r.is_empty() => format!("{lang}-{r}"),
                _ => lang,
            };
            best = Some((q, normalized));
        }
    }
    best.map(|(_, t)| t)
}

/// Tomcat's `Response#setLocale` charset mapping as Spring Boot configures it
/// (`resetDefaultLocaleMapping`: `en`, `fr` and `ja` map to UTF-8, others to nothing): a
/// mapped locale adds `charset=UTF-8` to a `Content-Type` without one.
fn apply_locale_charset(lang: &str, res: &mut Response) {
    let language = lang.split('-').next().unwrap_or("");
    if !matches!(language, "en" | "fr" | "ja") {
        return;
    }
    if let Some(ct) = res.headers().get_content_type()
        && ct.get_charset().is_none()
        && let Ok(with) = MediaType::with_charset(ct.get_type(), ct.get_subtype(), "UTF-8")
    {
        res.headers_mut().set_content_type(&with);
    }
}

/// Spring: `HttpOptionsHandler#initAllowedHttpMethods`.
fn options_allow(declared: &[HttpMethod]) -> Vec<HttpMethod> {
    if declared.is_empty() {
        return HttpMethod::values()
            .into_iter()
            .filter(|m| *m != HttpMethod::TRACE)
            .collect();
    }
    let mut out: Vec<HttpMethod> = Vec::new();
    for m in declared {
        if !out.contains(m) {
            out.push(m.clone());
        }
        if *m == HttpMethod::GET && !out.contains(&HttpMethod::HEAD) {
            out.push(HttpMethod::HEAD);
        }
    }
    if !out.contains(&HttpMethod::OPTIONS) {
        out.push(HttpMethod::OPTIONS);
    }
    out
}

/// The path within Spring Boot's `/**` resource mapping, normalized as Spring does before
/// reporting it in `NoResourceFoundException` (`/greet/` -> `greet`).
fn normalize_lookup(path: &str) -> String {
    let p = crate::resource::normalize_input_path(path);
    p.trim_end_matches('/').to_string()
}

/// HEAD: drop the body but keep `Content-Length` (Spring/Tomcat compute it from the GET body).
fn finish(mut res: Response, is_head: bool) -> Response {
    if is_head {
        let len = res.body().len();
        res.set_body(Bytes::new());
        if !res.headers().contains_header(HttpHeaders::CONTENT_LENGTH) {
            res.headers_mut().set_content_length(len as u64);
        }
    }
    res
}
