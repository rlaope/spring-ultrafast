//! Replaces Spring Framework's `spring-webflux` module.
//!
//! The reactive web stack on `tokio` and `hyper`:
//!
//! - Functional endpoints: [`RouterFunctions`] (`route`, `nest`, the
//!   `RouterFunctions::builder().get(..)` builder), [`RequestPredicates`], [`HandlerFunction`],
//!   [`HandlerFilterFunction`], [`ServerRequest`] and [`ServerResponse`].
//! - Annotated endpoints: `#[rest_controller]` impl blocks whose `#[get_mapping]` methods return
//!   a `Future` (Spring: `Mono<T>`) or a `Stream` (Spring: `Flux<T>`; server-sent events via
//!   `Stream<Item = ServerSentEvent<T>>`), see `ultrafast-webflux-macros`.
//! - [`WebFilter`] chains, [`CorsWebFilter`], [`HttpHandler`] (`toHttpHandler`).
//! - Streaming bodies with backpressure: a response stream is polled only when the connection
//!   can take more bytes, and request bodies are read on demand.
//! - [`WebClient`]: a non-blocking client over `reqwest` with streaming bodies.
//! - Container integration: a `reactiveWebServer` bean is created when the context holds a
//!   router bean or a reactive controller (see `DESIGN.md`).

pub mod client;
pub mod conditional;
pub mod controller;
pub mod error;
pub mod etag;
pub mod exchange;
pub mod handler;
pub mod predicate;
pub mod request;
pub mod response;
pub mod router;
pub mod server;
pub mod sse;

pub use client::{
    ClientRequest, ClientResponse, ExchangeFilterFunction, ExchangeFilterFunctions,
    ExchangeFunction, WebClient, WebClientResponseException,
};
pub use controller::{FromServerRequest, IntoServerResponse, ReactiveController, RouterBean};
pub use error::{HandlerError, IllegalArgument, ResponseStatusException, ResponseStatusKind};
pub use etag::ETag;
pub use exchange::{
    Attributes, BodyStream, MockServerHttpRequest, ServerHttpRequest, ServerHttpResponse,
    ServerWebExchange, body_of, collect_body,
};
pub use handler::{
    CorsWebFilter, HandlerStrategies, HttpHandler, VoidFuture, WebFilter, WebFilterChain,
    to_http_handler, to_http_handler_with, web_filter,
};
pub use predicate::{RequestPredicate, RequestPredicates};
pub use request::{
    MATCHING_PATTERN_ATTRIBUTE, Part, ServerRequest, URI_TEMPLATE_VARIABLES_ATTRIBUTE,
};
pub use response::{
    BodyBuilder, Context, ResponseCookie, ServerResponse, application_ndjson, text_event_stream,
};
pub use router::{
    HandlerFilterFunction, HandlerFunction, RouterFunction, RouterFunctionBuilder, RouterFunctions,
    RouterVisitor,
};
pub use server::{BoundServer, ReactiveWebServer};
pub use sse::ServerSentEvent;

pub use ultrafast_web as web;

/// Support items for `ultrafast-webflux-macros` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use crate::controller::{
        ReplyProbe, ReplyViaInto, ReplyViaSerialize, ReplyViaSse, ReplyViaStream,
    };
    pub use std::boxed::Box;
    pub use std::sync::Arc;
    pub use ultrafast_context;
    pub use ultrafast_macros::component;
}

pub use ultrafast_webflux_macros::{
    delete_mapping, get_mapping, patch_mapping, post_mapping, put_mapping, request_mapping,
    response_status, rest_controller,
};
