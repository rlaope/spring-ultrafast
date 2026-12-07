//! The server-side HTTP exchange. Spring: `ServerHttpRequest`, `ServerHttpResponse`,
//! `ServerWebExchange` and their test doubles `MockServerHttpRequest` /
//! `MockServerHttpResponse` / `MockServerWebExchange`.
//!
//! Bodies are streams of [`Bytes`] chunks ([`BodyStream`]): the request body is read on
//! demand by the handler, and the response body is pulled by the connection only as fast as
//! the client reads it. That pull model is the backpressure Spring gets from Reactive Streams'
//! `request(n)`.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use bytes::Bytes;
use futures_util::stream::{self, BoxStream, StreamExt};
use ultrafast_web::util::{parse_cookie_header, parse_query_string, uri_decode};
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatusCode, MultiValueMap};

use crate::error::{HandlerError, IllegalArgument};
use crate::response::ResponseCookie;

/// A body: a stream of chunks. Spring: `Flux<DataBuffer>`.
pub type BodyStream = BoxStream<'static, Result<Bytes, HandlerError>>;

/// A body with exactly the given bytes (empty bytes give an empty stream).
pub fn body_of(bytes: impl Into<Bytes>) -> BodyStream {
    let b: Bytes = bytes.into();
    if b.is_empty() {
        stream::empty().boxed()
    } else {
        stream::once(async move { Ok(b) }).boxed()
    }
}

/// Collects a body into one buffer. Spring: `DataBufferUtils.join`.
pub async fn collect_body(mut body: BodyStream) -> Result<Bytes, HandlerError> {
    let mut first: Option<Bytes> = None;
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        match first.take() {
            None if buf.is_empty() => first = Some(chunk),
            Some(f) => {
                buf.extend_from_slice(&f);
                buf.extend_from_slice(&chunk);
            }
            None => buf.extend_from_slice(&chunk),
        }
    }
    Ok(match first {
        Some(f) => f,
        None => Bytes::from(buf),
    })
}

/// A type-erased attribute value. Spring: the `Object` values of `getAttributes()`.
pub type AttributeValue = Arc<dyn Any + Send + Sync>;

/// A shared, mutable attribute map. Spring: `ServerWebExchange#getAttributes` /
/// `ServerRequest#attributes`.
#[derive(Clone, Default)]
pub struct Attributes(Arc<Mutex<HashMap<String, AttributeValue>>>);

impl std::fmt::Debug for Attributes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys: Vec<String> = self.lock().keys().cloned().collect();
        write!(f, "Attributes({keys:?})")
    }
}

impl Attributes {
    /// An empty map.
    pub fn new() -> Self {
        Self::default()
    }
    fn lock(&self) -> MutexGuard<'_, HashMap<String, AttributeValue>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Spring: `put(name, value)`.
    pub fn put<T: Any + Send + Sync>(&self, name: &str, value: T) {
        self.lock().insert(name.to_string(), Arc::new(value));
    }
    /// Puts an already shared value.
    pub fn put_shared(&self, name: &str, value: AttributeValue) {
        self.lock().insert(name.to_string(), value);
    }
    /// Spring: `get(name)` with a typed view.
    pub fn get<T: Any + Send + Sync>(&self, name: &str) -> Option<Arc<T>> {
        let v = self.lock().get(name).cloned()?;
        v.downcast::<T>().ok()
    }
    /// The raw value.
    pub fn get_raw(&self, name: &str) -> Option<AttributeValue> {
        self.lock().get(name).cloned()
    }
    /// Spring: `containsKey`.
    pub fn contains(&self, name: &str) -> bool {
        self.lock().contains_key(name)
    }
    /// Spring: `remove`.
    pub fn remove(&self, name: &str) -> Option<AttributeValue> {
        self.lock().remove(name)
    }
    /// A snapshot of every entry.
    pub fn snapshot(&self) -> HashMap<String, AttributeValue> {
        self.lock().clone()
    }
    /// Replaces every entry (Spring: `clear()` + `putAll`).
    pub fn replace_all(&self, entries: HashMap<String, AttributeValue>) {
        *self.lock() = entries;
    }
    /// A new, independent map with the same entries.
    pub fn copy(&self) -> Attributes {
        Attributes(Arc::new(Mutex::new(self.snapshot())))
    }
    /// The number of entries.
    pub fn len(&self) -> usize {
        self.lock().len()
    }
    /// Whether the map is empty.
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }
}

/// An incoming request. Spring: `ServerHttpRequest` (and `MockServerHttpRequest`).
pub struct ServerHttpRequest {
    method: HttpMethod,
    uri: String,
    scheme: Option<String>,
    authority: Option<String>,
    path: String,
    query: Option<String>,
    context_path: String,
    headers: HttpHeaders,
    query_params: MultiValueMap,
    cookies: Vec<(String, String)>,
    body: Mutex<Option<BodyStream>>,
}

impl std::fmt::Debug for ServerHttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerHttpRequest")
            .field("method", &self.method)
            .field("uri", &self.uri)
            .finish()
    }
}

impl ServerHttpRequest {
    /// A request. `uri` is either absolute (`https://host/path?q`) or a request target
    /// (`/path?q`).
    pub fn new(method: HttpMethod, uri: &str, headers: HttpHeaders, body: BodyStream) -> Self {
        let (scheme, authority, target) = split_uri(uri);
        let (raw_path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), Some(q.to_string())),
            None => (target.to_string(), None),
        };
        let path = if raw_path.is_empty() {
            "/".to_string()
        } else {
            raw_path
        };
        let query_params = query.as_deref().map(parse_query_string).unwrap_or_default();
        let cookies = headers
            .get(HttpHeaders::COOKIE)
            .map(|v| v.iter().flat_map(|h| parse_cookie_header(h)).collect())
            .unwrap_or_default();
        ServerHttpRequest {
            method,
            uri: uri.to_string(),
            scheme,
            authority,
            path,
            query,
            context_path: String::new(),
            headers,
            query_params,
            cookies,
            body: Mutex::new(Some(body)),
        }
    }

    /// Spring: `MockServerHttpRequest.method(method, uri)`.
    pub fn builder(method: HttpMethod, uri: &str) -> MockServerHttpRequest {
        MockServerHttpRequest {
            method,
            uri: uri.to_string(),
            headers: HttpHeaders::new(),
            query: Vec::new(),
            context_path: String::new(),
            body: Bytes::new(),
            body_stream: None,
        }
    }
    /// Spring: `MockServerHttpRequest.get(uri)`.
    pub fn get(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::GET, uri)
    }
    /// Spring: `MockServerHttpRequest.head(uri)`.
    pub fn head(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::HEAD, uri)
    }
    /// Spring: `MockServerHttpRequest.post(uri)`.
    pub fn post(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::POST, uri)
    }
    /// Spring: `MockServerHttpRequest.put(uri)`.
    pub fn put(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::PUT, uri)
    }
    /// Spring: `MockServerHttpRequest.patch(uri)`.
    pub fn patch(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::PATCH, uri)
    }
    /// Spring: `MockServerHttpRequest.delete(uri)`.
    pub fn delete(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::DELETE, uri)
    }
    /// Spring: `MockServerHttpRequest.options(uri)`.
    pub fn options(uri: &str) -> MockServerHttpRequest {
        Self::builder(HttpMethod::OPTIONS, uri)
    }

    /// Spring: `getMethod`.
    pub fn method(&self) -> &HttpMethod {
        &self.method
    }
    /// Spring: `getURI` (as given).
    pub fn uri(&self) -> &str {
        &self.uri
    }
    /// The scheme of an absolute URI.
    pub fn scheme(&self) -> Option<&str> {
        self.scheme.as_deref()
    }
    /// `host[:port]` of an absolute URI, else the `Host` header.
    pub fn authority(&self) -> Option<&str> {
        self.authority
            .as_deref()
            .or_else(|| self.headers.get_first("Host"))
    }
    /// The raw (encoded) path. Spring: `getPath().value()`.
    pub fn path(&self) -> &str {
        &self.path
    }
    /// The raw query string.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }
    /// Spring: `getPath().contextPath()`.
    pub fn context_path(&self) -> &str {
        &self.context_path
    }
    /// Spring: `getPath().pathWithinApplication().value()`.
    pub fn path_within_application(&self) -> &str {
        &self.path[self.context_path.len().min(self.path.len())..]
    }
    /// Spring: `getHeaders`.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Spring: `getQueryParams` (decoded).
    pub fn query_params(&self) -> &MultiValueMap {
        &self.query_params
    }
    /// Spring: `getCookies` (name/value pairs in header order).
    pub fn cookies(&self) -> &[(String, String)] {
        &self.cookies
    }
    /// Takes the body (it can be read once). Spring: `getBody`.
    pub fn take_body(&self) -> Option<BodyStream> {
        self.body.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

fn split_uri(uri: &str) -> (Option<String>, Option<String>, &str) {
    if let Some(i) = uri.find("://") {
        let scheme = &uri[..i];
        if !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
        {
            let rest = &uri[i + 3..];
            let end = rest.find(['/', '?']).unwrap_or(rest.len());
            return (
                Some(scheme.to_string()),
                Some(rest[..end].to_string()),
                &rest[end..],
            );
        }
    }
    (None, None, uri)
}

/// Builder of test requests. Spring: `MockServerHttpRequest.BaseBuilder`.
pub struct MockServerHttpRequest {
    method: HttpMethod,
    uri: String,
    headers: HttpHeaders,
    query: Vec<(String, String)>,
    context_path: String,
    body: Bytes,
    body_stream: Option<BodyStream>,
}

impl MockServerHttpRequest {
    /// Spring: `header(name, values...)`.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.add(name, value);
        self
    }
    /// Spring: `headers(HttpHeaders)`.
    pub fn headers(mut self, headers: &HttpHeaders) -> Self {
        self.headers.add_all(headers);
        self
    }
    /// Spring: `contentType`.
    pub fn content_type(mut self, mt: &ultrafast_web::MediaType) -> Self {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `accept`.
    pub fn accept(mut self, mt: &ultrafast_web::MediaType) -> Self {
        self.headers.add(HttpHeaders::ACCEPT, mt.to_string());
        self
    }
    /// Spring: `cookie(HttpCookie)`.
    pub fn cookie(mut self, name: &str, value: &str) -> Self {
        let existing = self
            .headers
            .get_first(HttpHeaders::COOKIE)
            .map(str::to_string);
        let v = match existing {
            Some(e) => format!("{e}; {name}={value}"),
            None => format!("{name}={value}"),
        };
        self.headers.set(HttpHeaders::COOKIE, v);
        self
    }
    /// Spring: `queryParam(name, value)`.
    pub fn query_param(mut self, name: &str, value: &str) -> Self {
        self.query.push((name.to_string(), value.to_string()));
        self
    }
    /// Spring: `contextPath`.
    pub fn context_path(mut self, cp: &str) -> Self {
        self.context_path = cp.to_string();
        self
    }
    /// Spring: `ifNoneMatch`.
    pub fn if_none_match(self, etag: &str) -> Self {
        self.header("If-None-Match", etag)
    }
    /// Spring: `ifModifiedSince(epochMillis)`.
    pub fn if_modified_since(self, epoch_millis: u64) -> Self {
        let v = http_date(epoch_millis);
        self.header("If-Modified-Since", &v)
    }
    /// Spring: `ifUnmodifiedSince(epochMillis)`.
    pub fn if_unmodified_since(self, epoch_millis: u64) -> Self {
        let v = http_date(epoch_millis);
        self.header("If-Unmodified-Since", &v)
    }
    /// Spring: `body(String)`.
    pub fn body(mut self, body: impl Into<Bytes>) -> Self {
        self.body = body.into();
        self
    }
    /// Spring: `body(Publisher<DataBuffer>)`.
    pub fn body_stream(mut self, body: BodyStream) -> Self {
        self.body_stream = Some(body);
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> ServerHttpRequest {
        let mut uri = self.uri;
        if !self.query.is_empty() {
            let q = serde_urlencoded::to_string(&self.query).unwrap_or_default();
            uri.push(if uri.contains('?') { '&' } else { '?' });
            uri.push_str(&q);
        }
        let body = self.body_stream.unwrap_or_else(|| body_of(self.body));
        let mut r = ServerHttpRequest::new(self.method, &uri, self.headers, body);
        r.context_path = self.context_path;
        r
    }
}

/// Formats epoch milliseconds as an RFC 1123 date.
pub fn http_date(epoch_millis: u64) -> String {
    httpdate::fmt_http_date(std::time::UNIX_EPOCH + std::time::Duration::from_millis(epoch_millis))
}

/// Parses an RFC 1123 date into epoch milliseconds (`-1` when absent or invalid, like Spring).
pub fn parse_http_date(v: Option<&str>) -> i64 {
    v.and_then(|s| httpdate::parse_http_date(s.trim()).ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(-1)
}

#[derive(Default)]
struct ResponseState {
    status: Option<HttpStatusCode>,
    headers: HttpHeaders,
    cookies: Vec<ResponseCookie>,
    body: Option<BodyStream>,
    committed: bool,
}

/// The response being written. Spring: `ServerHttpResponse` (and `MockServerHttpResponse`).
/// Cloning gives another handle to the same response.
#[derive(Clone, Default)]
pub struct ServerHttpResponse(Arc<Mutex<ResponseState>>);

impl std::fmt::Debug for ServerHttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.lock();
        f.debug_struct("ServerHttpResponse")
            .field("status", &s.status)
            .field("headers", &s.headers)
            .finish()
    }
}

impl ServerHttpResponse {
    /// A new, empty response (status unset).
    pub fn new() -> Self {
        Self::default()
    }
    fn lock(&self) -> MutexGuard<'_, ResponseState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Spring: `getStatusCode` (`None` until set).
    pub fn status_code(&self) -> Option<HttpStatusCode> {
        self.lock().status
    }
    /// Spring: `setStatusCode`.
    pub fn set_status_code(&self, status: impl Into<HttpStatusCode>) {
        self.lock().status = Some(status.into());
    }
    /// A copy of the headers. Spring: `getHeaders`.
    pub fn headers(&self) -> HttpHeaders {
        self.lock().headers.clone()
    }
    /// Edits the headers.
    pub fn with_headers<R>(&self, f: impl FnOnce(&mut HttpHeaders) -> R) -> R {
        f(&mut self.lock().headers)
    }
    /// Spring: `getCookies`.
    pub fn cookies(&self) -> Vec<ResponseCookie> {
        self.lock().cookies.clone()
    }
    /// Spring: `addCookie`.
    pub fn add_cookie(&self, cookie: ResponseCookie) {
        self.lock().cookies.push(cookie);
    }
    /// Spring: `writeWith(body)`.
    pub fn write_with(&self, body: BodyStream) {
        let mut s = self.lock();
        s.body = Some(body);
        s.committed = true;
    }
    /// Spring: `setComplete()` (an empty body).
    pub fn set_complete(&self) {
        self.write_with(stream::empty().boxed());
    }
    /// Spring: `isCommitted`.
    pub fn is_committed(&self) -> bool {
        self.lock().committed
    }
    /// Takes the written body. Spring: `MockServerHttpResponse#getBody`, which fails with
    /// `IllegalStateException` when nothing was written nor `setComplete()` called.
    pub fn take_body(&self) -> Result<BodyStream, HandlerError> {
        self.lock().body.take().ok_or_else(|| {
            IllegalArgument::State(
                "No content was written nor was setComplete() called on this response.".to_string(),
            )
            .into()
        })
    }
    /// Spring: `MockServerHttpResponse#getBodyAsString`.
    pub async fn body_as_string(&self) -> Result<String, HandlerError> {
        let b = collect_body(self.take_body()?).await?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
    /// Clears status, headers, cookies and body (used before an error response is written).
    pub fn reset(&self) {
        *self.lock() = ResponseState::default();
    }
}

/// One request/response exchange. Spring: `ServerWebExchange` (`MockServerWebExchange`).
#[derive(Clone)]
pub struct ServerWebExchange {
    request: Arc<ServerHttpRequest>,
    response: ServerHttpResponse,
    attributes: Attributes,
    pub(crate) not_modified: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for ServerWebExchange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerWebExchange")
            .field("request", &self.request)
            .finish()
    }
}

impl ServerWebExchange {
    /// Spring: `MockServerWebExchange.from(request)`.
    pub fn from(request: ServerHttpRequest) -> Self {
        Self::new(request, ServerHttpResponse::new())
    }
    /// An exchange for a request and a response.
    pub fn new(request: ServerHttpRequest, response: ServerHttpResponse) -> Self {
        ServerWebExchange {
            request: Arc::new(request),
            response,
            attributes: Attributes::new(),
            not_modified: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
    /// Spring: `getRequest`.
    pub fn request(&self) -> &Arc<ServerHttpRequest> {
        &self.request
    }
    /// Spring: `getResponse`.
    pub fn response(&self) -> &ServerHttpResponse {
        &self.response
    }
    /// Spring: `getAttributes`.
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }
}

/// Spring: `CorsUtils.isPreFlightRequest`.
pub fn is_pre_flight_request(req: &ServerHttpRequest) -> bool {
    req.method() == &HttpMethod::OPTIONS
        && req.headers().contains_header(HttpHeaders::ORIGIN)
        && req
            .headers()
            .contains_header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)
}

/// Spring: `CorsUtils.isCorsRequest` (an `Origin` header that differs from the request's own
/// scheme/host/port).
pub fn is_cors_request(req: &ServerHttpRequest) -> bool {
    let Some(origin) = req.headers().get_first(HttpHeaders::ORIGIN) else {
        return false;
    };
    let own = match (req.scheme(), req.authority()) {
        (Some(s), Some(a)) => format!("{s}://{a}"),
        (None, Some(a)) => format!("http://{a}"),
        _ => return true,
    };
    !origin.eq_ignore_ascii_case(&own)
}

/// Decodes a path segment for matching (`%20` -> space). Errors keep the raw value.
pub(crate) fn decode_lenient(s: &str) -> String {
    uri_decode(s).unwrap_or_else(|_| s.to_string())
}
