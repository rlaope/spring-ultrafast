# ultrafast-webflux design

Spring WebFlux (`spring-webflux` 7.0) on `tokio` + `hyper`. `Mono<T>` is a Rust
`Future<Output = Result<T, HandlerError>>`, `Flux<T>` is a `Stream<Item = T>`; an empty `Mono`
from a router is `None`.

## 1. Pipeline

```
hyper connection (server.rs)
  -> ServerHttpRequest (exchange.rs): method, target, headers, cookies, a body *stream* read on demand
  -> HttpHandler::handle (handler.rs)
       WebFilter chain (WebFilter beans / HandlerStrategies::web_filter; CorsWebFilter)
       -> to_web_handler: RouterFunction::route(ServerRequest)
             none: ResponseStatusException(404)
             CORS pre-flight that reached a handler: 403 (Spring's handlePreFlightRequest)
             else HandlerFunction::handle -> ServerResponse -> write_to(exchange)
       errors: WebExceptionHandlers in order, then the default: ResponseStatusException -> its
               status, anything else (also a panic) -> 500
  -> hyper response whose body is the written stream (StreamBody)
```

`ServerResponse::write_to` writes status, headers and cookies, answers `304`/`412` for
conditional `GET`/`HEAD` requests (`conditional.rs`, a port of
`DefaultServerWebExchange#checkNotModified`), then the body:

| Body | Written as |
|---|---|
| `body_value(T)` | the `ultrafast-web` codecs after content negotiation (`String` -> text) |
| `body_stream(Stream<T>)` | by negotiated type: `application/json` -> a JSON array, `application/x-ndjson` -> one JSON line per item, `text/event-stream` -> one `data:` event per item, `text/plain` (text items) -> concatenated |
| `sse(Stream<ServerSentEvent<T>>)` | `text/event-stream`, `ServerSentEventHttpMessageWriter` format (`id:`, `event:`, `retry:`, `:comment`, `data:`; multi-line data split into several `data:` lines) |
| `body_future(Future<T>)` | like `body_value` once the future completes |
| `body_bytes` / `body_bytes_stream` | raw |

## 2. Backpressure

There is no unbounded buffer between a producer and the socket. hyper polls the response
`StreamBody` only when the connection can take more bytes, and each poll pulls one item from
the handler's stream, so a client that stops reading stalls the producer after the socket
buffers fill (`tests/backpressure_tests.rs` checks that 100 000 queued items are not produced
for a client that read 16 KiB). Request bodies are a stream too: nothing is read until the
handler asks (`body_stream`, `body_to_flux`, `body_to_mono`). `WebClient` response bodies are
the `reqwest` byte stream, decoded item by item (`body_to_flux`, `body_to_sse`).

## 3. Functional endpoints (`predicate.rs`, `router.rs`)

Direct ports of `RequestPredicates`, `RouterFunctions` and `RouterFunctionBuilder`:

- Path predicates record `URI_TEMPLATE_VARIABLES_ATTRIBUTE` and `MATCHING_PATTERN_ATTRIBUTE`
  only when the whole predicate matches (Spring's `RequestModifyingPredicate`); `and` makes the
  left side's variables visible to the right side; `nest` matches a path prefix and routes the
  rest with a nested request whose context path grows, and combines patterns
  (`/{foo}` + `/bar` = `/{foo}/bar`).
- Method predicates use `Access-Control-Request-Method` for a CORS pre-flight; header
  predicates are always true for a pre-flight.
- The builder's `filter`/`before`/`after`/`on_error` wrap all routes; `on_error` handlers
  registered first see the error first (Spring inserts each at the front).
- `RouterVisitor` + `with_attribute(s)` mirror Spring's visitor and route attributes.

## 4. Annotated endpoints (`controller.rs`, `ultrafast-webflux-macros`)

`#[rest_controller]` (this crate's macro, not the MVC one) on a struct registers a component
with `provides(dyn ReactiveController)` and stereotype `reactive_controller`. On the impl block
it turns `#[get_mapping]`-style methods into `HandlerFunction`s:

- Parameters: `#[path_variable]`, `#[request_param]` (`default_value`, `required`),
  `#[request_header]`, `#[request_body]` (read with the codecs), `ServerRequest`,
  `ServerWebExchange`; conversion errors are `ServerWebInputException` (400).
- Return values: `async fn` and `-> impl Future<Output = T>` are awaited; `Result<T, E>`
  raises `E`; then `T` is picked by autoref specialisation: `IntoServerResponse`
  (`ServerResponse`, `ResponseEntity`, `()`, `HttpStatus`) > `Stream<Item = ServerSentEvent<U>>`
  > any other `Stream` (`Flux`) > a `serde` value. A returned stream must be `'static`
  (`+ use<>`).
- `#[response_status(CREATED)]` replaces a `200`; `produces` sets the default content type.

Routing order follows Spring: router-function beans (`RouterFunctionMapping`, order -1) first,
then all annotated handlers sorted by path specificity (`/items/events` before `/items/{id}`).

## 5. Container integration (`server.rs`)

- The crate's `InitializerRegistration` (order 110) adds the `reactiveWebServer` bean
  (`ReactiveWebServer`, a `SmartLifecycle` with phase `i32::MAX - 1024`) and a
  `BeanFactoryPostProcessor`:
  - no `RouterBean` and no `ReactiveController` in the bean graph: the reactive server
    definition is removed (CLI apps and MVC apps that merely link the crate through a
    workspace-unified cargo feature get no extra bean and open no port);
  - reactive endpoints present and no MVC controller: the `webServer` definition of
    `ultrafast-webmvc` is removed, so the two servers never both bind `server.port`.
    An app with both kinds of endpoints keeps both servers and must give them different
    ports (Spring Boot cannot run both stacks in one application either).
- Skip it with `spring.main.web-application-type=none` (or `servlet`) or
  `ultrafast.web.enabled=false`.
- Router beans: `#[bean] fn routes(&self) -> Arc<dyn RouterBean>` (`RouterFunction`
  implements `RouterBean`). `WebFilter` beans: `#[component(provides(dyn WebFilter))]`.
  `HttpMessageCodec` beans are added in front of the default codecs.
- Properties: `server.port` (8080, `0` = any free port), `server.address` (`0.0.0.0`),
  `server.shutdown.timeout-ms` (30000). On close the server stops accepting and lets
  in-flight exchanges finish (hyper graceful shutdown). The startup line goes to stderr.
- `BoundServer::start(handler, addr, timeout)` serves an `HttpHandler` without a container.

## 6. WebClient (`client.rs`)

`WebClient` (`create`, `builder`, `mutate`, `get()/post()/..`, `uri`, `header`, `cookie`,
`accept`, `content_type`, `body_value`), `retrieve()` (`body_to_mono`, `body_to_flux`,
`body_to_sse`, `to_entity`, `to_bodiless_entity`, `on_status`, `on_raw_status`; `4xx`/`5xx`
-> `WebClientResponseException`) and `exchange_to_mono`. `ExchangeFilterFunction`
(`and_then`, `apply`, `of_request_processor`, `of_response_processor`) and
`ExchangeFilterFunctions` (`basic_authentication`, `status_error`, `limit_response_size`).

## 7. Known differences

- Route attributes are `String` values (Spring: `Object`).
- `ParameterizedTypeReference` is not needed (Rust generics keep the type); those Spring tests
  are recorded as not-applicable.
- No `DispatcherHandler` with `HandlerAdapter`s, view rendering (`RenderingResponse`), API
  versioning (`RequestPredicates.version`), WebSocket upgrade (T11) or HTTP/2 (http1 only).
- The default error response has an empty body (Spring Boot adds a JSON error body via
  `ErrorWebExceptionHandler`; plug a `WebExceptionHandler` into `HandlerStrategies` for that).
