//! The server-side handler chain. Spring: `WebHandler`, `WebFilter` + `WebFilterChain`,
//! `WebExceptionHandler`, `HttpHandler` (`WebHttpHandlerBuilder`), `HandlerStrategies`,
//! `RouterFunctions.toHttpHandler` and `CorsWebFilter`.

use std::future::Future;
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use ultrafast_web::{CorsConfiguration, HttpHeaders, HttpMessageCodecs, HttpMethod, HttpStatus};

use crate::error::{HandlerError, ResponseStatusException};
use crate::exchange::{
    ServerHttpRequest, ServerHttpResponse, ServerWebExchange, is_cors_request,
    is_pre_flight_request,
};
use crate::request::ServerRequest;
use crate::response::{Context, ServerResponse};
use crate::router::RouterFunction;

/// The future of a handler step. Spring: `Mono<Void>`.
pub type VoidFuture = BoxFuture<'static, Result<(), HandlerError>>;

/// The end of the filter chain. Spring: `WebHandler`.
pub type WebHandler = Arc<dyn Fn(ServerWebExchange) -> VoidFuture + Send + Sync>;

/// One filter. Spring: `WebFilter#filter(exchange, chain)`.
pub trait WebFilter: Send + Sync {
    /// Handles the exchange; call `chain.filter(exchange)` to continue.
    fn filter(&self, exchange: ServerWebExchange, chain: WebFilterChain) -> VoidFuture;
}

/// A filter from a closure.
pub struct FnWebFilter<F>(pub F);

impl<F, Fut> WebFilter for FnWebFilter<F>
where
    F: Fn(ServerWebExchange, WebFilterChain) -> Fut + Send + Sync,
    Fut: Future<Output = Result<(), HandlerError>> + Send + 'static,
{
    fn filter(&self, exchange: ServerWebExchange, chain: WebFilterChain) -> VoidFuture {
        Box::pin((self.0)(exchange, chain))
    }
}

/// Wraps a closure as a filter. Spring: a `WebFilter` lambda.
pub fn web_filter<F, Fut>(f: F) -> Arc<dyn WebFilter>
where
    F: Fn(ServerWebExchange, WebFilterChain) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), HandlerError>> + Send + 'static,
{
    Arc::new(FnWebFilter(f))
}

/// The rest of the chain. Spring: `DefaultWebFilterChain`.
#[derive(Clone)]
pub struct WebFilterChain {
    filters: Arc<[Arc<dyn WebFilter>]>,
    index: usize,
    handler: WebHandler,
}

impl WebFilterChain {
    /// A chain of `filters` in front of `handler`.
    pub fn new(filters: Vec<Arc<dyn WebFilter>>, handler: WebHandler) -> Self {
        WebFilterChain {
            filters: filters.into(),
            index: 0,
            handler,
        }
    }
    /// Spring: `WebFilterChain#filter(exchange)`.
    pub fn filter(&self, exchange: ServerWebExchange) -> VoidFuture {
        match self.filters.get(self.index) {
            Some(f) => {
                let next = WebFilterChain {
                    filters: self.filters.clone(),
                    index: self.index + 1,
                    handler: self.handler.clone(),
                };
                f.filter(exchange, next)
            }
            None => (self.handler)(exchange),
        }
    }
}

/// Spring: `WebExceptionHandler`: writes a response for an error or passes it on (`Err`).
pub type WebExceptionHandler =
    Arc<dyn Fn(ServerWebExchange, HandlerError) -> VoidFuture + Send + Sync>;

/// What `toHttpHandler` needs besides the routes. Spring: `HandlerStrategies`.
#[derive(Clone)]
pub struct HandlerStrategies {
    codecs: Arc<HttpMessageCodecs>,
    web_filters: Vec<Arc<dyn WebFilter>>,
    exception_handlers: Vec<WebExceptionHandler>,
}

impl Default for HandlerStrategies {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl HandlerStrategies {
    /// Spring: `HandlerStrategies.withDefaults()`.
    pub fn with_defaults() -> Self {
        Self::builder().build()
    }
    /// Spring: `HandlerStrategies.builder()` (default codecs).
    pub fn builder() -> HandlerStrategiesBuilder {
        HandlerStrategiesBuilder(HandlerStrategies {
            codecs: Arc::new(HttpMessageCodecs::with_defaults()),
            web_filters: Vec::new(),
            exception_handlers: Vec::new(),
        })
    }
    /// Spring: `HandlerStrategies.empty()`.
    pub fn empty() -> HandlerStrategiesBuilder {
        HandlerStrategiesBuilder(HandlerStrategies {
            codecs: Arc::new(HttpMessageCodecs::empty()),
            web_filters: Vec::new(),
            exception_handlers: Vec::new(),
        })
    }
    /// Spring: `messageReaders()` / `messageWriters()`.
    pub fn codecs(&self) -> &Arc<HttpMessageCodecs> {
        &self.codecs
    }
    /// Spring: `webFilters()`.
    pub fn web_filters(&self) -> &[Arc<dyn WebFilter>] {
        &self.web_filters
    }
}

/// Spring: `HandlerStrategies.Builder`.
pub struct HandlerStrategiesBuilder(HandlerStrategies);

impl HandlerStrategiesBuilder {
    /// Spring: `codecs(..)`.
    pub fn codecs(mut self, codecs: HttpMessageCodecs) -> Self {
        self.0.codecs = Arc::new(codecs);
        self
    }
    /// Spring: `webFilter(filter)`.
    pub fn web_filter(mut self, filter: Arc<dyn WebFilter>) -> Self {
        self.0.web_filters.push(filter);
        self
    }
    /// Spring: `exceptionHandler(handler)`.
    pub fn exception_handler<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(ServerWebExchange, HandlerError) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), HandlerError>> + Send + 'static,
    {
        self.0
            .exception_handlers
            .push(Arc::new(move |ex, e| Box::pin(f(ex, e))));
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> HandlerStrategies {
        self.0
    }
}

/// The application's request handler: filters, routing, exception handling. Spring:
/// `HttpHandler` as built by `WebHttpHandlerBuilder`.
#[derive(Clone)]
pub struct HttpHandler {
    chain: WebFilterChain,
    exception_handlers: Arc<[WebExceptionHandler]>,
}

impl HttpHandler {
    /// A handler from a filter chain and exception handlers.
    pub fn new(
        filters: Vec<Arc<dyn WebFilter>>,
        handler: WebHandler,
        exception_handlers: Vec<WebExceptionHandler>,
    ) -> Self {
        HttpHandler {
            chain: WebFilterChain::new(filters, handler),
            exception_handlers: exception_handlers.into(),
        }
    }

    /// Spring: `HttpHandler#handle(request, response)`: runs the exchange; errors go through the
    /// exception handlers, then the default handling (`ResponseStatusException`: its status,
    /// anything else, including a panic: `500`).
    pub async fn handle(&self, request: ServerHttpRequest, response: ServerHttpResponse) {
        let exchange = ServerWebExchange::new(request, response);
        self.handle_exchange(exchange).await;
    }

    /// [`HttpHandler::handle`] for an existing exchange.
    pub async fn handle_exchange(&self, exchange: ServerWebExchange) {
        let fut = self.chain.filter(exchange.clone());
        let result = match std::panic::AssertUnwindSafe(fut).catch_unwind().await {
            Ok(r) => r,
            Err(p) => match p.downcast::<ResponseStatusException>() {
                // Spring: a `ResponseStatusException` thrown (not returned) keeps its status.
                Ok(rse) => Err(rse as HandlerError),
                Err(p) => {
                    let msg = p
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "handler panicked".to_string());
                    Err(msg.into())
                }
            },
        };
        let Err(mut err) = result else {
            if !exchange.response().is_committed() {
                exchange.response().set_complete();
            }
            return;
        };
        for h in self.exception_handlers.iter() {
            match h(exchange.clone(), err).await {
                Ok(()) => return,
                Err(e) => err = e,
            }
        }
        default_error_response(&exchange, &err);
    }
}

/// Spring: `HttpWebHandlerAdapter#handleUnresolvedError` + `ResponseStatusExceptionHandler`.
pub fn default_error_response(exchange: &ServerWebExchange, err: &HandlerError) {
    let res = exchange.response();
    let status = match crate::error::find_cause::<ResponseStatusException>(err) {
        Some(rse) => rse.status_code(),
        None => HttpStatus::INTERNAL_SERVER_ERROR.into(),
    };
    res.reset();
    res.set_status_code(status);
    if status == HttpStatus::INTERNAL_SERVER_ERROR {
        eprintln!(
            "ultrafast-webflux: {} {}: {err}",
            exchange.request().method(),
            exchange.request().path()
        );
    }
    res.set_complete();
}

/// Spring: `RouterFunctions.toWebHandler(routerFunction, strategies)`: route, answer a CORS
/// pre-flight that reached a handler with `403`, else run the handler and write its response.
pub fn to_web_handler(router: RouterFunction, strategies: &HandlerStrategies) -> WebHandler {
    let codecs = strategies.codecs.clone();
    Arc::new(move |exchange: ServerWebExchange| {
        let router = router.clone();
        let codecs = codecs.clone();
        Box::pin(async move {
            let request = ServerRequest::new(exchange.clone(), codecs.clone());
            let handler = router
                .route(&request)
                .ok_or_else(|| ResponseStatusException::new(HttpStatus::NOT_FOUND, None))?;
            let response = if is_pre_flight_request(exchange.request()) {
                ServerResponse::status(HttpStatus::FORBIDDEN).build()
            } else {
                handler.handle(request).await?
            };
            response.write_to(&exchange, &Context::new(codecs)).await
        })
    })
}

/// Spring: `RouterFunctions.toHttpHandler(routerFunction)`.
pub fn to_http_handler(router: RouterFunction) -> HttpHandler {
    to_http_handler_with(router, HandlerStrategies::with_defaults())
}

/// Spring: `RouterFunctions.toHttpHandler(routerFunction, strategies)`.
pub fn to_http_handler_with(router: RouterFunction, strategies: HandlerStrategies) -> HttpHandler {
    let handler = to_web_handler(router, &strategies);
    HttpHandler::new(
        strategies.web_filters.clone(),
        handler,
        strategies.exception_handlers.clone(),
    )
}

/// Looks up the CORS configuration for an exchange. Spring: `CorsConfigurationSource`.
pub type CorsConfigurationSource =
    Arc<dyn Fn(&ServerWebExchange) -> Option<CorsConfiguration> + Send + Sync>;

/// Spring: `CorsWebFilter` with `DefaultCorsProcessor`: adds the CORS headers, rejects a
/// disallowed request with `403`, and ends a valid pre-flight request (no further handling).
pub struct CorsWebFilter {
    source: CorsConfigurationSource,
}

impl CorsWebFilter {
    /// A filter with a configuration source.
    pub fn new(
        source: impl Fn(&ServerWebExchange) -> Option<CorsConfiguration> + Send + Sync + 'static,
    ) -> Self {
        CorsWebFilter {
            source: Arc::new(source),
        }
    }

    /// Spring: `DefaultCorsProcessor#process`: `false` when the request was rejected.
    pub fn process(
        &self,
        config: Option<&CorsConfiguration>,
        exchange: &ServerWebExchange,
    ) -> bool {
        let Some(config) = config else {
            return true;
        };
        let req = exchange.request();
        let res = exchange.response();
        res.with_headers(|h| {
            let vary = h.get(HttpHeaders::VARY).cloned().unwrap_or_default();
            for v in [
                "Origin",
                "Access-Control-Request-Method",
                "Access-Control-Request-Headers",
            ] {
                if !vary.iter().any(|x| x == v) {
                    h.add(HttpHeaders::VARY, v);
                }
            }
        });
        if !is_cors_request(req) {
            return true;
        }
        if res
            .headers()
            .get_first(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_some()
        {
            return true;
        }
        let pre_flight = is_pre_flight_request(req);
        let origin = req.headers().get_first(HttpHeaders::ORIGIN);
        let allow_origin = match config.check_origin(origin) {
            Ok(Some(o)) => o,
            _ => {
                res.set_status_code(HttpStatus::FORBIDDEN);
                return false;
            }
        };
        let method = if pre_flight {
            req.headers()
                .get_first(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)
                .map(HttpMethod::value_of)
        } else {
            Some(req.method().clone())
        };
        let Some(allow_methods) = config.check_http_method(method.as_ref()) else {
            res.set_status_code(HttpStatus::FORBIDDEN);
            return false;
        };
        let requested: Vec<String> = if pre_flight {
            req.headers()
                .get(HttpHeaders::ACCESS_CONTROL_REQUEST_HEADERS)
                .into_iter()
                .flatten()
                .flat_map(|v| v.split(','))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            req.headers().iter().map(|(k, _)| k.to_string()).collect()
        };
        let refs: Vec<&str> = requested.iter().map(String::as_str).collect();
        let allow_headers = config.check_headers(Some(&refs));
        if pre_flight && allow_headers.is_none() {
            res.set_status_code(HttpStatus::FORBIDDEN);
            return false;
        }
        res.with_headers(|h| {
            h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_ORIGIN, allow_origin);
            if pre_flight {
                let m: Vec<String> = allow_methods.iter().map(|m| m.to_string()).collect();
                h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_METHODS, m.join(","));
                if let Some(ah) = allow_headers.as_ref().filter(|a| !a.is_empty()) {
                    h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_HEADERS, ah.join(","));
                }
                if let Some(max) = config.get_max_age() {
                    h.set(HttpHeaders::ACCESS_CONTROL_MAX_AGE, max.to_string());
                }
            }
            if let Some(exposed) = config.get_exposed_headers().filter(|e| !e.is_empty()) {
                h.set(
                    HttpHeaders::ACCESS_CONTROL_EXPOSE_HEADERS,
                    exposed.join(","),
                );
            }
            if config.get_allow_credentials() == Some(true) {
                h.set(HttpHeaders::ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
            }
        });
        true
    }
}

impl WebFilter for CorsWebFilter {
    fn filter(&self, exchange: ServerWebExchange, chain: WebFilterChain) -> VoidFuture {
        let config = (self.source)(&exchange);
        let valid = self.process(config.as_ref(), &exchange);
        if !valid || is_pre_flight_request(exchange.request()) {
            if !exchange.response().is_committed() {
                exchange.response().set_complete();
            }
            return Box::pin(async { Ok(()) });
        }
        chain.filter(exchange)
    }
}
