//! A non-blocking HTTP client with streaming bodies. Spring: `WebClient`, `ClientRequest`,
//! `ClientResponse`, `ExchangeFunction`, `ExchangeFilterFunction`(`s`) and
//! `WebClientResponseException`. The transport is `reqwest`; response bodies are streamed, so
//! `body_to_flux` yields items as they arrive.

use std::future::Future;
use std::sync::Arc;

use base64::Engine;
use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use ultrafast_web::{
    HttpHeaders, HttpMethod, HttpStatus, HttpStatusCode, MediaType, ResponseEntity,
    UriComponentsBuilder,
};

use crate::error::{HandlerError, IllegalArgument};
use crate::exchange::{BodyStream, body_of, collect_body};
use crate::response::ResponseCookie;

/// An outgoing request. Spring: `ClientRequest`.
#[derive(Clone)]
pub struct ClientRequest {
    method: HttpMethod,
    url: String,
    headers: HttpHeaders,
    cookies: Vec<(String, String)>,
    body: Bytes,
    attributes: std::collections::BTreeMap<String, String>,
}

impl std::fmt::Debug for ClientRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.method, self.url)
    }
}

impl ClientRequest {
    /// Spring: `ClientRequest.create(method, url)`.
    pub fn create(method: HttpMethod, url: &str) -> ClientRequestBuilder {
        ClientRequestBuilder(ClientRequest {
            method,
            url: url.to_string(),
            headers: HttpHeaders::new(),
            cookies: Vec::new(),
            body: Bytes::new(),
            attributes: Default::default(),
        })
    }
    /// Spring: `ClientRequest.from(other)`.
    pub fn from(other: &ClientRequest) -> ClientRequestBuilder {
        ClientRequestBuilder(other.clone())
    }
    /// Spring: `method()`.
    pub fn method(&self) -> &HttpMethod {
        &self.method
    }
    /// Spring: `url()`.
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Spring: `headers()`.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Spring: `cookies()`.
    pub fn cookies(&self) -> &[(String, String)] {
        &self.cookies
    }
    /// The body bytes.
    pub fn body(&self) -> &Bytes {
        &self.body
    }
    /// Spring: `attributes()`.
    pub fn attributes(&self) -> &std::collections::BTreeMap<String, String> {
        &self.attributes
    }
}

/// Spring: `ClientRequest.Builder`.
pub struct ClientRequestBuilder(ClientRequest);

impl ClientRequestBuilder {
    /// Spring: `header(name, values...)`.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.0.headers.add(name, value);
        self
    }
    /// Spring: `headers(consumer)`.
    pub fn headers(mut self, f: impl FnOnce(&mut HttpHeaders)) -> Self {
        f(&mut self.0.headers);
        self
    }
    /// Spring: `cookie(name, value)`.
    pub fn cookie(mut self, name: &str, value: &str) -> Self {
        self.0.cookies.push((name.to_string(), value.to_string()));
        self
    }
    /// Spring: `attribute(name, value)`.
    pub fn attribute(mut self, name: &str, value: &str) -> Self {
        self.0
            .attributes
            .insert(name.to_string(), value.to_string());
        self
    }
    /// Spring: `body(BodyInserter)` with raw bytes.
    pub fn body(mut self, body: impl Into<Bytes>) -> Self {
        self.0.body = body.into();
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> ClientRequest {
        self.0
    }
}

/// A received response; the body is streamed. Spring: `ClientResponse`.
pub struct ClientResponse {
    status: HttpStatusCode,
    headers: HttpHeaders,
    body: BodyStream,
    request: Option<(HttpMethod, String)>,
}

impl std::fmt::Debug for ClientResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClientResponse({})", self.status.value())
    }
}

impl ClientResponse {
    /// Spring: `ClientResponse.create(status)`.
    pub fn create(status: impl Into<HttpStatusCode>) -> ClientResponseBuilder {
        ClientResponseBuilder(ClientResponse {
            status: status.into(),
            headers: HttpHeaders::new(),
            body: stream::empty().boxed(),
            request: None,
        })
    }
    /// Spring: `statusCode()`.
    pub fn status_code(&self) -> HttpStatusCode {
        self.status
    }
    /// Spring: `headers().asHttpHeaders()`.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Spring: `headers().header(name)`.
    pub fn header(&self, name: &str) -> Vec<String> {
        self.headers.get(name).cloned().unwrap_or_default()
    }
    /// Spring: `cookies()` (parsed `Set-Cookie` headers, by name).
    pub fn cookies(&self) -> std::collections::BTreeMap<String, Vec<ResponseCookie>> {
        let mut out: std::collections::BTreeMap<String, Vec<ResponseCookie>> = Default::default();
        for v in self.headers.get("Set-Cookie").into_iter().flatten() {
            if let Some(c) = ResponseCookie::parse(v) {
                out.entry(c.name().to_string()).or_default().push(c);
            }
        }
        out
    }
    /// Takes the raw body. Spring: `body(BodyExtractors.toDataBuffers())`.
    pub fn into_body(self) -> BodyStream {
        self.body
    }
    /// Spring: `releaseBody()`.
    pub async fn release_body(self) -> Result<(), HandlerError> {
        collect_body(self.body).await.map(|_| ())
    }
    /// Spring: `bodyToMono(Class)`. An empty body or a JSON `null` gives `None`.
    pub async fn body_to_mono<T: DeserializeOwned + 'static>(
        self,
    ) -> Result<Option<T>, HandlerError> {
        let ct = self.headers.get_content_type();
        let bytes = collect_body(self.body).await?;
        decode_value::<T>(&bytes, ct.as_ref())
    }
    /// Spring: `bodyToFlux(Class)`: items decoded as they arrive (JSON array, NDJSON, SSE data
    /// or text lines).
    pub fn body_to_flux<T: DeserializeOwned + Send + 'static>(
        self,
    ) -> BoxStream<'static, Result<T, HandlerError>> {
        let ct = self.headers.get_content_type();
        crate::request::decode_flux::<T>(self.body, ct)
    }
    /// `bodyToFlux(new ParameterizedTypeReference<ServerSentEvent<T>>() {})`.
    pub fn body_to_sse<T: DeserializeOwned + Send + 'static>(
        self,
    ) -> BoxStream<'static, Result<crate::sse::ServerSentEvent<T>, HandlerError>> {
        let mut body = self.body;
        let mut parser = crate::sse::SseParser::new();
        stream::poll_fn(move |cx| {
            loop {
                match body.poll_next_unpin(cx) {
                    std::task::Poll::Ready(Some(Ok(chunk))) => {
                        let evs = parser.feed(&chunk);
                        if !evs.is_empty() {
                            return std::task::Poll::Ready(Some(Ok(evs)));
                        }
                    }
                    std::task::Poll::Ready(Some(Err(e))) => {
                        return std::task::Poll::Ready(Some(Err(e)));
                    }
                    std::task::Poll::Ready(None) => {
                        return std::task::Poll::Ready(parser.finish().map(|e| Ok(vec![e])));
                    }
                    std::task::Poll::Pending => return std::task::Poll::Pending,
                }
            }
        })
        .flat_map(
            |r: Result<Vec<crate::sse::RawEvent>, HandlerError>| match r {
                Ok(v) => stream::iter(v.into_iter().map(|e| e.decode::<T>())).boxed(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            },
        )
        .boxed()
    }
    /// Spring: `toEntity(Class)`.
    pub async fn to_entity<T: DeserializeOwned + 'static>(
        self,
    ) -> Result<ResponseEntity<T>, HandlerError> {
        let status = self.status;
        let headers = self.headers.clone();
        let body = self.body_to_mono::<T>().await?;
        Ok(ResponseEntity::new(body, headers, status))
    }
    /// Spring: `toBodilessEntity()`.
    pub async fn to_bodiless_entity(self) -> Result<ResponseEntity<()>, HandlerError> {
        let status = self.status;
        let headers = self.headers.clone();
        collect_body(self.body).await?;
        Ok(ResponseEntity::new(None, headers, status))
    }
    /// Spring: `createException()`: a [`WebClientResponseException`] with the body.
    pub async fn create_exception(self) -> WebClientResponseException {
        let status = self.status;
        let headers = self.headers.clone();
        let request = self.request.clone();
        let body = collect_body(self.body).await.unwrap_or_default();
        let reason = status
            .status()
            .map(|s| s.reason_phrase().to_string())
            .unwrap_or_default();
        let mut ex =
            WebClientResponseException::create(status.value(), &reason, headers, body.to_vec());
        ex.request = request;
        ex
    }
}

fn decode_value<T: DeserializeOwned + 'static>(
    bytes: &[u8],
    ct: Option<&MediaType>,
) -> Result<Option<T>, HandlerError> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let text_target = crate::sse::is_text_type::<T>() == ultrafast_web::codec::BodyKind::Text;
    if text_target {
        let s = String::from_utf8_lossy(bytes).into_owned();
        return crate::sse::decode_text::<T>(&s).map(Some);
    }
    let _ = ct;
    let v: serde_json::Value = serde_json::from_slice(bytes)?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_value(v)?))
}

/// Spring: `ClientResponse.Builder`.
pub struct ClientResponseBuilder(ClientResponse);

impl ClientResponseBuilder {
    /// Spring: `header(name, value)`.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.0.headers.add(name, value);
        self
    }
    /// Spring: `body(Flux<DataBuffer>)`.
    pub fn body_stream(mut self, body: BodyStream) -> Self {
        self.0.body = body;
        self
    }
    /// Spring: `body(String)`.
    pub fn body(mut self, body: impl Into<Bytes>) -> Self {
        self.0.body = body_of(body);
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> ClientResponse {
        self.0
    }
}

/// Performs the exchange. Spring: `ExchangeFunction`.
pub type ExchangeFunction = Arc<
    dyn Fn(ClientRequest) -> BoxFuture<'static, Result<ClientResponse, HandlerError>> + Send + Sync,
>;

type FilterFn = dyn Fn(ClientRequest, ExchangeFunction) -> BoxFuture<'static, Result<ClientResponse, HandlerError>>
    + Send
    + Sync;

/// Spring: `ExchangeFilterFunction`.
#[derive(Clone)]
pub struct ExchangeFilterFunction(Arc<FilterFn>);

impl ExchangeFilterFunction {
    /// A filter; call `next(request)` to continue.
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn(ClientRequest, ExchangeFunction) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ClientResponse, HandlerError>> + Send + 'static,
    {
        ExchangeFilterFunction(Arc::new(move |r, n| Box::pin(f(r, n))))
    }
    /// Spring: `filter(request, next)`.
    pub fn filter(
        &self,
        request: ClientRequest,
        next: ExchangeFunction,
    ) -> BoxFuture<'static, Result<ClientResponse, HandlerError>> {
        (self.0)(request, next)
    }
    /// Spring: `andThen(after)`.
    pub fn and_then(&self, after: ExchangeFilterFunction) -> ExchangeFilterFunction {
        let first = self.clone();
        ExchangeFilterFunction(Arc::new(move |req, next| {
            let after = after.clone();
            let inner: ExchangeFunction = Arc::new(move |r| after.filter(r, next.clone()));
            first.filter(req, inner)
        }))
    }
    /// Spring: `apply(exchange)`.
    pub fn apply(&self, exchange: ExchangeFunction) -> ExchangeFunction {
        let f = self.clone();
        Arc::new(move |r| f.filter(r, exchange.clone()))
    }
    /// Spring: `ExchangeFilterFunction.ofRequestProcessor`.
    pub fn of_request_processor<F, Fut>(f: F) -> Self
    where
        F: Fn(ClientRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ClientRequest, HandlerError>> + Send + 'static,
    {
        let f = Arc::new(f);
        Self::new(move |r, next| {
            let f = f.clone();
            async move { next(f(r).await?).await }
        })
    }
    /// Spring: `ExchangeFilterFunction.ofResponseProcessor`.
    pub fn of_response_processor<F, Fut>(f: F) -> Self
    where
        F: Fn(ClientResponse) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ClientResponse, HandlerError>> + Send + 'static,
    {
        let f = Arc::new(f);
        Self::new(move |r, next| {
            let f = f.clone();
            async move { f(next(r).await?).await }
        })
    }
}

/// Spring: `ExchangeFilterFunctions`.
pub struct ExchangeFilterFunctions;

impl ExchangeFilterFunctions {
    /// Spring: `basicAuthentication(username, password)` (ISO-8859-1; other characters are an
    /// `IllegalArgumentException`).
    pub fn basic_authentication(username: &str, password: &str) -> ExchangeFilterFunction {
        let latin1 = |s: &str| -> Option<Vec<u8>> {
            s.chars()
                .map(|c| u8::try_from(c as u32).ok())
                .collect::<Option<Vec<u8>>>()
        };
        let creds = match (latin1(username), latin1(password)) {
            (Some(mut u), Some(p)) => {
                u.push(b':');
                u.extend(p);
                Ok(u)
            }
            _ => Err(
                "Username or password contains characters that cannot be encoded to ISO-8859-1"
                    .to_string(),
            ),
        };
        Self::basic_auth_bytes(creds)
    }
    /// Spring: `basicAuthentication(username, password, charset)` with UTF-8.
    pub fn basic_authentication_utf8(username: &str, password: &str) -> ExchangeFilterFunction {
        Self::basic_auth_bytes(Ok(format!("{username}:{password}").into_bytes()))
    }
    fn basic_auth_bytes(creds: Result<Vec<u8>, String>) -> ExchangeFilterFunction {
        ExchangeFilterFunction::new(move |req: ClientRequest, next: ExchangeFunction| {
            let creds = creds.clone();
            async move {
                let creds =
                    creds.map_err(|m| Box::new(IllegalArgument::Argument(m)) as HandlerError)?;
                let v = base64::engine::general_purpose::STANDARD.encode(creds);
                let req = ClientRequest::from(&req)
                    .headers(|h| h.set("Authorization", format!("Basic {v}")))
                    .build();
                next(req).await
            }
        })
    }
    /// Spring: `statusError(statusPredicate, exceptionFunction)`.
    pub fn status_error(
        predicate: impl Fn(HttpStatusCode) -> bool + Send + Sync + 'static,
        error: impl Fn(&ClientResponse) -> HandlerError + Send + Sync + 'static,
    ) -> ExchangeFilterFunction {
        let predicate = Arc::new(predicate);
        let error = Arc::new(error);
        ExchangeFilterFunction::new(move |req, next: ExchangeFunction| {
            let predicate = predicate.clone();
            let error = error.clone();
            async move {
                let res = next(req).await?;
                if predicate(res.status_code()) {
                    Err(error(&res))
                } else {
                    Ok(res)
                }
            }
        })
    }
    /// Spring: `limitResponseSize(maxByteCount)`: the body is cut after `max` bytes.
    pub fn limit_response_size(max: usize) -> ExchangeFilterFunction {
        ExchangeFilterFunction::new(move |req, next: ExchangeFunction| async move {
            let res = next(req).await?;
            let ClientResponse {
                status,
                headers,
                body,
                request,
            } = res;
            let limited = body
                .scan(max, |left, chunk| {
                    let out = match chunk {
                        Ok(b) if *left == 0 => {
                            drop(b);
                            None
                        }
                        Ok(b) => {
                            let take = b.len().min(*left);
                            *left -= take;
                            Some(Ok(b.slice(..take)))
                        }
                        Err(e) => Some(Err(e)),
                    };
                    futures_util::future::ready(out)
                })
                .boxed();
            Ok(ClientResponse {
                status,
                headers,
                body: limited,
                request,
            })
        })
    }
}

/// Thrown for a `4xx`/`5xx` response by `retrieve()`. Spring: `WebClientResponseException`
/// (and `UnknownHttpStatusCodeException` for a status outside `HttpStatus`).
#[derive(Debug)]
pub struct WebClientResponseException {
    status: HttpStatusCode,
    status_text: String,
    headers: HttpHeaders,
    body: Vec<u8>,
    message: Option<String>,
    cause: Option<HandlerError>,
    request: Option<(HttpMethod, String)>,
}

impl WebClientResponseException {
    /// Spring: `new WebClientResponseException(status, reasonPhrase, headers, body, charset)`.
    pub fn new(
        status: u16,
        reason: &str,
        headers: Option<HttpHeaders>,
        body: Option<Vec<u8>>,
    ) -> Self {
        WebClientResponseException {
            status: HttpStatusCode(status),
            status_text: reason.to_string(),
            headers: headers.unwrap_or_default(),
            body: body.unwrap_or_default(),
            message: None,
            cause: None,
            request: None,
        }
    }
    /// Spring: `new WebClientResponseException(message, status, reasonPhrase, ...)`.
    pub fn with_message(message: &str, status: u16, reason: &str) -> Self {
        let mut e = Self::new(status, reason, None, None);
        e.message = Some(message.to_string());
        e
    }
    /// Spring: `WebClientResponseException.create(status, statusText, headers, body, ..)`.
    pub fn create(status: u16, status_text: &str, headers: HttpHeaders, body: Vec<u8>) -> Self {
        Self::new(status, status_text, Some(headers), Some(body))
    }
    /// Spring: `initCause(cause)`.
    pub fn init_cause(mut self, cause: impl Into<HandlerError>) -> Self {
        self.cause = Some(cause.into());
        self
    }
    /// Spring: `getStatusCode`.
    pub fn status_code(&self) -> HttpStatusCode {
        self.status
    }
    /// Spring: `getStatusText`.
    pub fn status_text(&self) -> &str {
        &self.status_text
    }
    /// Spring: `getHeaders`.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Spring: `getResponseBodyAsString`.
    pub fn response_body_as_string(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// Spring: `getRequest()` (method and URL).
    pub fn request(&self) -> Option<(&HttpMethod, &str)> {
        self.request.as_ref().map(|(m, u)| (m, u.as_str()))
    }
    /// Spring: whether this is an `UnknownHttpStatusCodeException`.
    pub fn is_unknown_status(&self) -> bool {
        HttpStatus::resolve(self.status.value()).is_none()
    }
    /// Spring: `getRootCause().getMessage()` (the deepest `source()`).
    pub fn root_cause_message(&self) -> Option<String> {
        let mut cur: &(dyn std::error::Error + 'static) = self.cause.as_deref()?;
        while let Some(next) = cur.source() {
            cur = next;
        }
        Some(cur.to_string())
    }
    fn base_message(&self) -> String {
        if let Some(m) = &self.message {
            return m.clone();
        }
        if self.is_unknown_status() && self.status_text.is_empty() {
            return format!("Unknown status code [{}]", self.status.value());
        }
        let mut m = format!("{} {}", self.status.value(), self.status_text);
        if let Some((method, url)) = &self.request {
            m.push_str(&format!(" from {method} {url}"));
        }
        m
    }
}

impl std::fmt::Display for WebClientResponseException {
    /// Spring: `getMessage()`: adds ", but response failed with cause: .." for 1xx-3xx.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.status.value();
        let msg = self.base_message();
        if (100..400).contains(&s) {
            match &self.cause {
                Some(c) => write!(f, "{msg}, but response failed with cause: {c}"),
                None => write!(f, "{msg}, but response failed with cause: null"),
            }
        } else {
            f.write_str(&msg)
        }
    }
}

impl std::error::Error for WebClientResponseException {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|c| c as &(dyn std::error::Error + 'static))
    }
}

type StatusHandler = (
    Arc<dyn Fn(HttpStatusCode) -> bool + Send + Sync>,
    Arc<dyn Fn(ClientResponse) -> BoxFuture<'static, Option<HandlerError>> + Send + Sync>,
);

/// A non-blocking client. Spring: `WebClient`.
#[derive(Clone)]
pub struct WebClient {
    base_url: Option<String>,
    default_headers: HttpHeaders,
    default_cookies: Vec<(String, String)>,
    filters: Vec<ExchangeFilterFunction>,
    client: reqwest::Client,
}

impl std::fmt::Debug for WebClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WebClient({:?})", self.base_url)
    }
}

impl WebClient {
    /// Spring: `WebClient.create()`.
    pub fn create() -> WebClient {
        Self::builder().build()
    }
    /// Spring: `WebClient.create(baseUrl)`.
    pub fn create_with(base_url: &str) -> WebClient {
        Self::builder().base_url(base_url).build()
    }
    /// Spring: `WebClient.builder()`.
    pub fn builder() -> WebClientBuilder {
        WebClientBuilder {
            base_url: None,
            default_headers: HttpHeaders::new(),
            default_cookies: Vec::new(),
            filters: Vec::new(),
        }
    }
    /// Spring: `mutate()`.
    pub fn mutate(&self) -> WebClientBuilder {
        WebClientBuilder {
            base_url: self.base_url.clone(),
            default_headers: self.default_headers.clone(),
            default_cookies: self.default_cookies.clone(),
            filters: self.filters.clone(),
        }
    }
    /// Spring: `method(method)`.
    pub fn method(&self, method: HttpMethod) -> RequestSpec {
        RequestSpec {
            client: self.clone(),
            method,
            uri: String::new(),
            headers: self.default_headers.clone(),
            cookies: self.default_cookies.clone(),
            body: Ok(Bytes::new()),
            attributes: Default::default(),
        }
    }
    /// Spring: `get()`.
    pub fn get(&self) -> RequestSpec {
        self.method(HttpMethod::GET)
    }
    /// Spring: `head()`.
    pub fn head(&self) -> RequestSpec {
        self.method(HttpMethod::HEAD)
    }
    /// Spring: `post()`.
    pub fn post(&self) -> RequestSpec {
        self.method(HttpMethod::POST)
    }
    /// Spring: `put()`.
    pub fn put(&self) -> RequestSpec {
        self.method(HttpMethod::PUT)
    }
    /// Spring: `patch()`.
    pub fn patch(&self) -> RequestSpec {
        self.method(HttpMethod::PATCH)
    }
    /// Spring: `delete()`.
    pub fn delete(&self) -> RequestSpec {
        self.method(HttpMethod::DELETE)
    }

    fn exchange_function(&self) -> ExchangeFunction {
        let client = self.client.clone();
        let base: ExchangeFunction = Arc::new(move |req: ClientRequest| {
            let client = client.clone();
            Box::pin(async move { send(&client, req).await })
        });
        match self.filters.iter().cloned().reduce(|a, b| a.and_then(b)) {
            Some(f) => f.apply(base),
            None => base,
        }
    }
}

async fn send(
    client: &reqwest::Client,
    req: ClientRequest,
) -> Result<ClientResponse, HandlerError> {
    let method = reqwest::Method::from_bytes(req.method.name().as_bytes())?;
    let mut rb = client.request(method, &req.url);
    for (k, vs) in req.headers.iter() {
        for v in vs {
            rb = rb.header(k, v);
        }
    }
    if !req.cookies.is_empty() {
        let c: Vec<String> = req
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        rb = rb.header("Cookie", c.join("; "));
    }
    if !req.body.is_empty() {
        rb = rb.body(req.body.clone());
    }
    let res = rb.send().await?;
    let status = HttpStatusCode(res.status().as_u16());
    let mut headers = HttpHeaders::new();
    for (k, v) in res.headers() {
        headers.add(
            k.as_str(),
            String::from_utf8_lossy(v.as_bytes()).into_owned(),
        );
    }
    let body = res
        .bytes_stream()
        .map(|r| r.map_err(|e| Box::new(e) as HandlerError))
        .boxed();
    Ok(ClientResponse {
        status,
        headers,
        body,
        request: Some((req.method.clone(), req.url.clone())),
    })
}

/// Spring: `WebClient.Builder`.
pub struct WebClientBuilder {
    base_url: Option<String>,
    default_headers: HttpHeaders,
    default_cookies: Vec<(String, String)>,
    filters: Vec<ExchangeFilterFunction>,
}

impl WebClientBuilder {
    /// Spring: `baseUrl`.
    pub fn base_url(mut self, url: &str) -> Self {
        self.base_url = Some(url.trim_end_matches('/').to_string());
        self
    }
    /// Spring: `defaultHeader`.
    pub fn default_header(mut self, name: &str, value: &str) -> Self {
        self.default_headers.add(name, value);
        self
    }
    /// Spring: `defaultCookie`.
    pub fn default_cookie(mut self, name: &str, value: &str) -> Self {
        self.default_cookies
            .push((name.to_string(), value.to_string()));
        self
    }
    /// Spring: `filter(filterFunction)`.
    pub fn filter(mut self, f: ExchangeFilterFunction) -> Self {
        self.filters.push(f);
        self
    }
    /// Spring: `build()`.
    pub fn build(self) -> WebClient {
        WebClient {
            base_url: self.base_url,
            default_headers: self.default_headers,
            default_cookies: self.default_cookies,
            filters: self.filters,
            client: reqwest::Client::new(),
        }
    }
}

/// Spring: `WebClient.RequestBodyUriSpec` (`uri`, headers, body, `retrieve`, `exchangeToMono`).
pub struct RequestSpec {
    client: WebClient,
    method: HttpMethod,
    uri: String,
    headers: HttpHeaders,
    cookies: Vec<(String, String)>,
    body: Result<Bytes, String>,
    attributes: std::collections::BTreeMap<String, String>,
}

impl RequestSpec {
    /// Spring: `uri(template, vars...)` (relative URIs are resolved against the base URL).
    pub fn uri(mut self, template: &str, vars: &[&str]) -> Self {
        let expanded = if vars.is_empty() {
            template.to_string()
        } else {
            UriComponentsBuilder::from_uri_string(template)
                .ok()
                .and_then(|b| b.build().expand(vars).ok())
                .map(|u| u.encode().to_uri_string())
                .unwrap_or_else(|| template.to_string())
        };
        self.uri = match (&self.client.base_url, expanded.contains("://")) {
            (Some(base), false) => format!(
                "{base}{}{}",
                if expanded.starts_with('/') || expanded.is_empty() {
                    ""
                } else {
                    "/"
                },
                expanded
            ),
            _ => expanded,
        };
        self
    }
    /// Spring: `header(name, values...)`.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.add(name, value);
        self
    }
    /// Spring: `headers(consumer)`.
    pub fn headers(mut self, f: impl FnOnce(&mut HttpHeaders)) -> Self {
        f(&mut self.headers);
        self
    }
    /// Spring: `cookie(name, value)` (overrides a default cookie of the same name).
    pub fn cookie(mut self, name: &str, value: &str) -> Self {
        self.cookies.retain(|(k, _)| k != name);
        self.cookies.push((name.to_string(), value.to_string()));
        self
    }
    /// Spring: `accept(MediaType...)`.
    pub fn accept(mut self, types: &[MediaType]) -> Self {
        let v: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        self.headers.set(HttpHeaders::ACCEPT, v.join(", "));
        self
    }
    /// Spring: `contentType`.
    pub fn content_type(mut self, mt: &MediaType) -> Self {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `attribute(name, value)`.
    pub fn attribute(mut self, name: &str, value: &str) -> Self {
        self.attributes.insert(name.to_string(), value.to_string());
        self
    }
    /// Spring: `bodyValue(Object)`: text for strings, else JSON (`Content-Type` defaults to
    /// `application/json`).
    pub fn body_value<T: Serialize + 'static>(mut self, value: &T) -> Self {
        if let Some(text) = crate::sse::text_of(value) {
            if self.headers.get_content_type().is_none() {
                self.headers.set_content_type(&MediaType::text_plain());
            }
            self.body = Ok(Bytes::from(text));
            return self;
        }
        if self.headers.get_content_type().is_none() {
            self.headers
                .set_content_type(&MediaType::application_json());
        }
        self.body = serde_json::to_vec(value)
            .map(Bytes::from)
            .map_err(|e| e.to_string());
        self
    }

    fn into_request(mut self) -> Result<(ClientRequest, ExchangeFunction), HandlerError> {
        let body = self
            .body
            .map_err(|e| Box::new(IllegalArgument::Argument(e)) as HandlerError)?;
        if !self.headers.contains_header(HttpHeaders::ACCEPT) {
            self.headers.set(HttpHeaders::ACCEPT, "*/*");
        }
        if !body.is_empty() {
            self.headers.set_content_length(body.len() as u64);
        }
        let req = ClientRequest {
            method: self.method,
            url: self.uri,
            headers: self.headers,
            cookies: self.cookies,
            body,
            attributes: self.attributes,
        };
        Ok((req, self.client.exchange_function()))
    }

    /// Spring: `exchangeToMono(responseHandler)`.
    pub async fn exchange_to_mono<R, F, Fut>(self, f: F) -> Result<R, HandlerError>
    where
        F: FnOnce(ClientResponse) -> Fut,
        Fut: Future<Output = Result<R, HandlerError>>,
    {
        let (req, exchange) = self.into_request()?;
        let res = exchange(req).await?;
        f(res).await
    }

    /// Spring: `retrieve()`.
    pub fn retrieve(self) -> ResponseSpec {
        ResponseSpec {
            request: self.into_request(),
            handlers: Vec::new(),
        }
    }
}

/// Spring: `WebClient.ResponseSpec`: by default `4xx`/`5xx` become a
/// [`WebClientResponseException`]; `on_status` handlers run first, in registration order.
pub struct ResponseSpec {
    request: Result<(ClientRequest, ExchangeFunction), HandlerError>,
    handlers: Vec<StatusHandler>,
}

impl ResponseSpec {
    /// Spring: `onStatus(predicate, exceptionFunction)`. The function returns the error to
    /// raise, or `None` to carry on (Spring: an empty `Mono`).
    pub fn on_status<P, F, Fut>(mut self, predicate: P, f: F) -> Self
    where
        P: Fn(HttpStatusCode) -> bool + Send + Sync + 'static,
        F: Fn(ClientResponse) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Option<HandlerError>> + Send + 'static,
    {
        self.handlers
            .push((Arc::new(predicate), Arc::new(move |r| Box::pin(f(r)))));
        self
    }

    /// Spring: `onRawStatus(IntPredicate, exceptionFunction)`.
    pub fn on_raw_status<P, F, Fut>(self, predicate: P, f: F) -> Self
    where
        P: Fn(u16) -> bool + Send + Sync + 'static,
        F: Fn(ClientResponse) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Option<HandlerError>> + Send + 'static,
    {
        self.on_status(move |s| predicate(s.value()), f)
    }

    async fn checked(self) -> Result<ClientResponse, HandlerError> {
        let (req, exchange) = self.request?;
        let res = exchange(req).await?;
        let status = res.status_code();
        for (p, f) in &self.handlers {
            if p(status) {
                // The handler consumes the response; when it raises nothing, the body was
                // already read, so it is replayed for the caller.
                let (head, body) = split(res);
                let bytes = collect_body(body).await?;
                let copy = rebuild(&head, bytes.clone());
                if let Some(e) = f(copy).await {
                    return Err(e);
                }
                return Ok(rebuild(&head, bytes));
            }
        }
        if status.is_error() {
            return Err(Box::new(res.create_exception().await));
        }
        Ok(res)
    }

    /// Spring: `bodyToMono(Class)`.
    pub async fn body_to_mono<T: DeserializeOwned + 'static>(
        self,
    ) -> Result<Option<T>, HandlerError> {
        self.checked().await?.body_to_mono::<T>().await
    }

    /// Spring: `bodyToFlux(Class)`.
    pub fn body_to_flux<T: DeserializeOwned + Send + 'static>(
        self,
    ) -> BoxStream<'static, Result<T, HandlerError>> {
        stream::once(self.checked())
            .flat_map(|r| match r {
                Ok(res) => res.body_to_flux::<T>(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            })
            .boxed()
    }

    /// `bodyToFlux(new ParameterizedTypeReference<ServerSentEvent<T>>() {})`.
    pub fn body_to_sse<T: DeserializeOwned + Send + 'static>(
        self,
    ) -> BoxStream<'static, Result<crate::sse::ServerSentEvent<T>, HandlerError>> {
        stream::once(self.checked())
            .flat_map(|r| match r {
                Ok(res) => res.body_to_sse::<T>(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            })
            .boxed()
    }

    /// Spring: `toEntity(Class)`.
    pub async fn to_entity<T: DeserializeOwned + 'static>(
        self,
    ) -> Result<ResponseEntity<T>, HandlerError> {
        self.checked().await?.to_entity::<T>().await
    }

    /// Spring: `toBodilessEntity()`.
    pub async fn to_bodiless_entity(self) -> Result<ResponseEntity<()>, HandlerError> {
        self.checked().await?.to_bodiless_entity().await
    }
}

struct Head {
    status: HttpStatusCode,
    headers: HttpHeaders,
    request: Option<(HttpMethod, String)>,
}

fn split(res: ClientResponse) -> (Head, BodyStream) {
    (
        Head {
            status: res.status,
            headers: res.headers,
            request: res.request,
        },
        res.body,
    )
}

fn rebuild(head: &Head, bytes: Bytes) -> ClientResponse {
    ClientResponse {
        status: head.status,
        headers: head.headers.clone(),
        body: body_of(bytes),
        request: head.request.clone(),
    }
}
