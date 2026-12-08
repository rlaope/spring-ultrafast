use std::sync::Arc;

use bytes::Bytes;
use ultrafast_context::{ApplicationContext, core::BoxError};
use ultrafast_tx::{
    PlatformTransactionManager, SharedTransactionManager, with_transaction_manager,
};
use ultrafast_webmvc::web::{HttpHeaders, HttpMethod, MediaType};
use ultrafast_webmvc::{Dispatcher, Request, Response, build_dispatcher};

use crate::{MatchError, ResultMatcher};

type PostProcessor = Box<dyn FnOnce(&mut Request) + Send>;
const FORM: &str = "application/x-www-form-urlencoded;charset=UTF-8";

/// Invalid arguments to Spring `MockHttpServletRequestBuilder`.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    /// Spring: the target must be a path or an HTTP(S) URI.
    #[error("expected an absolute path or an HTTP(S) URI: {0:?}")]
    InvalidTarget(String),
    /// An HTTP method unsupported by the wire protocol for Spring's `TestRestTemplate`.
    #[error("invalid HTTP method: {0:?}")]
    InvalidMethod(String),
    /// Spring: form fields cannot be combined with an explicit body.
    #[error("could not write form data with an existing body")]
    FormWithBody,
    /// Spring: form fields require a URL-encoded form media type.
    #[error("content type {0:?} is not compatible with application/x-www-form-urlencoded")]
    FormMediaType(String),
    /// The JSON equivalent of setting Spring's `content(...)` and `contentType(...)`.
    #[error("could not serialize JSON request body: {0}")]
    Json(#[from] serde_json::Error),
}

/// Spring: `MockMvcRequestBuilders.request(method, uri)`.
pub fn request(method: HttpMethod, uri: impl Into<String>) -> RequestBuilder {
    RequestBuilder {
        method,
        uri: uri.into(),
        headers: HttpHeaders::new(),
        body: None,
        query: Vec::new(),
        form: Vec::new(),
        processors: Vec::new(),
    }
}

/// Spring: `MockMvcRequestBuilders.get(uri)`.
pub fn get(uri: impl Into<String>) -> RequestBuilder {
    request(HttpMethod::GET, uri)
}

/// Spring: `MockMvcRequestBuilders.post(uri)`.
pub fn post(uri: impl Into<String>) -> RequestBuilder {
    request(HttpMethod::POST, uri)
}

/// An in-process HTTP request builder. Spring: `MockHttpServletRequestBuilder`.
#[must_use]
pub struct RequestBuilder {
    method: HttpMethod,
    uri: String,
    headers: HttpHeaders,
    body: Option<Bytes>,
    query: Vec<(String, String)>,
    form: Vec<(String, String)>,
    processors: Vec<PostProcessor>,
}

impl RequestBuilder {
    /// Spring: `header(name, value)`; repeated values are appended.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.add(name, value);
        self
    }

    /// Spring: `headers(HttpHeaders)`; existing values are preserved.
    pub fn headers(mut self, headers: &HttpHeaders) -> Self {
        self.headers.add_all(headers);
        self
    }

    /// Spring: `accept(String...)`; values are sent as one header line.
    pub fn accept(mut self, media_types: &[&str]) -> Self {
        self.headers
            .set(HttpHeaders::ACCEPT, media_types.join(", "));
        self
    }

    /// Spring: `contentType(String)`.
    pub fn content_type(mut self, media_type: impl Into<String>) -> Self {
        self.headers.set(HttpHeaders::CONTENT_TYPE, media_type);
        self
    }

    /// Spring: `cookie(...)`; use values already valid for the HTTP Cookie header.
    pub fn cookie(self, name: &str, value: &str) -> Self {
        self.header(HttpHeaders::COOKIE, format!("{name}={value}"))
    }

    /// Spring: `queryParam(name, value)`; repeated values are kept in order.
    pub fn query_param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((name.into(), value.into()));
        self
    }

    /// Spring: `queryParams(MultiValueMap)`, accepting an iterator of name-value pairs.
    pub fn query_params<K, V>(mut self, values: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<String>,
        V: Into<String>,
    {
        self.query
            .extend(values.into_iter().map(|(k, v)| (k.into(), v.into())));
        self
    }

    /// Spring: `formField(name, value)`; form data is written to the HTTP body.
    pub fn form_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.form.push((name.into(), value.into()));
        self
    }

    /// Spring: `formFields(MultiValueMap)`, accepting an iterator of name-value pairs.
    pub fn form_fields<K, V>(mut self, values: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<String>,
        V: Into<String>,
    {
        self.form
            .extend(values.into_iter().map(|(k, v)| (k.into(), v.into())));
        self
    }

    /// Spring: `content(byte[])`.
    pub fn content(mut self, body: impl Into<Bytes>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Spring: `content(...)` with JSON and `contentType(application/json)`.
    pub fn json(self, value: &impl serde::Serialize) -> Result<Self, RequestError> {
        Ok(self
            .content_type("application/json")
            .content(serde_json::to_vec(value)?))
    }

    /// Spring: `with(RequestPostProcessor)`; called in builder order.
    pub fn with(mut self, f: impl FnOnce(&mut Request) + Send + 'static) -> Self {
        self.processors.push(Box::new(f));
        self
    }

    /// Spring: `requestAttr(name, value)`.
    pub fn attribute<T: Send + Sync + 'static>(self, name: impl Into<String>, value: T) -> Self {
        let name = name.into();
        self.with(move |req| req.set_attribute(&name, value))
    }

    pub(crate) fn build_origin_relative(mut self) -> Result<Request, RequestError> {
        if !self.uri.starts_with('/') {
            return Err(RequestError::InvalidTarget(self.uri));
        }
        self.processors.clear();
        self.build()
    }

    /// Spring: `buildRequest`; also useful for inspecting a request before dispatch.
    pub fn build(mut self) -> Result<Request, RequestError> {
        let uri = self.uri.split('#').next().unwrap_or_default();
        let mut target = if uri.is_empty() {
            "/".into()
        } else if uri.starts_with('/') {
            encode_target(uri)
        } else {
            let (scheme, tail) = uri
                .split_once("://")
                .ok_or_else(|| RequestError::InvalidTarget(self.uri.clone()))?;
            if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
                return Err(RequestError::InvalidTarget(self.uri));
            }
            let pos = tail.find(['/', '?']).unwrap_or(tail.len());
            let (authority, target) = tail.split_at(pos);
            let parsed: http::Uri = format!(
                "{}://{authority}{}",
                scheme.to_ascii_lowercase(),
                encode_target(target)
            )
            .parse()
            .map_err(|_| RequestError::InvalidTarget(self.uri.clone()))?;
            if !matches!(parsed.scheme_str(), Some("http" | "https"))
                || parsed.authority().is_none()
            {
                return Err(RequestError::InvalidTarget(self.uri));
            }
            if let Some(authority) = parsed
                .authority()
                .filter(|_| !self.headers.contains_header("Host"))
            {
                self.headers.set("Host", authority.as_str());
            }
            parsed
                .path_and_query()
                .map_or("/", http::uri::PathAndQuery::as_str)
                .to_owned()
        };
        if !self.query.is_empty() {
            let query = self
                .query
                .iter()
                .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
                .collect::<Vec<_>>()
                .join("&");
            if !target.contains('?') {
                target.push('?');
            } else if !target.ends_with(['?', '&']) {
                target.push('&');
            }
            target.push_str(&query);
        }
        let body = if self.form.is_empty() {
            self.body.unwrap_or_default()
        } else {
            if self.body.is_some() {
                return Err(RequestError::FormWithBody);
            }
            if let Some(content_type) = self.headers.get_first(HttpHeaders::CONTENT_TYPE) {
                let valid = MediaType::parse_media_type(content_type).is_ok_and(|mt| {
                    mt.equals_type_and_subtype(&MediaType::application_form_urlencoded())
                        && mt
                            .get_parameter("charset")
                            .is_none_or(|c| c.eq_ignore_ascii_case("UTF-8"))
                });
                if !valid {
                    return Err(RequestError::FormMediaType(content_type.to_owned()));
                }
                if MediaType::parse_media_type(content_type)
                    .is_ok_and(|mt| mt.get_parameter("charset").is_none())
                {
                    self.headers.set(
                        HttpHeaders::CONTENT_TYPE,
                        format!("{content_type};charset=UTF-8"),
                    );
                }
            } else {
                self.headers.set(HttpHeaders::CONTENT_TYPE, FORM);
            }
            form_urlencoded::Serializer::new(String::new())
                .extend_pairs(self.form)
                .finish()
                .into()
        };
        let mut req = Request::new(self.method, &target, self.headers, body);
        for f in self.processors {
            f(&mut req);
        }
        Ok(req)
    }
}

fn encode_target(uri: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(uri.len());
    for b in uri.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~:/?@!$&'()*+,;=%".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn encode_component(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Spring: `org.springframework.test.web.servlet.MockMvc`, dispatching without a socket.
#[derive(Clone)]
pub struct MockMvc {
    dispatcher: Dispatcher,
    tm: Option<SharedTransactionManager>,
}

impl MockMvc {
    /// Spring: `MockMvcBuilders.standaloneSetup`, using a configured dispatcher.
    pub fn new(dispatcher: Dispatcher) -> Self {
        Self {
            dispatcher,
            tm: None,
        }
    }

    /// Spring: `MockMvcBuilders.webAppContextSetup`; no listener is needed.
    /// If present, the context's transaction manager is scoped to each request.
    pub fn from_context(ctx: &ApplicationContext) -> Result<Self, BoxError> {
        let mut mvc = Self::new(build_dispatcher(ctx, &ctx.get_environment())?);
        if !ctx
            .get_bean_names_for_type::<dyn PlatformTransactionManager>()
            .is_empty()
        {
            mvc.tm = Some(ctx.get_bean::<dyn PlatformTransactionManager>()?);
        }
        Ok(mvc)
    }

    /// Spring: `MockMvc.perform(RequestBuilder)`.
    pub async fn perform(&self, builder: RequestBuilder) -> Result<MvcResult, RequestError> {
        let request = builder.build()?;
        let target = request.query().map_or_else(
            || request.path().to_owned(),
            |q| format!("{}?{q}", request.path()),
        );
        let description = format!("{} {target}", request.method().name());
        let dispatch = self.dispatcher.dispatch(request);
        let response = match &self.tm {
            Some(tm) => with_transaction_manager(Arc::clone(tm), dispatch).await,
            None => dispatch.await,
        };
        Ok(MvcResult {
            response,
            description,
        })
    }
}

/// Spring: `ResultActions` plus the response part of `MvcResult`.
#[derive(Debug)]
pub struct MvcResult {
    response: Response,
    description: String,
}

impl MvcResult {
    /// Spring: `MvcResult.getResponse()`.
    pub fn response(&self) -> &Response {
        &self.response
    }

    /// Spring: `ResultActions.andExpect`; returns the first assertion error without panicking.
    pub fn try_expect(self, matcher: impl ResultMatcher) -> Result<Self, MatchError> {
        matcher
            .check(&self.response)
            .map_err(|e| MatchError::new(format!("{}: {e}", self.description)))?;
        Ok(self)
    }

    /// Spring: `ResultActions.andExpect`; panics at the test call site on mismatch.
    #[track_caller]
    pub fn and_expect(self, matcher: impl ResultMatcher) -> Self {
        match self.try_expect(matcher) {
            Ok(result) => result,
            Err(error) => panic!("{error}"),
        }
    }
}
