//! Functional responses. Spring: `ServerResponse`, `ServerResponse.BodyBuilder`
//! (`DefaultServerResponseBuilder`), `EntityResponse`, `ResponseCookie` and the
//! `BodyInserters` that write values, streams and server-sent events.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, Stream, StreamExt};
use serde::Serialize;
use ultrafast_web::codec::BodyKind;
use ultrafast_web::{
    CacheControl, HttpHeaders, HttpMessageCodecs, HttpMethod, HttpStatus, HttpStatusCode,
    MediaType, Negotiated, negotiate,
};

use crate::error::{HandlerError, ResponseStatusException};
use crate::exchange::{BodyStream, ServerWebExchange};
use crate::sse::{ServerSentEvent, append_field_value, text_of};

/// A `Set-Cookie` value. Spring: `org.springframework.http.ResponseCookie`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseCookie {
    name: String,
    value: String,
    max_age: Option<i64>,
    domain: Option<String>,
    path: Option<String>,
    secure: bool,
    http_only: bool,
    same_site: Option<String>,
}

impl ResponseCookie {
    /// Spring: `ResponseCookie.from(name, value)`.
    pub fn from(name: &str, value: &str) -> ResponseCookieBuilder {
        ResponseCookieBuilder(ResponseCookie {
            name: name.to_string(),
            value: value.to_string(),
            max_age: None,
            domain: None,
            path: None,
            secure: false,
            http_only: false,
            same_site: None,
        })
    }
    /// Spring: `getName`.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Spring: `getValue`.
    pub fn value(&self) -> &str {
        &self.value
    }
    /// Spring: `getMaxAge().getSeconds()` (`-1` when not set).
    pub fn max_age_seconds(&self) -> i64 {
        self.max_age.unwrap_or(-1)
    }
    /// Spring: `getDomain`.
    pub fn domain(&self) -> Option<&str> {
        self.domain.as_deref()
    }
    /// Spring: `getPath`.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }
    /// Spring: `isSecure`.
    pub fn is_secure(&self) -> bool {
        self.secure
    }
    /// Spring: `isHttpOnly`.
    pub fn is_http_only(&self) -> bool {
        self.http_only
    }
    /// Spring: `getSameSite`.
    pub fn same_site(&self) -> Option<&str> {
        self.same_site.as_deref()
    }

    /// Parses one `Set-Cookie` header value. Spring: the client connectors' cookie parsing.
    pub fn parse(header: &str) -> Option<ResponseCookie> {
        let mut parts = header.split(';');
        let (name, value) = parts.next()?.split_once('=')?;
        let mut b = ResponseCookie::from(name.trim(), value.trim().trim_matches('"'));
        for attr in parts {
            let attr = attr.trim();
            if attr.is_empty() {
                continue;
            }
            let (k, v) = match attr.split_once('=') {
                Some((k, v)) => (k.trim(), Some(v.trim())),
                None => (attr, None),
            };
            match k.to_ascii_lowercase().as_str() {
                "max-age" => b = b.max_age(v.and_then(|v| v.parse().ok()).unwrap_or(-1)),
                "domain" => b = b.domain(v.unwrap_or_default()),
                "path" => b = b.path(v.unwrap_or_default()),
                "secure" => b = b.secure(true),
                "httponly" => b = b.http_only(true),
                "samesite" => b = b.same_site(v.unwrap_or_default()),
                _ => {}
            }
        }
        Some(b.build())
    }
}

impl std::fmt::Display for ResponseCookie {
    /// The `Set-Cookie` header value (Spring: `ResponseCookie#toString`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}={}", self.name, self.value)?;
        if let Some(p) = &self.path {
            write!(f, "; Path={p}")?;
        }
        if let Some(d) = &self.domain {
            write!(f, "; Domain={d}")?;
        }
        if let Some(m) = self.max_age {
            write!(f, "; Max-Age={m}")?;
            if m >= 0 {
                let t = std::time::SystemTime::now() + Duration::from_secs(m as u64);
                write!(f, "; Expires={}", httpdate::fmt_http_date(t))?;
            }
        }
        if self.secure {
            write!(f, "; Secure")?;
        }
        if self.http_only {
            write!(f, "; HttpOnly")?;
        }
        if let Some(s) = &self.same_site {
            write!(f, "; SameSite={s}")?;
        }
        Ok(())
    }
}

/// Spring: `ResponseCookie.ResponseCookieBuilder`.
pub struct ResponseCookieBuilder(ResponseCookie);

impl ResponseCookieBuilder {
    /// Spring: `maxAge(seconds)`.
    pub fn max_age(mut self, seconds: i64) -> Self {
        self.0.max_age = Some(seconds);
        self
    }
    /// Spring: `domain`.
    pub fn domain(mut self, d: &str) -> Self {
        self.0.domain = Some(d.to_string());
        self
    }
    /// Spring: `path`.
    pub fn path(mut self, p: &str) -> Self {
        self.0.path = Some(p.to_string());
        self
    }
    /// Spring: `secure`.
    pub fn secure(mut self, s: bool) -> Self {
        self.0.secure = s;
        self
    }
    /// Spring: `httpOnly`.
    pub fn http_only(mut self, h: bool) -> Self {
        self.0.http_only = h;
        self
    }
    /// Spring: `sameSite`.
    pub fn same_site(mut self, s: &str) -> Self {
        self.0.same_site = Some(s.to_string());
        self
    }
    /// Spring: `build`.
    pub fn build(self) -> ResponseCookie {
        self.0
    }
}

/// A type-erased value written through the codecs.
pub type BodyValue = Arc<dyn erased_serde::Serialize + Send + Sync>;
/// A stream of type-erased values (one element per `Flux` item).
pub type ValueStream = BoxStream<'static, Result<BodyValue, HandlerError>>;

/// What the response context offers to `writeTo`. Spring: `ServerResponse.Context`
/// (message writers).
#[derive(Clone, Default)]
pub struct Context {
    /// The codecs used to write values.
    pub codecs: Arc<HttpMessageCodecs>,
}

impl Context {
    /// A context with the default codecs.
    pub fn new(codecs: Arc<HttpMessageCodecs>) -> Self {
        Context { codecs }
    }
}

/// A future taken once by a body writer.
type OnceFuture<T> = Arc<Mutex<Option<BoxFuture<'static, Result<T, HandlerError>>>>>;

/// A custom body writer. Spring: a `ServerResponse` with its own `writeTo`.
pub type BodyWriter = Arc<
    dyn Fn(ServerWebExchange, Context) -> BoxFuture<'static, Result<(), HandlerError>>
        + Send
        + Sync,
>;

enum Body {
    Empty,
    Value { value: BodyValue, kind: BodyKind },
    Values { items: ValueStream, kind: BodyKind },
    Events(BoxStream<'static, Result<Bytes, HandlerError>>),
    Raw(BodyStream),
    Writer(BodyWriter),
}

/// A functional response: status, headers, cookies and a body. Spring: `ServerResponse`.
///
/// Stream bodies are single-use: the first `write_to` takes them.
pub struct ServerResponse {
    status: HttpStatusCode,
    headers: HttpHeaders,
    cookies: Vec<ResponseCookie>,
    hints: HashMap<String, String>,
    body: Mutex<Option<Body>>,
    entity: Option<serde_json::Value>,
}

impl std::fmt::Debug for ServerResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerResponse")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .finish()
    }
}

impl ServerResponse {
    /// Spring: `ServerResponse.from(other)` (status, headers, cookies and hints; no body).
    pub fn from(other: &ServerResponse) -> BodyBuilder {
        BodyBuilder {
            status: other.status,
            headers: other.headers.clone(),
            cookies: other.cookies.clone(),
            hints: other.hints.clone(),
        }
    }
    /// Spring: `ServerResponse.status(status)`.
    pub fn status(status: impl Into<HttpStatusCode>) -> BodyBuilder {
        BodyBuilder {
            status: status.into(),
            headers: HttpHeaders::new(),
            cookies: Vec::new(),
            hints: HashMap::new(),
        }
    }
    /// Spring: `ServerResponse.ok()`.
    pub fn ok() -> BodyBuilder {
        Self::status(HttpStatus::OK)
    }
    /// Spring: `ServerResponse.created(location)`.
    pub fn created(location: &str) -> BodyBuilder {
        Self::status(HttpStatus::CREATED).location(location)
    }
    /// Spring: `ServerResponse.accepted()`.
    pub fn accepted() -> BodyBuilder {
        Self::status(HttpStatus::ACCEPTED)
    }
    /// Spring: `ServerResponse.noContent()`.
    pub fn no_content() -> BodyBuilder {
        Self::status(HttpStatus::NO_CONTENT)
    }
    /// Spring: `ServerResponse.seeOther(location)`.
    pub fn see_other(location: &str) -> BodyBuilder {
        Self::status(HttpStatus::SEE_OTHER).location(location)
    }
    /// Spring: `ServerResponse.temporaryRedirect(location)`.
    pub fn temporary_redirect(location: &str) -> BodyBuilder {
        Self::status(HttpStatus::TEMPORARY_REDIRECT).location(location)
    }
    /// Spring: `ServerResponse.permanentRedirect(location)`.
    pub fn permanent_redirect(location: &str) -> BodyBuilder {
        Self::status(HttpStatus::PERMANENT_REDIRECT).location(location)
    }
    /// Spring: `ServerResponse.badRequest()`.
    pub fn bad_request() -> BodyBuilder {
        Self::status(HttpStatus::BAD_REQUEST)
    }
    /// Spring: `ServerResponse.notFound()`.
    pub fn not_found() -> BodyBuilder {
        Self::status(HttpStatus::NOT_FOUND)
    }
    /// Spring: `ServerResponse.unprocessableEntity()`.
    pub fn unprocessable_entity() -> BodyBuilder {
        Self::status(HttpStatus::UNPROCESSABLE_ENTITY)
    }
    /// A response whose body is written by `writer`. Spring: implementing `ServerResponse`
    /// with a custom `writeTo`.
    pub fn with_writer(status: impl Into<HttpStatusCode>, writer: BodyWriter) -> ServerResponse {
        Self::status(status).finish(Body::Writer(writer), None)
    }

    /// Spring: `statusCode()`.
    pub fn status_code(&self) -> HttpStatusCode {
        self.status
    }
    /// The same response with another status.
    pub fn with_status(mut self, status: impl Into<HttpStatusCode>) -> ServerResponse {
        self.status = status.into();
        self
    }
    /// The same response with one more header value (Spring: `ServerResponse.from(res)
    /// .header(..)` keeping the body).
    pub fn with_header(mut self, name: &str, value: &str) -> ServerResponse {
        self.headers.add(name, value);
        self
    }
    /// The same response with a `Content-Type` header.
    pub fn with_content_type(mut self, mt: &MediaType) -> ServerResponse {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `headers()`.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Spring: `cookies()`.
    pub fn cookies(&self) -> &[ResponseCookie] {
        &self.cookies
    }
    /// The first cookie with this name. Spring: `cookies().getFirst(name)`.
    pub fn cookie(&self, name: &str) -> Option<&ResponseCookie> {
        self.cookies.iter().find(|c| c.name == name)
    }
    /// Spring: the builder's `hints`.
    pub fn hints(&self) -> &HashMap<String, String> {
        &self.hints
    }
    /// Spring: `EntityResponse#entity()` for a `bodyValue` response, as JSON.
    pub fn entity(&self) -> Option<&serde_json::Value> {
        self.entity.as_ref()
    }

    /// Spring: `ServerResponse#writeTo(exchange, context)`: writes status, headers and
    /// cookies, answers `304` for a matching conditional `GET`/`HEAD`, then the body.
    pub async fn write_to(
        &self,
        exchange: &ServerWebExchange,
        context: &Context,
    ) -> Result<(), HandlerError> {
        let res = exchange.response();
        res.set_status_code(self.status);
        if !self.headers.is_empty() {
            res.with_headers(|h| {
                for (k, vs) in self.headers.iter() {
                    h.put(k, vs.clone());
                }
            });
        }
        for c in &self.cookies {
            res.add_cookie(c.clone());
        }
        let method = exchange.request().method().clone();
        if matches!(method, HttpMethod::GET | HttpMethod::HEAD) {
            let last_modified = crate::exchange::parse_http_date(
                self.headers.get_first(HttpHeaders::LAST_MODIFIED),
            );
            let lm = if last_modified < 0 {
                crate::conditional::NO_LAST_MODIFIED
            } else {
                last_modified
            };
            if exchange.check_not_modified(self.headers.get_etag(), lm) {
                res.set_complete();
                return Ok(());
            }
        }
        let body = self
            .body
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or(Body::Empty);
        match body {
            Body::Empty => {
                res.set_complete();
                Ok(())
            }
            Body::Raw(s) => {
                res.write_with(s);
                Ok(())
            }
            Body::Writer(w) => w(exchange.clone(), context.clone()).await,
            Body::Value { value, kind } => write_value(exchange, context, value, kind),
            Body::Values { items, kind } => write_values(exchange, context, items, kind),
            Body::Events(events) => {
                set_content_type_if_absent(exchange, &text_event_stream());
                res.write_with(events);
                Ok(())
            }
        }
    }
}

/// `text/event-stream`.
pub fn text_event_stream() -> MediaType {
    MediaType::new("text", "event-stream").expect("valid media type")
}

/// `application/x-ndjson`.
pub fn application_ndjson() -> MediaType {
    MediaType::new("application", "x-ndjson").expect("valid media type")
}

fn set_content_type_if_absent(exchange: &ServerWebExchange, mt: &MediaType) {
    exchange.response().with_headers(|h| {
        if h.get_content_type().is_none() {
            h.set_content_type(mt);
        }
    });
}

fn acceptable(exchange: &ServerWebExchange) -> Result<Vec<MediaType>, HandlerError> {
    let accept = exchange.request().headers().get_accept().map_err(|e| {
        Box::new(ResponseStatusException::not_acceptable(&e.to_string())) as HandlerError
    })?;
    Ok(accept)
}

fn select(
    exchange: &ServerWebExchange,
    producible: &[MediaType],
) -> Result<MediaType, HandlerError> {
    if let Some(ct) = exchange.response().headers().get_content_type() {
        return Ok(ct);
    }
    match negotiate(&acceptable(exchange)?, producible) {
        Negotiated::Selected(m) => Ok(m),
        Negotiated::NotAcceptable(_) => Err(Box::new(ResponseStatusException::not_acceptable(
            "Could not find acceptable representation",
        ))),
    }
}

fn write_value(
    exchange: &ServerWebExchange,
    context: &Context,
    value: BodyValue,
    kind: BodyKind,
) -> Result<(), HandlerError> {
    let producible = context.codecs.producible_media_types(kind);
    let selected = select(exchange, &producible)?;
    let codec = context.codecs.writer(kind, &selected).ok_or_else(|| {
        Box::new(ResponseStatusException::not_acceptable(&format!(
            "No encoder for {selected}"
        ))) as HandlerError
    })?;
    let bytes = codec.write(value.as_ref(), &selected)?;
    let ct = codec.content_type_for(&selected);
    exchange.response().with_headers(|h| {
        if h.get_content_type().is_none() {
            h.set_content_type(&ct);
        }
        h.set_content_length(bytes.len() as u64);
    });
    exchange
        .response()
        .write_with(crate::exchange::body_of(bytes));
    Ok(())
}

/// How a stream of values is framed on the wire.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Framing {
    JsonArray,
    Ndjson,
    Sse,
    Text,
}

fn write_values(
    exchange: &ServerWebExchange,
    context: &Context,
    items: ValueStream,
    kind: BodyKind,
) -> Result<(), HandlerError> {
    let mut producible = vec![
        MediaType::application_json(),
        application_ndjson(),
        text_event_stream(),
    ];
    if kind == BodyKind::Text {
        producible.insert(0, MediaType::text_plain());
    }
    let selected = select(exchange, &producible)?;
    let framing = if selected.equals_type_and_subtype(&text_event_stream()) {
        Framing::Sse
    } else if selected.equals_type_and_subtype(&application_ndjson())
        || (selected.get_type() == "application" && selected.get_subtype() == "stream+json")
    {
        Framing::Ndjson
    } else if kind == BodyKind::Text && selected.get_type() == "text" {
        Framing::Text
    } else {
        Framing::JsonArray
    };
    let codecs = context.codecs.clone();
    let json = MediaType::application_json();
    let encode = move |v: &BodyValue| -> Result<Vec<u8>, HandlerError> {
        if kind == BodyKind::Text {
            if let Ok(serde_json::Value::String(s)) = serde_json::to_value(v.as_ref()) {
                return Ok(s.into_bytes());
            }
        }
        let codec = codecs
            .writer(BodyKind::Object, &json)
            .ok_or("no JSON encoder")?;
        Ok(codec.write(v.as_ref(), &json)?)
    };
    let ct = match framing {
        Framing::Text if selected.get_charset().is_none() => {
            MediaType::with_charset(selected.get_type(), selected.get_subtype(), "UTF-8")
                .unwrap_or(selected.clone())
        }
        _ => selected.clone(),
    };
    set_content_type_if_absent(exchange, &ct);
    let body: BodyStream = match framing {
        Framing::Text => items
            .map(move |r| r.and_then(|v| encode(&v).map(Bytes::from)))
            .boxed(),
        Framing::Ndjson => items
            .map(move |r| {
                r.and_then(|v| {
                    let mut b = encode(&v)?;
                    b.push(b'\n');
                    Ok(Bytes::from(b))
                })
            })
            .boxed(),
        Framing::Sse => items
            .map(move |r| {
                r.and_then(|v| {
                    let text = String::from_utf8_lossy(&encode(&v)?).into_owned();
                    let mut sb = String::from("data:");
                    append_field_value("data", &text, &mut sb);
                    sb.push_str("\n\n");
                    Ok(Bytes::from(sb))
                })
            })
            .boxed(),
        Framing::JsonArray => {
            let mut first = true;
            let open = stream::once(async { Ok(Bytes::from_static(b"[")) });
            let close = stream::once(async { Ok(Bytes::from_static(b"]")) });
            let elems = items.map(move |r| {
                r.and_then(|v| {
                    let mut b = Vec::new();
                    if !first {
                        b.push(b',');
                    }
                    first = false;
                    b.extend(encode(&v)?);
                    Ok(Bytes::from(b))
                })
            });
            open.chain(elems).chain(close).boxed()
        }
    };
    exchange.response().write_with(body);
    Ok(())
}

/// Spring: `ServerResponse.BodyBuilder` / `HeadersBuilder` (`DefaultServerResponseBuilder`).
#[derive(Clone)]
pub struct BodyBuilder {
    status: HttpStatusCode,
    headers: HttpHeaders,
    cookies: Vec<ResponseCookie>,
    hints: HashMap<String, String>,
}

impl BodyBuilder {
    /// Spring: `header(name, values...)` (adds).
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.add(name, value);
        self
    }
    /// Spring: `headers(Consumer<HttpHeaders>)`.
    pub fn headers(mut self, f: impl FnOnce(&mut HttpHeaders)) -> Self {
        f(&mut self.headers);
        self
    }
    /// Spring: `cookie(ResponseCookie)`.
    pub fn cookie(mut self, cookie: ResponseCookie) -> Self {
        self.cookies.push(cookie);
        self
    }
    /// Spring: `cookies(Consumer<MultiValueMap<String, ResponseCookie>>)`.
    pub fn cookies(mut self, f: impl FnOnce(&mut Vec<ResponseCookie>)) -> Self {
        f(&mut self.cookies);
        self
    }
    /// Spring: `allow(methods...)`.
    pub fn allow(mut self, methods: &[HttpMethod]) -> Self {
        self.headers.set_allow(methods);
        self
    }
    /// Spring: `eTag` (quoted when necessary).
    pub fn etag(mut self, tag: &str) -> Self {
        self.headers.set_etag(Some(tag));
        self
    }
    /// Spring: `lastModified` (epoch milliseconds).
    pub fn last_modified(mut self, epoch_millis: u64) -> Self {
        self.headers.set_last_modified(epoch_millis);
        self
    }
    /// Spring: `location`.
    pub fn location(mut self, location: &str) -> Self {
        self.headers.set_location(location);
        self
    }
    /// Spring: `cacheControl`.
    pub fn cache_control(mut self, cc: CacheControl) -> Self {
        if let Some(v) = cc.get_header_value() {
            self.headers.set_cache_control(&v);
        }
        self
    }
    /// Spring: `varyBy(headers...)`.
    pub fn vary_by(mut self, names: &[&str]) -> Self {
        for n in names {
            self.headers.add(HttpHeaders::VARY, *n);
        }
        self
    }
    /// Spring: `contentLength`.
    pub fn content_length(mut self, len: u64) -> Self {
        self.headers.set_content_length(len);
        self
    }
    /// Spring: `contentType`.
    pub fn content_type(mut self, mt: &MediaType) -> Self {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `hint(key, value)`.
    pub fn hint(mut self, key: &str, value: &str) -> Self {
        self.hints.insert(key.to_string(), value.to_string());
        self
    }

    fn finish(self, body: Body, entity: Option<serde_json::Value>) -> ServerResponse {
        ServerResponse {
            status: self.status,
            headers: self.headers,
            cookies: self.cookies,
            hints: self.hints,
            body: Mutex::new(Some(body)),
            entity,
        }
    }

    /// Spring: `build()` (no body).
    pub fn build(self) -> ServerResponse {
        self.finish(Body::Empty, None)
    }

    /// Spring: `build(Publisher<Void>)`: completes when `done` does, with no body.
    pub fn build_after<F>(self, done: F) -> ServerResponse
    where
        F: std::future::Future<Output = Result<(), HandlerError>> + Send + 'static,
    {
        let done: OnceFuture<()> = Arc::new(Mutex::new(Some(Box::pin(done))));
        self.finish(
            Body::Writer(Arc::new(move |ex: ServerWebExchange, _ctx| {
                let f = done.lock().unwrap_or_else(|e| e.into_inner()).take();
                Box::pin(async move {
                    if let Some(f) = f {
                        f.await?;
                    }
                    ex.response().set_complete();
                    Ok(())
                })
            })),
            None,
        )
    }

    /// Spring: `bodyValue(Object)`: written through the codecs after content negotiation.
    pub fn body_value<T: Serialize + Send + Sync + 'static>(self, value: T) -> ServerResponse {
        let entity = serde_json::to_value(&value).ok();
        let kind = if text_of(&value).is_some() {
            BodyKind::Text
        } else {
            BodyKind::Object
        };
        self.finish(
            Body::Value {
                value: Arc::new(value),
                kind,
            },
            entity,
        )
    }

    /// Spring: `body(Publisher<T>, Class<T>)` for a `Flux`: each item is written as it
    /// arrives, framed by the negotiated media type (`application/json`: a JSON array,
    /// `application/x-ndjson`: one line per item, `text/event-stream`: one `data:` event per
    /// item, `text/plain` for text items: concatenated).
    pub fn body_stream<S, T>(self, items: S) -> ServerResponse
    where
        S: Stream<Item = T> + Send + 'static,
        T: Serialize + Send + Sync + 'static,
    {
        self.body_try_stream(items.map(Ok::<T, HandlerError>))
    }

    /// Like [`BodyBuilder::body_stream`] for a stream of results; an error ends the body.
    pub fn body_try_stream<S, T, E>(self, items: S) -> ServerResponse
    where
        S: Stream<Item = Result<T, E>> + Send + 'static,
        T: Serialize + Send + Sync + 'static,
        E: Into<HandlerError> + 'static,
    {
        let kind = crate::sse::is_text_type::<T>();
        let items = items
            .map(|r| r.map(|v| Arc::new(v) as BodyValue).map_err(Into::into))
            .boxed();
        self.finish(Body::Values { items, kind }, None)
    }

    /// Spring: `body(Mono<T>, Class<T>)`: the value of a future, written like
    /// [`BodyBuilder::body_value`].
    pub fn body_future<F, T>(self, value: F) -> ServerResponse
    where
        F: std::future::Future<Output = Result<T, HandlerError>> + Send + 'static,
        T: Serialize + Send + Sync + 'static,
    {
        let value: OnceFuture<T> = Arc::new(Mutex::new(Some(Box::pin(value))));
        self.finish(
            Body::Writer(Arc::new(move |ex: ServerWebExchange, ctx: Context| {
                let f = value.lock().unwrap_or_else(|e| e.into_inner()).take();
                Box::pin(async move {
                    let Some(f) = f else {
                        ex.response().set_complete();
                        return Ok(());
                    };
                    let v: T = f.await?;
                    let kind = if text_of(&v).is_some() {
                        BodyKind::Text
                    } else {
                        BodyKind::Object
                    };
                    write_value(&ex, &ctx, Arc::new(v), kind)
                })
            })),
            None,
        )
    }

    /// Spring: `body(BodyInserters.fromServerSentEvents(flux))`: `text/event-stream`, one
    /// event per item.
    pub fn sse<S, T>(self, events: S) -> ServerResponse
    where
        S: Stream<Item = ServerSentEvent<T>> + Send + 'static,
        T: Serialize + Send + 'static,
    {
        let events = events.map(|e| e.encode()).boxed();
        self.finish(Body::Events(events), None)
    }

    /// Spring: `body(BodyInserters.fromDataBuffers(flux))`: raw chunks, written as they come.
    pub fn body_bytes_stream(self, body: BodyStream) -> ServerResponse {
        self.finish(Body::Raw(body), None)
    }

    /// Raw bytes with the content type already set on the builder.
    pub fn body_bytes(self, bytes: impl Into<Bytes>) -> ServerResponse {
        let b: Bytes = bytes.into();
        let len = b.len() as u64;
        self.content_length(len)
            .finish(Body::Raw(crate::exchange::body_of(b)), None)
    }
}
