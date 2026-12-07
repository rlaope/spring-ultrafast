//! Fluent HTTP client. Spring: `org.springframework.web.client.RestClient`.
//!
//! ```no_run
//! # async fn demo() -> Result<(), ultrafast_web::client::RestClientError> {
//! use ultrafast_web::client::RestClient;
//! let client = RestClient::builder().base_url("http://localhost:8080").build();
//! let greeting: String = client.get().uri("/hello?name={n}", &["Rust"]).retrieve().body().await?;
//! # Ok(()) }
//! ```
//!
//! Spring's `RestClient` blocks; this one is `async` (tokio + `reqwest`). Bodies go through the
//! same [`HttpMessageCodecs`] as the server side, so a custom codec works for both.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::codec::{BodyKind, HttpMessageCodecs, write_value};
use crate::http::{HttpHeaders, HttpMethod, HttpStatusCode, MediaType, ResponseEntity};
use crate::uri::{UriComponentsBuilder, encode_strict};

/// A client error. Spring: `RestClientException` / `RestClientResponseException`.
#[derive(Debug, thiserror::Error)]
pub enum RestClientError {
    /// Spring: `HttpClientErrorException` / `HttpServerErrorException` (4xx / 5xx from
    /// `retrieve()` without a status handler).
    #[error("{status} {reason}: \"{body}\"")]
    Response {
        /// Status code.
        status: u16,
        /// Reason phrase.
        reason: String,
        /// Response headers.
        headers: HttpHeaders,
        /// Response body as text.
        body: String,
    },
    /// Spring: `ResourceAccessException` (I/O failure).
    #[error("ResourceAccessException: {0}")]
    Io(String),
    /// Spring: `RestClientException` (codec or URI problem).
    #[error("RestClientException: {0}")]
    Client(String),
}

/// Spring: `RestClient.Builder`.
#[derive(Default)]
pub struct RestClientBuilder {
    base_url: Option<String>,
    default_headers: HttpHeaders,
    codecs: Option<HttpMessageCodecs>,
}

impl RestClientBuilder {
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
    /// Spring: `messageConverters(..)`.
    pub fn codecs(mut self, codecs: HttpMessageCodecs) -> Self {
        self.codecs = Some(codecs);
        self
    }
    /// Spring: `build`.
    pub fn build(self) -> RestClient {
        RestClient {
            http: reqwest::Client::new(),
            base_url: self.base_url,
            default_headers: self.default_headers,
            codecs: self.codecs.unwrap_or_default(),
        }
    }
}

/// Spring: `org.springframework.web.client.RestClient`.
#[derive(Clone)]
pub struct RestClient {
    http: reqwest::Client,
    base_url: Option<String>,
    default_headers: HttpHeaders,
    codecs: HttpMessageCodecs,
}

impl RestClient {
    /// Spring: `RestClient.create()`.
    pub fn create() -> RestClient {
        Self::builder().build()
    }
    /// Spring: `RestClient.create(baseUrl)`.
    pub fn create_with(base_url: &str) -> RestClient {
        Self::builder().base_url(base_url).build()
    }
    /// Spring: `RestClient.builder()`.
    pub fn builder() -> RestClientBuilder {
        RestClientBuilder::default()
    }
    /// Spring: `method(HttpMethod)`.
    pub fn method(&self, method: HttpMethod) -> RequestSpec {
        RequestSpec {
            client: self.clone(),
            method,
            uri: String::new(),
            headers: self.default_headers.clone(),
            body: None,
        }
    }
    /// Spring: `get()`.
    pub fn get(&self) -> RequestSpec {
        self.method(HttpMethod::GET)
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
}

/// Spring: `RestClient.RequestBodyUriSpec`.
pub struct RequestSpec {
    client: RestClient,
    method: HttpMethod,
    uri: String,
    headers: HttpHeaders,
    body: Option<Result<Vec<u8>, String>>,
}

impl RequestSpec {
    /// Spring: `uri(String, Object...)`: positional `{var}` values are strictly encoded.
    pub fn uri(mut self, template: &str, vars: &[&str]) -> Self {
        let mut it = vars.iter();
        let mut out = String::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}') else {
                break;
            };
            out.push_str(&rest[..start]);
            match it.next() {
                Some(v) => out.push_str(&encode_strict(v)),
                None => out.push_str(&rest[start..start + end + 1]),
            }
            rest = &rest[start + end + 1..];
        }
        out.push_str(rest);
        self.uri = out;
        self
    }
    /// Spring: `uri(Function<UriBuilder, URI>)` with a prepared builder.
    pub fn uri_builder(mut self, b: &UriComponentsBuilder) -> Self {
        self.uri = b.to_uri_string();
        self
    }
    /// Spring: `header`.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.add(name, value);
        self
    }
    /// Spring: `accept`.
    pub fn accept(mut self, types: &[MediaType]) -> Self {
        let v = types
            .iter()
            .map(MediaType::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        self.headers.set(HttpHeaders::ACCEPT, v);
        self
    }
    /// Spring: `contentType`.
    pub fn content_type(mut self, mt: &MediaType) -> Self {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `body(Object)`: encoded with the codec for the content type (JSON by default).
    pub fn body<T: Serialize + ?Sized>(mut self, value: &T) -> Self {
        let ct = self
            .headers
            .get_content_type()
            .unwrap_or_else(MediaType::application_json);
        if !self.headers.contains_header(HttpHeaders::CONTENT_TYPE) {
            self.headers.set_content_type(&ct);
        }
        let encoded = match self.client.codecs.writer(BodyKind::Object, &ct) {
            Some(c) => write_value(c.as_ref(), value, &ct).map_err(|e| e.to_string()),
            None => Err(format!("No HttpMessageConverter for {ct}")),
        };
        self.body = Some(encoded);
        self
    }
    /// Spring: `retrieve()`.
    pub fn retrieve(self) -> ResponseSpec {
        ResponseSpec { req: self }
    }

    async fn send(
        self,
    ) -> Result<(HttpStatusCode, HttpHeaders, Vec<u8>, RestClient), RestClientError> {
        let url = match &self.client.base_url {
            Some(base) if !self.uri.contains("://") => format!("{base}{}", self.uri),
            _ => self.uri.clone(),
        };
        let method = reqwest::Method::from_bytes(self.method.name().as_bytes())
            .map_err(|e| RestClientError::Client(e.to_string()))?;
        let mut rb = self.client.http.request(method, &url);
        for (k, vs) in self.headers.iter() {
            for v in vs {
                rb = rb.header(k, v);
            }
        }
        if let Some(body) = self.body {
            rb = rb.body(body.map_err(RestClientError::Client)?);
        }
        let resp = rb
            .send()
            .await
            .map_err(|e| RestClientError::Io(e.to_string()))?;
        let status = HttpStatusCode(resp.status().as_u16());
        let mut headers = HttpHeaders::new();
        for (k, v) in resp.headers() {
            headers.add(
                k.as_str(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            );
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| RestClientError::Io(e.to_string()))?
            .to_vec();
        Ok((status, headers, bytes, self.client))
    }
}

/// Spring: `RestClient.ResponseSpec`.
pub struct ResponseSpec {
    req: RequestSpec,
}

impl ResponseSpec {
    /// Spring: `toEntity(Class)`: 4xx/5xx become [`RestClientError::Response`].
    pub async fn to_entity<T: DeserializeOwned>(
        self,
    ) -> Result<ResponseEntity<T>, RestClientError> {
        let (status, headers, bytes, client) = self.req.send().await?;
        if status.is_error() {
            return Err(RestClientError::Response {
                status: status.value(),
                reason: status
                    .status()
                    .map(|s| s.reason_phrase().to_string())
                    .unwrap_or_default(),
                headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        let body = if bytes.is_empty() {
            None
        } else {
            let ct = headers.get_content_type();
            let kind = if std::any::type_name::<T>() == std::any::type_name::<String>() {
                BodyKind::Text
            } else {
                BodyKind::Object
            };
            Some(
                client
                    .codecs
                    .read::<T>(kind, &bytes, ct.as_ref())
                    .map_err(|e| RestClientError::Client(e.to_string()))?,
            )
        };
        Ok(ResponseEntity::new(body, headers, status))
    }

    /// Spring: `body(Class)`.
    pub async fn body<T: DeserializeOwned>(self) -> Result<T, RestClientError> {
        let e = self.to_entity::<T>().await?;
        let (_, _, body) = e.into_parts();
        body.ok_or_else(|| RestClientError::Client("empty response body".into()))
    }

    /// Spring: `toBodilessEntity()`.
    pub async fn to_bodiless_entity(self) -> Result<ResponseEntity<()>, RestClientError> {
        let (status, headers, bytes, _) = self.req.send().await?;
        if status.is_error() {
            return Err(RestClientError::Response {
                status: status.value(),
                reason: status
                    .status()
                    .map(|s| s.reason_phrase().to_string())
                    .unwrap_or_default(),
                headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        Ok(ResponseEntity::new(None, headers, status))
    }
}
