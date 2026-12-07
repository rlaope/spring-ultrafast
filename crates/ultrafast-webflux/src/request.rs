//! The functional request. Spring: `ServerRequest` / `DefaultServerRequest` and the request
//! wrappers `RequestPredicates` uses while nesting.

use std::collections::HashMap;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream::{self, BoxStream, StreamExt};
use serde::de::DeserializeOwned;
use ultrafast_web::codec::BodyKind;
use ultrafast_web::{
    HttpHeaders, HttpMessageCodecs, HttpMethod, MediaType, MultiValueMap, PathContainer,
    PathPattern, UriComponentsBuilder,
};

use crate::error::{HandlerError, IllegalArgument, ResponseStatusException};
use crate::exchange::{Attributes, BodyStream, ServerWebExchange, collect_body};
use crate::response::ServerResponse;

/// Spring: `RouterFunctions.URI_TEMPLATE_VARIABLES_ATTRIBUTE` (a `HashMap<String, String>`).
pub const URI_TEMPLATE_VARIABLES_ATTRIBUTE: &str =
    "org.springframework.web.reactive.function.server.RouterFunctions.uriTemplateVariables";
/// Spring: `RouterFunctions.MATCHING_PATTERN_ATTRIBUTE` (a `PathPattern`).
pub const MATCHING_PATTERN_ATTRIBUTE: &str =
    "org.springframework.web.reactive.function.server.RouterFunctions.matchingPattern";

/// A request as seen by router and handler functions. Spring: `ServerRequest`.
///
/// Cheap to clone: clones share the exchange, its body and (unless nested) its attributes.
#[derive(Clone)]
pub struct ServerRequest {
    exchange: ServerWebExchange,
    codecs: Arc<HttpMessageCodecs>,
    attributes: Attributes,
    context_path: Arc<str>,
}

impl std::fmt::Debug for ServerRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {} {}", self.method(), self.path())
    }
}

/// The request headers. Spring: `ServerRequest.Headers`.
#[derive(Clone, Copy)]
pub struct Headers<'a>(&'a HttpHeaders);

impl<'a> Headers<'a> {
    /// Spring: `accept()` (empty when absent or invalid).
    pub fn accept(&self) -> Vec<MediaType> {
        self.0.get_accept().unwrap_or_default()
    }
    /// Spring: `acceptCharset()` (charset names in header order).
    pub fn accept_charset(&self) -> Vec<String> {
        self.0
            .get("Accept-Charset")
            .into_iter()
            .flatten()
            .flat_map(|v| v.split(','))
            .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
    /// Spring: `contentLength()`.
    pub fn content_length(&self) -> Option<u64> {
        self.0
            .get_first(HttpHeaders::CONTENT_LENGTH)
            .and_then(|v| v.trim().parse().ok())
    }
    /// Spring: `contentType()` (`None` when absent or invalid).
    pub fn content_type(&self) -> Option<MediaType> {
        self.0.get_content_type()
    }
    /// Spring: `header(name)` (empty when absent).
    pub fn header(&self, name: &str) -> Vec<String> {
        self.0.get(name).cloned().unwrap_or_default()
    }
    /// Spring: `firstHeader(name)`.
    pub fn first_header(&self, name: &str) -> Option<&'a str> {
        self.0.get_first(name)
    }
    /// Spring: `asHttpHeaders()`.
    pub fn as_http_headers(&self) -> &'a HttpHeaders {
        self.0
    }
}

/// One part of a `multipart/form-data` body. Spring: `Part` / `FormFieldPart` / `FilePart`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Spring: `name()`.
    pub name: String,
    /// Spring: `FilePart#filename()`.
    pub filename: Option<String>,
    /// Spring: `headers()`.
    pub headers: HttpHeaders,
    /// The content.
    pub content: Bytes,
}

impl Part {
    /// Spring: `FormFieldPart#value()` (the content as UTF-8 text) for a part without a file
    /// name.
    pub fn value(&self) -> Option<String> {
        if self.filename.is_some() {
            return None;
        }
        Some(String::from_utf8_lossy(&self.content).into_owned())
    }
}

impl ServerRequest {
    /// Spring: `new DefaultServerRequest(exchange, messageReaders)`.
    pub fn new(exchange: ServerWebExchange, codecs: Arc<HttpMessageCodecs>) -> Self {
        let context_path: Arc<str> = Arc::from(exchange.request().context_path());
        let attributes = exchange.attributes().clone();
        ServerRequest {
            exchange,
            codecs,
            attributes,
            context_path,
        }
    }

    /// A request over a mock request with the default codecs (tests). Spring:
    /// `MockServerRequest` / `new DefaultServerRequest(MockServerWebExchange.from(..), ..)`.
    pub fn from_mock(req: crate::exchange::ServerHttpRequest) -> Self {
        Self::new(
            ServerWebExchange::from(req),
            Arc::new(HttpMessageCodecs::with_defaults()),
        )
    }

    /// Spring: `exchange()`.
    pub fn exchange(&self) -> &ServerWebExchange {
        &self.exchange
    }
    /// The codecs used to read bodies. Spring: `messageReaders()`.
    pub fn codecs(&self) -> &Arc<HttpMessageCodecs> {
        &self.codecs
    }
    /// Spring: `method()`.
    pub fn method(&self) -> &HttpMethod {
        self.exchange.request().method()
    }
    /// Spring: `uri()`: the absolute URI (built from the `Host` header when the request line
    /// only has a path).
    pub fn uri(&self) -> String {
        let r = self.exchange.request();
        if r.scheme().is_some() {
            return r.uri().to_string();
        }
        let host = r.authority().unwrap_or("localhost");
        let q = r.query().map(|q| format!("?{q}")).unwrap_or_default();
        format!("http://{host}{}{q}", r.path())
    }
    /// Spring: `uriBuilder()`.
    pub fn uri_builder(&self) -> UriComponentsBuilder {
        UriComponentsBuilder::from_uri_string(&self.uri())
            .unwrap_or_else(|_| UriComponentsBuilder::from_path(self.path()))
    }
    /// Spring: `path()` (within the application, and within the nested route).
    pub fn path(&self) -> &str {
        let p = self.exchange.request().path();
        &p[self.context_path.len().min(p.len())..]
    }
    /// Spring: `requestPath().contextPath()`.
    pub fn context_path(&self) -> &str {
        &self.context_path
    }
    /// Spring: `requestPath().pathWithinApplication()`.
    pub fn path_container(&self) -> PathContainer {
        PathContainer::parse_path(self.path())
    }
    /// Spring: `headers()`.
    pub fn headers(&self) -> Headers<'_> {
        Headers(self.exchange.request().headers())
    }
    /// Spring: `cookies()`.
    pub fn cookies(&self) -> MultiValueMap {
        let mut m = MultiValueMap::new();
        for (k, v) in self.exchange.request().cookies() {
            m.add(k.clone(), v.clone());
        }
        m
    }
    /// Spring: `attributes()`.
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }
    /// Spring: `attribute(name)` with a typed view.
    pub fn attribute<T: std::any::Any + Send + Sync>(&self, name: &str) -> Option<Arc<T>> {
        self.attributes.get::<T>(name)
    }
    /// Spring: `queryParam(name)` (the first value; `""` for `?name`).
    pub fn query_param(&self, name: &str) -> Option<String> {
        self.exchange
            .request()
            .query_params()
            .get_first(name)
            .map(str::to_string)
    }
    /// Spring: `queryParams()`.
    pub fn query_params(&self) -> &MultiValueMap {
        self.exchange.request().query_params()
    }
    /// Spring: `pathVariables()`.
    pub fn path_variables(&self) -> HashMap<String, String> {
        self.attributes
            .get::<HashMap<String, String>>(URI_TEMPLATE_VARIABLES_ATTRIBUTE)
            .map(|m| (*m).clone())
            .unwrap_or_default()
    }
    /// Spring: `pathVariable(name)` (`IllegalArgumentException` when absent).
    pub fn path_variable(&self, name: &str) -> Result<String, HandlerError> {
        self.path_variables().remove(name).ok_or_else(|| {
            IllegalArgument::Argument(format!("No path variable with name \"{name}\" available"))
                .into()
        })
    }
    /// The pattern that matched (Spring: the `MATCHING_PATTERN_ATTRIBUTE`).
    pub fn matching_pattern(&self) -> Option<Arc<PathPattern>> {
        self.attributes
            .get::<PathPattern>(MATCHING_PATTERN_ATTRIBUTE)
    }

    /// A copy of this request with its own attribute map holding `extra` on top of the current
    /// entries. Spring: `ExtendedAttributesServerRequestWrapper`.
    pub(crate) fn with_extended_attributes(&self, extra: &Attributes) -> ServerRequest {
        let attrs = self.attributes.copy();
        for (k, v) in extra.snapshot() {
            attrs.put_shared(&k, v);
        }
        ServerRequest {
            attributes: attrs,
            ..self.clone()
        }
    }

    /// A nested request whose path starts after `matched` (raw value of the matched prefix).
    /// Spring: `NestedPathPatternServerRequestWrapper`.
    pub(crate) fn nested(&self, matched: &str, attrs: Attributes) -> ServerRequest {
        let mut cp = format!("{}{}", self.context_path, matched);
        if cp.ends_with('/') {
            cp.pop();
        }
        ServerRequest {
            attributes: attrs,
            context_path: Arc::from(cp.as_str()),
            ..self.clone()
        }
    }

    /// Takes the raw body. Spring: `body(BodyExtractors.toDataBuffers())`. The body can be read
    /// once; later calls see an empty body.
    pub fn body_stream(&self) -> BodyStream {
        self.exchange
            .request()
            .take_body()
            .unwrap_or_else(|| stream::empty().boxed())
    }

    /// Spring: `bodyToMono(String.class)`.
    pub async fn body_to_string(&self) -> Result<String, HandlerError> {
        self.body_to_mono::<String>().await
    }

    fn content_type(&self) -> Result<Option<MediaType>, HandlerError> {
        match self
            .exchange
            .request()
            .headers()
            .get_first(HttpHeaders::CONTENT_TYPE)
        {
            None => Ok(None),
            Some(v) => MediaType::parse_media_type(v).map(Some).map_err(|e| {
                Box::new(ResponseStatusException::unsupported_media_type(
                    &e.to_string(),
                )) as HandlerError
            }),
        }
    }

    /// Spring: `bodyToMono(Class)`: reads the whole body with the codec for its content type
    /// (no codec: `UnsupportedMediaTypeStatusException`; bad content:
    /// `ServerWebInputException`).
    pub async fn body_to_mono<T: DeserializeOwned + 'static>(&self) -> Result<T, HandlerError> {
        let ct = self.content_type()?;
        let kind = crate::sse::is_text_type::<T>();
        let codec = self
            .codecs
            .reader(
                kind,
                Some(
                    ct.as_ref()
                        .unwrap_or(&MediaType::application_octet_stream()),
                ),
            )
            .or_else(|| {
                if ct.is_none() {
                    self.codecs.reader(kind, None)
                } else {
                    None
                }
            })
            .cloned()
            .ok_or_else(|| unsupported(ct.as_ref()))?;
        let body = collect_body(self.body_stream()).await?;
        let input = if body.is_empty() && kind == BodyKind::Object {
            Bytes::from_static(b"null")
        } else {
            body
        };
        ultrafast_web::codec::read_value::<T>(codec.as_ref(), &input, ct.as_ref()).map_err(|e| {
            Box::new(ResponseStatusException::server_web_input(&format!(
                "Failed to read HTTP message: {e}"
            ))) as HandlerError
        })
    }

    /// Spring: `bodyToFlux(Class)`: a stream of items. JSON arrays give their elements,
    /// `application/x-ndjson` and text give one item per line, as the bytes arrive.
    pub fn body_to_flux<T: DeserializeOwned + Send + 'static>(
        &self,
    ) -> BoxStream<'static, Result<T, HandlerError>> {
        let ct = match self.content_type() {
            Ok(ct) => ct,
            Err(e) => return stream::once(async move { Err(e) }).boxed(),
        };
        let kind = crate::sse::is_text_type::<T>();
        let effective = ct
            .clone()
            .unwrap_or_else(MediaType::application_octet_stream);
        if self.codecs.reader(kind, Some(&effective)).is_none()
            && (ct.is_some() || self.codecs.reader(kind, None).is_none())
        {
            let e = unsupported(ct.as_ref());
            return stream::once(async move { Err(e) }).boxed();
        }
        decode_flux::<T>(self.body_stream(), ct)
    }

    /// Spring: `formData()` (`application/x-www-form-urlencoded`).
    pub async fn form_data(&self) -> Result<MultiValueMap, HandlerError> {
        let body = collect_body(self.body_stream()).await?;
        Ok(ultrafast_web::util::parse_query_string(
            &String::from_utf8_lossy(&body),
        ))
    }

    /// Spring: `multipartData()` (`multipart/form-data`), parts by name in body order.
    pub async fn multipart_data(&self) -> Result<Vec<Part>, HandlerError> {
        let ct = self.content_type()?.ok_or_else(|| unsupported(None))?;
        let boundary = ct
            .get_parameter("boundary")
            .map(|b| b.trim_matches('"').to_string())
            .ok_or_else(|| unsupported(Some(&ct)))?;
        let body = collect_body(self.body_stream()).await?;
        parse_multipart(&body, &boundary)
    }

    /// Spring: `checkNotModified(etag)`: `Some(304/412 response)` when the request's
    /// conditions say the resource is not modified, else `None`.
    pub fn check_not_modified_etag(&self, etag: &str) -> Option<ServerResponse> {
        self.check_not_modified_inner(Some(etag), crate::conditional::NO_LAST_MODIFIED)
    }

    /// Spring: `checkNotModified(lastModified)` (epoch milliseconds).
    pub fn check_not_modified_last_modified(&self, last_modified: u64) -> Option<ServerResponse> {
        self.check_not_modified_inner(None, last_modified as i64)
    }

    /// Spring: `checkNotModified(lastModified, etag)`.
    pub fn check_not_modified(&self, last_modified: u64, etag: &str) -> Option<ServerResponse> {
        self.check_not_modified_inner(Some(etag), last_modified as i64)
    }

    fn check_not_modified_inner(&self, etag: Option<&str>, lm: i64) -> Option<ServerResponse> {
        if self.exchange.check_not_modified(etag, lm) {
            let status = self
                .exchange
                .response()
                .status_code()
                .unwrap_or(ultrafast_web::HttpStatus::OK.into());
            let headers = self.exchange.response().headers();
            Some(
                ServerResponse::status(status)
                    .headers(|h| h.add_all(&headers))
                    .build(),
            )
        } else {
            None
        }
    }
}

fn unsupported(ct: Option<&MediaType>) -> HandlerError {
    let shown = ct
        .map(|c| c.to_string())
        .unwrap_or_else(|| "application/octet-stream".to_string());
    Box::new(ResponseStatusException::unsupported_media_type(&format!(
        "Content type '{shown}' not supported"
    )))
}

/// Splits a byte stream into lines as they arrive (`\n` or `\r\n`); the last line may lack a
/// terminator. Spring: `StringDecoder` with its default delimiters.
pub(crate) fn lines(body: BodyStream) -> BoxStream<'static, Result<String, HandlerError>> {
    let state = (body, Vec::<u8>::new(), false);
    stream::unfold(state, |(mut body, mut buf, mut done)| async move {
        loop {
            if let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let mut line: Vec<u8> = buf.drain(..=pos).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                let s = String::from_utf8_lossy(&line).into_owned();
                return Some((Ok(s), (body, buf, done)));
            }
            if done {
                if buf.is_empty() {
                    return None;
                }
                let s = String::from_utf8_lossy(&buf).into_owned();
                buf.clear();
                return Some((Ok(s), (body, buf, done)));
            }
            match body.next().await {
                Some(Ok(chunk)) => buf.extend_from_slice(&chunk),
                Some(Err(e)) => return Some((Err(e), (body, buf, true))),
                None => done = true,
            }
        }
    })
    .boxed()
}

/// Decodes a body into a stream of `T` by content type.
pub(crate) fn decode_flux<T: DeserializeOwned + Send + 'static>(
    body: BodyStream,
    ct: Option<MediaType>,
) -> BoxStream<'static, Result<T, HandlerError>> {
    let is = |t: &str, s: &str| {
        ct.as_ref()
            .is_some_and(|c| c.get_type() == t && c.get_subtype() == s)
    };
    if is("text", "event-stream") {
        let mut parser = crate::sse::SseParser::new();
        let events = stream::unfold((body, false), move |(mut body, done)| {
            let mut parser = std::mem::take(&mut parser);
            async move {
                if done {
                    return None;
                }
                let mut out = Vec::new();
                loop {
                    match body.next().await {
                        Some(Ok(chunk)) => {
                            out.extend(parser.feed(&chunk));
                            if !out.is_empty() {
                                return Some((out, (body, false)));
                            }
                        }
                        Some(Err(_)) | None => {
                            out.extend(parser.finish());
                            return Some((out, (body, true)));
                        }
                    }
                }
            }
        });
        return events
            .flat_map(stream::iter)
            .filter_map(|e| async move { e.data.map(|d| crate::sse::decode_text::<T>(&d)) })
            .boxed();
    }
    let text_item = crate::sse::is_text_type::<T>() == BodyKind::Text;
    let line_based = is("application", "x-ndjson")
        || is("application", "stream+json")
        || is("application", "jsonl")
        || (text_item && !ct.as_ref().is_some_and(is_json));
    if line_based {
        return lines(body)
            .filter(|l| {
                let keep = !matches!(l, Ok(s) if s.is_empty());
                async move { keep }
            })
            .map(move |l| {
                l.and_then(|s| {
                    if text_item {
                        crate::sse::decode_text::<T>(&s)
                    } else {
                        serde_json::from_str::<T>(&s).map_err(|e| input_error(&e))
                    }
                })
            })
            .boxed();
    }
    // JSON: an array gives its elements, a single value gives one item.
    stream::once(async move {
        let bytes = collect_body(body).await?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Vec::new());
        }
        let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| input_error(&e))?;
        let items = match v {
            serde_json::Value::Array(a) => a,
            other => vec![other],
        };
        items
            .into_iter()
            .map(|i| serde_json::from_value::<T>(i).map_err(|e| input_error(&e)))
            .collect::<Result<Vec<T>, HandlerError>>()
    })
    .flat_map(|r: Result<Vec<T>, HandlerError>| match r {
        Ok(v) => stream::iter(v.into_iter().map(Ok)).boxed(),
        Err(e) => stream::once(async move { Err(e) }).boxed(),
    })
    .boxed()
}

fn is_json(m: &MediaType) -> bool {
    m.get_subtype() == "json" || m.get_subtype().ends_with("+json")
}

fn input_error(e: &dyn std::fmt::Display) -> HandlerError {
    Box::new(ResponseStatusException::server_web_input(&format!(
        "Failed to read HTTP message: {e}"
    )))
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Parses a `multipart/form-data` body. Spring: `DefaultPartHttpMessageReader`.
pub(crate) fn parse_multipart(body: &[u8], boundary: &str) -> Result<Vec<Part>, HandlerError> {
    let delim = format!("--{boundary}");
    let delim = delim.as_bytes();
    let bad = || -> HandlerError {
        Box::new(ResponseStatusException::server_web_input(
            "Could not parse multipart body",
        ))
    };
    let mut pos = find(body, delim, 0).ok_or_else(bad)? + delim.len();
    let mut parts = Vec::new();
    loop {
        if body[pos..].starts_with(b"--") {
            break;
        }
        // Skip the line break after the delimiter.
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        } else if body[pos..].starts_with(b"\n") {
            pos += 1;
        }
        let header_end = find(body, b"\r\n\r\n", pos).ok_or_else(bad)?;
        let mut headers = HttpHeaders::new();
        for line in String::from_utf8_lossy(&body[pos..header_end]).split("\r\n") {
            if let Some((k, v)) = line.split_once(':') {
                headers.add(k.trim(), v.trim());
            }
        }
        let content_start = header_end + 4;
        let next = find(body, delim, content_start).ok_or_else(bad)?;
        let mut content_end = next;
        if content_end >= 2 && &body[content_end - 2..content_end] == b"\r\n" {
            content_end -= 2;
        }
        let disposition = headers
            .get_first("Content-Disposition")
            .unwrap_or_default()
            .to_string();
        let param = |name: &str| {
            disposition.split(';').map(str::trim).find_map(|p| {
                p.strip_prefix(&format!("{name}="))
                    .map(|v| v.trim_matches('"').to_string())
            })
        };
        parts.push(Part {
            name: param("name").unwrap_or_default(),
            filename: param("filename"),
            headers,
            content: Bytes::copy_from_slice(&body[content_start..content_end]),
        });
        pos = next + delim.len();
        if pos >= body.len() {
            break;
        }
    }
    Ok(parts)
}
