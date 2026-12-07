//! Functional routing. Spring: `HandlerFunction`, `RouterFunction`, `HandlerFilterFunction`,
//! `RouterFunctions` (`route`, `nest`, `resources`) and `RouterFunctions.Builder`
//! (`RouterFunctions.route().GET(..).build()`).
//!
//! `Mono<T>` is a Rust `Future<Output = Result<T, HandlerError>>`; a router that finds no
//! handler returns `None` (Spring: an empty `Mono`).

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use ultrafast_web::{
    HttpHeaders, HttpMethod, HttpStatus, MediaType, PathPattern, PathPatternParser,
};

use crate::error::HandlerError;
use crate::predicate::{RequestPredicate, RequestPredicates};
use crate::request::ServerRequest;
use crate::response::ServerResponse;

/// The future a handler returns. Spring: `Mono<ServerResponse>`.
pub type ResponseFuture = BoxFuture<'static, Result<ServerResponse, HandlerError>>;

type HandlerFnBox = dyn Fn(ServerRequest) -> ResponseFuture + Send + Sync;

/// A function that handles a request. Spring: `HandlerFunction<ServerResponse>`.
#[derive(Clone)]
pub struct HandlerFunction(Arc<HandlerFnBox>);

impl std::fmt::Debug for HandlerFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HandlerFunction@{:p}", Arc::as_ptr(&self.0) as *const ())
    }
}

impl PartialEq for HandlerFunction {
    /// Identity (Spring compares handler function instances by reference).
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl HandlerFunction {
    /// An async handler: `async fn h(req: ServerRequest) -> Result<ServerResponse, E>`.
    pub fn new<F, Fut, E>(f: F) -> Self
    where
        F: Fn(ServerRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ServerResponse, E>> + Send + 'static,
        E: Into<HandlerError> + 'static,
    {
        HandlerFunction(Arc::new(move |r| {
            let fut = f(r);
            Box::pin(async move { fut.await.map_err(Into::into) })
        }))
    }

    /// A synchronous handler (Spring: `request -> ServerResponse.ok().build()`).
    pub fn sync<F>(f: F) -> Self
    where
        F: Fn(ServerRequest) -> Result<ServerResponse, HandlerError> + Send + Sync + 'static,
    {
        HandlerFunction(Arc::new(move |r| {
            let res = f(r);
            Box::pin(async move { res })
        }))
    }

    /// Spring: `handle(request)`.
    pub fn handle(&self, request: ServerRequest) -> ResponseFuture {
        (self.0)(request)
    }
}

/// `next` of a [`HandlerFilterFunction`]: the rest of the chain.
pub type Next = HandlerFunction;

type FilterFnBox = dyn Fn(ServerRequest, Next) -> ResponseFuture + Send + Sync;

/// Spring: `HandlerFilterFunction<ServerResponse, ServerResponse>`.
#[derive(Clone)]
pub struct HandlerFilterFunction(Arc<FilterFnBox>);

impl HandlerFilterFunction {
    /// A filter. Call `next.handle(request)` to continue.
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn(ServerRequest, Next) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ServerResponse, HandlerError>> + Send + 'static,
    {
        HandlerFilterFunction(Arc::new(move |r, n| Box::pin(f(r, n))))
    }

    /// Spring: `filter(request, next)`.
    pub fn filter(&self, request: ServerRequest, next: Next) -> ResponseFuture {
        (self.0)(request, next)
    }

    /// Spring: `andThen(after)`: `self` runs first and wraps `after`.
    pub fn and_then(&self, after: HandlerFilterFunction) -> HandlerFilterFunction {
        let first = self.clone();
        HandlerFilterFunction(Arc::new(move |req, next| {
            let after = after.clone();
            let inner = HandlerFunction(Arc::new(move |r| after.filter(r, next.clone())));
            first.filter(req, inner)
        }))
    }

    /// Spring: `apply(handler)`: the filtered handler.
    pub fn apply(&self, handler: HandlerFunction) -> HandlerFunction {
        let f = self.clone();
        HandlerFunction(Arc::new(move |r| f.filter(r, handler.clone())))
    }

    /// Spring: `HandlerFilterFunction.ofRequestProcessor`.
    pub fn of_request_processor(
        f: impl Fn(ServerRequest) -> ServerRequest + Send + Sync + 'static,
    ) -> Self {
        let f = Arc::new(f);
        HandlerFilterFunction(Arc::new(move |r, next| next.handle(f(r))))
    }

    /// Spring: `HandlerFilterFunction.ofResponseProcessor`.
    pub fn of_response_processor(
        f: impl Fn(&ServerRequest, ServerResponse) -> ServerResponse + Send + Sync + 'static,
    ) -> Self {
        let f = Arc::new(f);
        HandlerFilterFunction(Arc::new(move |r, next| {
            let f = f.clone();
            let r2 = r.clone();
            Box::pin(async move { next.handle(r).await.map(|res| f(&r2, res)) })
        }))
    }
}

/// Route attributes (Spring: `Map<String, Object>`; values are strings here).
pub type RouteAttributes = BTreeMap<String, String>;

/// Spring: `RouterFunctions.Visitor`.
pub trait RouterVisitor {
    /// Spring: `startNested(predicate)`.
    fn start_nested(&mut self, _predicate: &RequestPredicate) {}
    /// Spring: `endNested(predicate)`.
    fn end_nested(&mut self, _predicate: &RequestPredicate) {}
    /// Spring: `route(predicate, handler)`.
    fn route(&mut self, _predicate: &RequestPredicate, _handler: &HandlerFunction) {}
    /// Spring: `resources(lookup)`.
    fn resources(&mut self, _description: &str) {}
    /// Spring: `attributes(map)`.
    fn attributes(&mut self, _attributes: &RouteAttributes) {}
    /// Spring: `unknown(routerFunction)`.
    fn unknown(&mut self, _router: &RouterFunction) {}
}

type CustomRoute = Box<dyn Fn(&ServerRequest) -> Option<HandlerFunction> + Send + Sync>;

enum Kind {
    Route(RequestPredicate, HandlerFunction),
    Nest(RequestPredicate, RouterFunction),
    Compose(Vec<RouterFunction>),
    Filtered(RouterFunction, HandlerFilterFunction),
    Attributes(RouterFunction, RouteAttributes),
    Resources(ResourceLookup),
    Custom(CustomRoute),
}

/// Maps a request to a handler. Spring: `RouterFunction<ServerResponse>`.
#[derive(Clone)]
pub struct RouterFunction(Arc<Kind>);

impl std::fmt::Debug for RouterFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &*self.0 {
            Kind::Route(p, _) => write!(f, "{p} -> handler"),
            Kind::Nest(p, r) => write!(f, "{p} => {{ {r:?} }}"),
            Kind::Compose(v) => {
                let parts: Vec<String> = v.iter().map(|r| format!("{r:?}")).collect();
                write!(f, "{}", parts.join("\n"))
            }
            Kind::Filtered(r, _) | Kind::Attributes(r, _) => write!(f, "{r:?}"),
            Kind::Resources(l) => write!(
                f,
                "{} -> {}",
                l.pattern.get_pattern_string(),
                l.location.display()
            ),
            Kind::Custom(_) => write!(f, "<router function>"),
        }
    }
}

impl RouterFunction {
    /// A router from a closure. Spring: a `RouterFunction` lambda.
    pub fn of(
        f: impl Fn(&ServerRequest) -> Option<HandlerFunction> + Send + Sync + 'static,
    ) -> Self {
        RouterFunction(Arc::new(Kind::Custom(Box::new(f))))
    }

    /// Spring: `route(request)`: the handler for the request, if any. A nested match copies
    /// the nested attributes (path variables, matching pattern) into the request.
    pub fn route(&self, request: &ServerRequest) -> Option<HandlerFunction> {
        match &*self.0 {
            Kind::Route(p, h) => p.test(request).then(|| h.clone()),
            Kind::Nest(p, r) => {
                let nested = p.nest(request)?;
                let found = r.route(&nested)?;
                request
                    .attributes()
                    .replace_all(nested.attributes().snapshot());
                Some(found)
            }
            Kind::Compose(v) => v.iter().find_map(|r| r.route(request)),
            Kind::Filtered(r, f) => r.route(request).map(|h| f.apply(h)),
            Kind::Attributes(r, _) => r.route(request),
            Kind::Resources(l) => {
                let file = l.lookup(request)?;
                Some(resource_handler(file, l.headers.clone()))
            }
            Kind::Custom(f) => f(request),
        }
    }

    /// Spring: `and(other)`.
    pub fn and(&self, other: RouterFunction) -> RouterFunction {
        RouterFunction(Arc::new(Kind::Compose(vec![self.clone(), other])))
    }

    /// Spring: `andOther(other)` (same as [`RouterFunction::and`]: every response type is
    /// `ServerResponse` here).
    pub fn and_other(&self, other: RouterFunction) -> RouterFunction {
        self.and(other)
    }

    /// Spring: `andRoute(predicate, handler)`.
    pub fn and_route(
        &self,
        predicate: RequestPredicate,
        handler: HandlerFunction,
    ) -> RouterFunction {
        self.and(RouterFunctions::route(predicate, handler))
    }

    /// Spring: `andNest(predicate, router)`.
    pub fn and_nest(&self, predicate: RequestPredicate, router: RouterFunction) -> RouterFunction {
        self.and(RouterFunctions::nest(predicate, router))
    }

    /// Spring: `filter(filterFunction)`.
    pub fn filter(&self, filter: HandlerFilterFunction) -> RouterFunction {
        RouterFunction(Arc::new(Kind::Filtered(self.clone(), filter)))
    }

    /// Spring: `withAttribute(name, value)`.
    pub fn with_attribute(&self, name: &str, value: &str) -> RouterFunction {
        self.with_attributes(|a| {
            a.insert(name.to_string(), value.to_string());
        })
    }

    /// Spring: `withAttributes(Consumer<Map>)`. Adding to an attributed router keeps its
    /// existing attributes (Spring: `AttributesRouterFunction#withAttributes`).
    pub fn with_attributes(&self, f: impl FnOnce(&mut RouteAttributes)) -> RouterFunction {
        let (delegate, mut attrs) = match &*self.0 {
            Kind::Attributes(d, a) => (d.clone(), a.clone()),
            _ => (self.clone(), RouteAttributes::new()),
        };
        f(&mut attrs);
        RouterFunction(Arc::new(Kind::Attributes(delegate, attrs)))
    }

    /// Spring: `accept(visitor)`.
    pub fn accept(&self, visitor: &mut dyn RouterVisitor) {
        match &*self.0 {
            Kind::Route(p, h) => visitor.route(p, h),
            Kind::Nest(p, r) => {
                visitor.start_nested(p);
                r.accept(visitor);
                visitor.end_nested(p);
            }
            Kind::Compose(v) => v.iter().for_each(|r| r.accept(visitor)),
            Kind::Filtered(r, _) => r.accept(visitor),
            Kind::Attributes(r, a) => {
                visitor.attributes(a);
                r.accept(visitor);
            }
            Kind::Resources(l) => visitor.resources(&format!(
                "{} -> {}",
                l.pattern.get_pattern_string(),
                l.location.display()
            )),
            Kind::Custom(_) => visitor.unknown(self),
        }
    }
}

/// Spring: `RouterFunctions` (static methods).
pub struct RouterFunctions;

impl RouterFunctions {
    /// Spring: `RouterFunctions.route()`: a new builder.
    pub fn builder() -> RouterFunctionBuilder {
        RouterFunctionBuilder::default()
    }

    /// Spring: `RouterFunctions.route(predicate, handler)`.
    pub fn route(predicate: RequestPredicate, handler: HandlerFunction) -> RouterFunction {
        RouterFunction(Arc::new(Kind::Route(predicate, handler)))
    }

    /// Spring: `RouterFunctions.nest(predicate, router)`.
    pub fn nest(predicate: RequestPredicate, router: RouterFunction) -> RouterFunction {
        RouterFunction(Arc::new(Kind::Nest(predicate, router)))
    }

    /// Spring: `RouterFunctions.resources(pattern, location)`: serves files under the
    /// directory `location` for requests matching `pattern`.
    pub fn resources(pattern: &str, location: impl Into<PathBuf>) -> RouterFunction {
        Self::resources_with(pattern, location, None)
    }

    fn resources_with(
        pattern: &str,
        location: impl Into<PathBuf>,
        headers: Option<ResourceHeaders>,
    ) -> RouterFunction {
        let pattern = PathPatternParser::new()
            .parse(pattern)
            .unwrap_or_else(|e| panic!("invalid resource pattern {pattern:?}: {e}"));
        RouterFunction(Arc::new(Kind::Resources(ResourceLookup {
            pattern,
            location: location.into(),
            headers,
        })))
    }
}

/// Edits headers of a resource response. Spring: `BiConsumer<Resource, HttpHeaders>`.
pub type ResourceHeaders = Arc<dyn Fn(&Path, &mut HttpHeaders) + Send + Sync>;

struct ResourceLookup {
    pattern: PathPattern,
    location: PathBuf,
    headers: Option<ResourceHeaders>,
}

impl ResourceLookup {
    /// Spring: `PathResourceLookupFunction#apply`.
    fn lookup(&self, request: &ServerRequest) -> Option<PathBuf> {
        let path = request.path_container();
        if !self.pattern.matches(&path) {
            return None;
        }
        let within = self.pattern.extract_path_within_pattern(&path);
        let rel = within
            .value()
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        let decoded = crate::exchange::decode_lenient(&rel);
        if rel.is_empty()
            || decoded.split('/').any(|s| s == ".." || s.contains(':'))
            || decoded.contains('\0')
        {
            return None;
        }
        let base = self.location.canonicalize().ok()?;
        let canon = self.location.join(&decoded).canonicalize().ok()?;
        (canon.starts_with(&base) && canon.is_file()).then_some(canon)
    }
}

/// The `Content-Type` for a file name.
pub fn media_type_for(path: &Path) -> MediaType {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let (t, s) = match ext.as_str() {
        "html" | "htm" => ("text", "html"),
        "txt" => ("text", "plain"),
        "css" => ("text", "css"),
        "js" | "mjs" => ("text", "javascript"),
        "json" => ("application", "json"),
        "xml" => ("application", "xml"),
        "png" => ("image", "png"),
        "jpg" | "jpeg" => ("image", "jpeg"),
        "gif" => ("image", "gif"),
        "svg" => ("image", "svg+xml"),
        "ico" => ("image", "x-icon"),
        "pdf" => ("application", "pdf"),
        _ => ("application", "octet-stream"),
    };
    MediaType::new(t, s).unwrap_or_else(|_| MediaType::application_octet_stream())
}

/// Spring: `ResourceHandlerFunction` (`GET`: the file, `HEAD`: headers only, `OPTIONS`:
/// `Allow`, else `405`).
fn resource_handler(file: PathBuf, headers: Option<ResourceHeaders>) -> HandlerFunction {
    let file = Arc::new(file);
    HandlerFunction::new(move |req: ServerRequest| {
        let file = file.clone();
        let headers = headers.clone();
        async move {
            let allow = [HttpMethod::GET, HttpMethod::HEAD, HttpMethod::OPTIONS];
            let m = req.method().clone();
            if m == HttpMethod::OPTIONS {
                return Ok::<_, HandlerError>(ServerResponse::ok().allow(&allow).build());
            }
            if m != HttpMethod::GET && m != HttpMethod::HEAD {
                return Ok(ServerResponse::status(HttpStatus::METHOD_NOT_ALLOWED)
                    .allow(&allow)
                    .build());
            }
            let bytes = tokio::fs::read(&*file).await?;
            let mt = media_type_for(&file);
            let modified = std::fs::metadata(&*file)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() * 1000);
            let mut b = ServerResponse::ok().content_type(&mt);
            if let Some(lm) = modified {
                b = b.last_modified(lm);
            }
            if let Some(h) = &headers {
                b = b.headers(|hs| h(&file, hs));
            }
            if m == HttpMethod::HEAD {
                return Ok(b.content_length(bytes.len() as u64).build());
            }
            Ok(b.body_bytes(bytes))
        }
    })
}

type ErrorPredicate = Arc<dyn Fn(&HandlerError) -> bool + Send + Sync>;
type ErrorResponder = Arc<dyn Fn(HandlerError, ServerRequest) -> ResponseFuture + Send + Sync>;

/// Spring: `RouterFunctions.Builder` (`RouterFunctionBuilder`).
#[derive(Default)]
pub struct RouterFunctionBuilder {
    routers: Vec<RouterFunction>,
    filters: Vec<HandlerFilterFunction>,
    error_handlers: Vec<HandlerFilterFunction>,
}

macro_rules! method_routes {
    ($($name:ident, $with:ident, $all:ident, $method:ident;)*) => {$(
        #[doc = concat!("Spring: `", stringify!($method), "(pattern, handler)`.")]
        pub fn $name(self, pattern: &str, handler: HandlerFunction) -> Self {
            self.route(RequestPredicates::$method(pattern), handler)
        }
        #[doc = concat!("Spring: `", stringify!($method), "(pattern, predicate, handler)`.")]
        pub fn $with(
            self,
            pattern: &str,
            predicate: RequestPredicate,
            handler: HandlerFunction,
        ) -> Self {
            self.route(RequestPredicates::$method(pattern).and(predicate), handler)
        }
        #[doc = concat!("Spring: `", stringify!($method), "(handler)` (any path).")]
        pub fn $all(self, handler: HandlerFunction) -> Self {
            self.route(RequestPredicates::method(HttpMethod::$method), handler)
        }
    )*};
}

impl RouterFunctionBuilder {
    method_routes! {
        get, get_with, get_any, GET;
        head, head_with, head_any, HEAD;
        post, post_with, post_any, POST;
        put, put_with, put_any, PUT;
        patch, patch_with, patch_any, PATCH;
        delete, delete_with, delete_any, DELETE;
        options, options_with, options_any, OPTIONS;
    }

    /// Spring: `route(predicate, handler)`.
    pub fn route(mut self, predicate: RequestPredicate, handler: HandlerFunction) -> Self {
        self.routers
            .push(RouterFunctions::route(predicate, handler));
        self
    }

    /// Spring: `add(routerFunction)`.
    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, router: RouterFunction) -> Self {
        self.routers.push(router);
        self
    }

    /// Spring: `resource(predicate, resource)`: a single file.
    pub fn resource(self, predicate: RequestPredicate, file: impl Into<PathBuf>) -> Self {
        let handler = resource_handler(file.into(), None);
        self.route(predicate, handler)
    }

    /// Spring: `resources(pattern, location)`.
    pub fn resources(mut self, pattern: &str, location: impl Into<PathBuf>) -> Self {
        self.routers
            .push(RouterFunctions::resources(pattern, location));
        self
    }

    /// Spring: `resources(pattern, location, headersConsumer)`.
    pub fn resources_with_headers(
        mut self,
        pattern: &str,
        location: impl Into<PathBuf>,
        headers: impl Fn(&Path, &mut HttpHeaders) + Send + Sync + 'static,
    ) -> Self {
        self.routers.push(RouterFunctions::resources_with(
            pattern,
            location,
            Some(Arc::new(headers)),
        ));
        self
    }

    /// Spring: `nest(predicate, builderConsumer)`.
    pub fn nest(
        self,
        predicate: RequestPredicate,
        f: impl FnOnce(RouterFunctionBuilder) -> RouterFunctionBuilder,
    ) -> Self {
        let nested = f(RouterFunctionBuilder::default()).build();
        self.add(RouterFunctions::nest(predicate, nested))
    }

    /// Spring: `nest(predicate, Supplier<RouterFunction>)`.
    pub fn nest_router(self, predicate: RequestPredicate, router: RouterFunction) -> Self {
        self.add(RouterFunctions::nest(predicate, router))
    }

    /// Spring: `path(pattern, builderConsumer)`.
    pub fn path(
        self,
        pattern: &str,
        f: impl FnOnce(RouterFunctionBuilder) -> RouterFunctionBuilder,
    ) -> Self {
        self.nest(RequestPredicates::path(pattern), f)
    }

    /// Spring: `path(pattern, Supplier<RouterFunction>)`.
    pub fn path_router(self, pattern: &str, router: RouterFunction) -> Self {
        self.nest_router(RequestPredicates::path(pattern), router)
    }

    /// Spring: `filter(filterFunction)`.
    pub fn filter(mut self, filter: HandlerFilterFunction) -> Self {
        self.filters.push(filter);
        self
    }

    /// Spring: `before(requestProcessor)`.
    pub fn before(
        self,
        f: impl Fn(ServerRequest) -> ServerRequest + Send + Sync + 'static,
    ) -> Self {
        self.filter(HandlerFilterFunction::of_request_processor(f))
    }

    /// Spring: `after(responseProcessor)`.
    pub fn after(
        self,
        f: impl Fn(&ServerRequest, ServerResponse) -> ServerResponse + Send + Sync + 'static,
    ) -> Self {
        self.filter(HandlerFilterFunction::of_response_processor(f))
    }

    /// Spring: `onError(Predicate<Throwable>, responseProvider)`. Handlers registered first are
    /// the innermost, so they get the error first (Spring inserts each at the front of the
    /// chain).
    pub fn on_error_matching<F, Fut>(
        mut self,
        predicate: impl Fn(&HandlerError) -> bool + Send + Sync + 'static,
        f: F,
    ) -> Self
    where
        F: Fn(HandlerError, ServerRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ServerResponse, HandlerError>> + Send + 'static,
    {
        let predicate: ErrorPredicate = Arc::new(predicate);
        let responder: ErrorResponder = Arc::new(move |e, r| Box::pin(f(e, r)));
        let filter = HandlerFilterFunction::new(move |req: ServerRequest, next: Next| {
            let predicate = predicate.clone();
            let responder = responder.clone();
            async move {
                match next.handle(req.clone()).await {
                    Err(e) if predicate(&e) => responder(e, req).await,
                    other => other,
                }
            }
        });
        self.error_handlers.insert(0, filter);
        self
    }

    /// Spring: `onError(Class<T>, responseProvider)`: errors with a cause of type `E`.
    pub fn on_error<E, F, Fut>(self, f: F) -> Self
    where
        E: std::error::Error + 'static,
        F: Fn(HandlerError, ServerRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ServerResponse, HandlerError>> + Send + 'static,
    {
        self.on_error_matching(|e| crate::error::find_cause::<E>(e).is_some(), f)
    }

    /// Spring: `onError(Exception.class, ..)`: any error.
    pub fn on_any_error<F, Fut>(self, f: F) -> Self
    where
        F: Fn(HandlerError, ServerRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ServerResponse, HandlerError>> + Send + 'static,
    {
        self.on_error_matching(|_| true, f)
    }

    /// Spring: `withAttribute(name, value)` on the last route.
    pub fn with_attribute(mut self, name: &str, value: &str) -> Self {
        let last = self
            .routers
            .pop()
            .expect("attributes can only be called after any other method (GET, path, etc.)");
        self.routers.push(last.with_attribute(name, value));
        self
    }

    /// Spring: `withAttributes(consumer)` on the last route.
    pub fn with_attributes(mut self, f: impl FnOnce(&mut RouteAttributes)) -> Self {
        let last = self
            .routers
            .pop()
            .expect("attributes can only be called after any other method (GET, path, etc.)");
        self.routers.push(last.with_attributes(f));
        self
    }

    /// Spring: `build()` (panics with Spring's message when no route was registered).
    pub fn build(self) -> RouterFunction {
        assert!(
            !self.routers.is_empty(),
            "No routes registered. Register a route with GET(), POST(), etc."
        );
        let routes = RouterFunction(Arc::new(Kind::Compose(self.routers)));
        let mut chain = self.filters;
        chain.extend(self.error_handlers);
        let Some(first) = chain.first().cloned() else {
            return routes;
        };
        let filter = chain[1..]
            .iter()
            .fold(first, |acc, f| acc.and_then(f.clone()));
        routes.filter(filter)
    }
}
