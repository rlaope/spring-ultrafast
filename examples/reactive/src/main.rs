//! reactive: the WebFlux side of spring-ultrafast.
//!
//! - `QuoteController` (`#[rest_controller]`): `Future` handlers (Spring: `Mono<T>`), a
//!   `Stream` of quotes (Spring: `Flux<T>`, written as a JSON array, NDJSON or SSE depending on
//!   `Accept`), a server-sent event ticker and a `POST` that reads the body.
//! - `routes()` (a `RouterBean`): functional endpoints built with
//!   `RouterFunctions::builder()` (Spring: `RouterFunctions.route().GET(..)`), with a filter.
//! - `TimingFilter` (`WebFilter`): adds `X-Response-Time-Started` to every response.
//!
//! Run: `cargo run -p reactive` (port from `server.port`, default 8080, also
//! `--server.port=18082` or `SERVER_PORT=18082`), then:
//!
//! ```text
//! curl -N localhost:8080/quotes/ticker?count=5      # server-sent events, one per 200 ms
//! curl -H 'Accept: application/x-ndjson' localhost:8080/quotes   # streaming JSON lines
//! curl localhost:8080/fn/hello/World
//! ```

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use ultrafast::application;
use ultrafast::web::HttpStatus;
use ultrafast_webflux::{
    HandlerFilterFunction, HandlerFunction, ResponseStatusException, RouterBean, RouterFunction,
    RouterFunctions, ServerRequest, ServerResponse, ServerSentEvent, ServerWebExchange, VoidFuture,
    WebFilter, WebFilterChain, rest_controller,
};

/// A stock quote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    /// Ticker symbol.
    pub symbol: String,
    /// Price in cents.
    pub price: u64,
}

/// In-memory quote source (Spring: a `@Service`).
#[ultrafast::service]
pub struct QuoteService {
    version: AtomicU64,
}

impl QuoteService {
    fn all(&self) -> Vec<Quote> {
        let v = self.version.load(Ordering::SeqCst);
        ["ACME", "GLOBEX", "INITECH"]
            .iter()
            .enumerate()
            .map(|(i, s)| Quote {
                symbol: s.to_string(),
                price: 10_000 + i as u64 * 1_500 + v,
            })
            .collect()
    }

    fn bump(&self) -> u64 {
        self.version.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// Spring: a `@RestController` with `Mono` / `Flux` handler methods.
#[rest_controller]
#[request_mapping("/quotes")]
pub struct QuoteController {
    quotes: Arc<QuoteService>,
}

#[rest_controller]
impl QuoteController {
    /// `Flux<Quote>`: a JSON array by default, NDJSON for `Accept: application/x-ndjson`,
    /// SSE for `Accept: text/event-stream`. Each quote is written as soon as it is produced.
    #[get_mapping]
    fn all(&self) -> impl Stream<Item = Quote> + Send + use<> {
        stream::iter(self.quotes.all()).then(|q| async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            q
        })
    }

    /// `Mono<Quote>` with a `404` for an unknown symbol.
    #[get_mapping("/{symbol}")]
    async fn one(&self, #[path_variable] symbol: String) -> Result<Quote, ResponseStatusException> {
        self.quotes
            .all()
            .into_iter()
            .find(|q| q.symbol.eq_ignore_ascii_case(&symbol))
            .ok_or_else(|| {
                ResponseStatusException::new(HttpStatus::NOT_FOUND, Some("unknown symbol"))
            })
    }

    /// `Flux<ServerSentEvent<Quote>>`: `count` events, one every `interval-ms`.
    #[get_mapping(path = "/ticker", produces = "text/event-stream")]
    fn ticker(
        &self,
        #[request_param(default_value = "3")] count: u32,
        #[request_param(name = "interval-ms", default_value = "200")] interval_ms: u64,
    ) -> impl Stream<Item = ServerSentEvent<Quote>> + Send + use<> {
        let quotes = self.quotes.clone();
        stream::iter(0..count).then(move |i| {
            let quotes = quotes.clone();
            async move {
                if i > 0 {
                    tokio::time::sleep(Duration::from_millis(interval_ms)).await;
                }
                let version = quotes.bump();
                let q = quotes.all().into_iter().next().expect("one quote");
                ServerSentEvent::builder_data(q)
                    .id(version.to_string())
                    .event("quote")
                    .build()
            }
        })
    }

    /// `Mono<Quote>` from a `@RequestBody`, `201 Created`.
    #[post_mapping]
    #[response_status(CREATED)]
    async fn create(&self, #[request_body] quote: Quote) -> Quote {
        quote
    }
}

/// Spring: `@Configuration` with a `RouterFunction<ServerResponse>` `@Bean`.
#[ultrafast::configuration]
pub struct RoutesConfig;

#[ultrafast::configuration]
impl RoutesConfig {
    #[bean]
    fn routes(&self) -> Arc<dyn RouterBean> {
        let router: RouterFunction = RouterFunctions::builder()
            .path("/fn", |b| {
                b.get(
                    "/hello/{name}",
                    HandlerFunction::sync(|req: ServerRequest| {
                        let name = req.path_variable("name")?;
                        Ok(ServerResponse::ok().body_value(format!("Hello, {name}!")))
                    }),
                )
                .get(
                    "/numbers",
                    HandlerFunction::sync(|req: ServerRequest| {
                        let n: u32 = req
                            .query_param("n")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(5);
                        Ok(ServerResponse::ok().body_stream(stream::iter(1..=n)))
                    }),
                )
                .post(
                    "/echo",
                    HandlerFunction::new(|req: ServerRequest| async move {
                        let body = req.body_to_string().await?;
                        Ok::<_, ultrafast_webflux::HandlerError>(
                            ServerResponse::ok().body_value(body.to_uppercase()),
                        )
                    }),
                )
            })
            .filter(HandlerFilterFunction::new(
                |req, next: HandlerFunction| async move {
                    let res = next.handle(req).await?;
                    Ok(res.with_header("X-Router", "functional"))
                },
            ))
            .build();
        Arc::new(router)
    }
}

/// Spring: a `WebFilter` bean.
#[ultrafast::component(provides(dyn WebFilter))]
pub struct TimingFilter;

impl WebFilter for TimingFilter {
    fn filter(&self, exchange: ServerWebExchange, chain: WebFilterChain) -> VoidFuture {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        exchange
            .response()
            .with_headers(|h| h.set("X-Response-Time-Started", started.to_string()));
        chain.filter(exchange)
    }
}

/// Spring Boot: `ReactiveApplication`.
#[application]
pub struct ReactiveApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<ReactiveApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
