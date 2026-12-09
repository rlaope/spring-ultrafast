//! The request and response seen by handlers, interceptors and exception handlers.
//! Spring: `HttpServletRequest` / `HttpServletResponse` (the parts MVC uses).

use std::any::Any;
use std::collections::HashMap;
use std::sync::OnceLock;

use bytes::Bytes;
use ultrafast_web::util::{parse_cookie_header, parse_query_string};
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatusCode, MediaType, MultiValueMap};

/// An HTTP request. Spring: `HttpServletRequest` plus the MVC request attributes
/// (`URI_TEMPLATE_VARIABLES_ATTRIBUTE`, `PATH_WITHIN_HANDLER_MAPPING_ATTRIBUTE`, ...).
pub struct Request {
    method: HttpMethod,
    path: String,
    query: Option<String>,
    headers: HttpHeaders,
    body: Bytes,
    params: MultiValueMap,
    cookies: Vec<(String, String)>,
    pub(crate) path_variables: HashMap<String, String>,
    pub(crate) path_within_mapping: Option<String>,
    attributes: HashMap<String, Box<dyn Any + Send + Sync>>,
    resolved_locale: OnceLock<String>,
    new_session: OnceLock<(String, String)>,
    url_session: OnceLock<String>,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("query", &self.query)
            .field("headers", &self.headers)
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl Request {
    /// Builds a request from its parts. `uri` is the request target (`/path?query`).
    pub fn new(method: HttpMethod, uri: &str, headers: HttpHeaders, body: Bytes) -> Request {
        let (path, query) = match uri.split_once('?') {
            Some((p, q)) => (p.to_string(), Some(q.to_string())),
            None => (uri.to_string(), None),
        };
        let mut params = query.as_deref().map(parse_query_string).unwrap_or_default();
        if method == HttpMethod::POST
            && headers
                .get_first(HttpHeaders::CONTENT_TYPE)
                .and_then(|value| MediaType::parse_media_type(value).ok())
                .is_some_and(|ty| {
                    ty.get_type() == "application" && ty.get_subtype() == "x-www-form-urlencoded"
                })
        {
            // Tomcat exposes query values before form values of the same name.
            params.add_all(&parse_query_string(&String::from_utf8_lossy(&body)));
        }
        let cookies = headers
            .get(HttpHeaders::COOKIE)
            .map(|v| v.iter().flat_map(|h| parse_cookie_header(h)).collect())
            .unwrap_or_default();
        Request {
            method,
            path,
            query,
            headers,
            body,
            params,
            cookies,
            path_variables: HashMap::new(),
            path_within_mapping: None,
            attributes: HashMap::new(),
            resolved_locale: OnceLock::new(),
            new_session: OnceLock::new(),
            url_session: OnceLock::new(),
        }
    }

    /// A `GET` with no headers or body (tests).
    pub fn get(uri: &str) -> Request {
        Request::new(HttpMethod::GET, uri, HttpHeaders::new(), Bytes::new())
    }

    /// Spring: `getMethod`.
    pub fn method(&self) -> &HttpMethod {
        &self.method
    }
    /// Spring: `getRequestURI` (the raw path, still percent-encoded).
    pub fn path(&self) -> &str {
        &self.path
    }
    /// Spring: `getQueryString`.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }
    /// The request headers.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Replace MVC's header view with the matching saved servlet request's
    /// headers. The transport, request cookies and prior filters stay unchanged.
    pub fn use_saved_headers(&mut self, headers: HttpHeaders) {
        self.headers = headers;
    }
    /// Spring: `getHeader` (first value, case-insensitive name).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get_first(name)
    }
    /// Locale selected by the servlet's LocaleResolver, as a BCP 47 language tag.
    pub fn resolved_locale(&self) -> Option<&str> {
        self.resolved_locale.get().map(String::as_str)
    }
    /// Publish the handler's locale without mutating the client's `Accept-Language`.
    pub fn set_resolved_locale(&self, language_tag: String) {
        let _ = self.resolved_locale.set(language_tag);
    }
    /// A session created during the current dispatch, including its response cookie.
    pub fn new_session(&self) -> Option<(&str, &str)> {
        self.new_session
            .get()
            .map(|(id, cookie)| (id.as_str(), cookie.as_str()))
    }
    /// Publish the new servlet session before a handler runs; survive response error handling.
    pub fn set_new_session(&self, id: String, cookie: String) {
        let _ = self.new_session.set((id, cookie));
    }
    /// A session identifier encoded by the servlet into a path parameter.
    pub fn requested_url_session(&self) -> Option<&str> {
        self.path
            .split('/')
            .flat_map(|segment| segment.split(';').skip(1))
            .filter_map(|parameter| parameter.strip_prefix("jsessionid="))
            .find(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    }
    /// Record an existing, validated URL-tracked session when no cookie was sent.
    pub fn track_url_session(&self, id: &str) {
        let _ = self.url_session.set(id.to_owned());
    }
    /// The ID to encode into new links until a session cookie comes back.
    pub fn url_session(&self) -> Option<&str> {
        self.new_session()
            .map(|(id, _)| id)
            .or_else(|| self.url_session.get().map(String::as_str))
    }
    /// The raw body.
    pub fn body(&self) -> &Bytes {
        &self.body
    }
    /// Spring: `getParameter` (first decoded query parameter).
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.get_first(name)
    }
    /// Spring: `getParameterValues`.
    pub fn param_values(&self, name: &str) -> Option<&Vec<String>> {
        self.params.get(name)
    }
    /// Spring: `getParameterMap`.
    pub fn params(&self) -> &MultiValueMap {
        &self.params
    }
    /// Spring: `getCookies` by name (first match).
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.cookies
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    /// The decoded URI template variables of the matched mapping. Spring:
    /// `HandlerMapping.URI_TEMPLATE_VARIABLES_ATTRIBUTE`.
    pub fn path_variable(&self, name: &str) -> Option<&str> {
        self.path_variables.get(name).map(String::as_str)
    }
    /// All URI template variables.
    pub fn path_variables(&self) -> &HashMap<String, String> {
        &self.path_variables
    }
    /// Spring: `HandlerMapping.PATH_WITHIN_HANDLER_MAPPING_ATTRIBUTE`.
    pub fn path_within_handler_mapping(&self) -> Option<&str> {
        self.path_within_mapping.as_deref()
    }
    /// Spring: `getContentType` parsed. `Err` when the header is present but malformed.
    pub fn content_type(&self) -> Result<Option<MediaType>, String> {
        match self.header(HttpHeaders::CONTENT_TYPE) {
            None => Ok(None),
            Some(v) if v.trim().is_empty() => Ok(None),
            Some(v) => MediaType::parse_media_type(v)
                .map(Some)
                .map_err(|e| e.to_string()),
        }
    }
    /// Spring: `setAttribute`.
    pub fn set_attribute<T: Any + Send + Sync>(&mut self, name: &str, value: T) {
        self.attributes.insert(name.to_string(), Box::new(value));
    }
    /// Spring: `getAttribute`.
    pub fn attribute<T: Any + Send + Sync>(&self, name: &str) -> Option<&T> {
        self.attributes.get(name).and_then(|v| v.downcast_ref())
    }
}

/// An HTTP response under construction. Spring: `HttpServletResponse`.
#[derive(Clone, Debug)]
pub struct Response {
    status: HttpStatusCode,
    headers: HttpHeaders,
    body: Bytes,
    mvc_error: bool,
    default_error: bool,
}

impl Default for Response {
    fn default() -> Self {
        Response {
            status: HttpStatusCode::from(200u16),
            headers: HttpHeaders::new(),
            body: Bytes::new(),
            mvc_error: false,
            default_error: false,
        }
    }
}

impl Response {
    /// A `200` with no headers or body.
    pub fn new() -> Response {
        Response::default()
    }
    /// Spring: `getStatus`.
    pub fn status(&self) -> HttpStatusCode {
        self.status
    }
    /// Spring: `setStatus`.
    pub fn set_status(&mut self, status: impl Into<HttpStatusCode>) {
        self.status = status.into();
    }
    /// The response headers.
    pub fn headers(&self) -> &HttpHeaders {
        &self.headers
    }
    /// Mutable response headers.
    pub fn headers_mut(&mut self) -> &mut HttpHeaders {
        &mut self.headers
    }
    /// Spring: `setHeader`.
    pub fn set_header(&mut self, name: &str, value: impl Into<String>) {
        self.headers.set(name, value);
    }
    /// Whether MVC resolved a framework exception into this response.
    pub fn is_mvc_error(&self) -> bool {
        self.mvc_error
    }
    /// Whether dispatcher fallback (rather than a controller/advice reply) produced this response.
    pub fn is_default_error(&self) -> bool {
        self.default_error
    }
    pub(crate) fn mark_default_error(&mut self) {
        self.default_error = true;
    }
    pub(crate) fn mark_mvc_error(&mut self) {
        self.mvc_error = true;
    }
    /// The body written so far.
    pub fn body(&self) -> &Bytes {
        &self.body
    }
    /// Replaces the body.
    pub fn set_body(&mut self, body: impl Into<Bytes>) {
        self.body = body.into();
    }
    /// The body as UTF-8 text (tests).
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// Clears status, body and headers except those in `keep` (Spring: `response.reset()`
    /// keeps nothing; MVC keeps headers set by interceptors when resolving exceptions).
    pub(crate) fn reset_body(&mut self) {
        self.mvc_error = false;
        self.default_error = false;
        self.body = Bytes::new();
        self.headers.remove(HttpHeaders::CONTENT_TYPE);
        self.headers.remove(HttpHeaders::CONTENT_LENGTH);
    }
}
