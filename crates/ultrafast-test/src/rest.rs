use std::net::SocketAddr;
use std::time::Duration;

use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeansError, ContextError, MapPropertySource,
};
use ultrafast_webmvc::{WebServer, server::CONTEXT_LOCAL_TRANSACTIONS_PROPERTY};

use crate::{RequestBuilder, RequestError, get};

/// Spring Boot: transport or startup errors for `TestRestTemplate` (not HTTP error statuses).
#[derive(Debug, thiserror::Error)]
pub enum RestTestError {
    /// Spring: an invalid test request.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// Spring: test paths are relative to the embedded server's root URI.
    #[error("expected an origin-relative path starting with '/': {0:?}")]
    InvalidPath(String),
    /// Spring: starting the test application's context failed.
    #[error(transparent)]
    Context(#[from] ContextError),
    /// Spring: a web server bean was not available in the test context.
    #[error(transparent)]
    Server(#[from] BeansError),
    /// Spring: the test web server has not bound a port.
    #[error("test web server is not listening")]
    NotListening,
    /// Spring: an HTTP transport error; 4xx/5xx responses are returned normally.
    #[error(transparent)]
    Transport(#[from] reqwest::Error),
}

/// Spring Boot: `TestRestTemplate` with `@SpringBootTest(webEnvironment = RANDOM_PORT)`.
/// Owns a real `WebServer` on loopback; 3xx/4xx/5xx responses are not converted to errors.
/// No redirects, cookie jar, system HTTP proxy, or external hosts are used automatically.
pub struct TestRestTemplate {
    context: Option<ApplicationContext>,
    client: reqwest::Client,
    addr: SocketAddr,
}

impl TestRestTemplate {
    /// Spring Boot: start the configured application on an OS-assigned port.
    /// Supply a web-enabled builder that installs the real `WebServer` (typically `application`
    /// or `scan`). The environment must belong to this test; the highest-priority test property
    /// source fixes `server.address` to `127.0.0.1` and `server.port` to `0`.
    /// Transaction managers are resolved in the test context, not the global registry.
    pub async fn start(mut builder: ApplicationContextBuilder) -> Result<Self, RestTestError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()?;
        builder
            .get_environment()
            .property_sources()
            .add_first(MapPropertySource::from_pairs(
                "ultrafast-test-random-port",
                [
                    ("server.address", "127.0.0.1"),
                    ("server.port", "0"),
                    (CONTEXT_LOCAL_TRANSACTIONS_PROPERTY, "true"),
                ],
            ));
        let context = builder.refresh_async().await?;
        let bound = context
            .get_bean::<WebServer>()
            .map_err(RestTestError::from)
            .and_then(|server| {
                server
                    .local_addr()
                    .filter(|address| address.ip().is_loopback() && address.port() != 0)
                    .ok_or(RestTestError::NotListening)
            });
        match bound {
            Ok(addr) => Ok(Self {
                context: Some(context),
                client,
                addr,
            }),
            Err(error) => {
                context.close_async().await;
                Err(error)
            }
        }
    }

    /// Spring Boot: `@LocalServerPort`, with the bound loopback address.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Spring Boot: `getForEntity(path, ...)`, returning a response for any status.
    pub async fn get(&self, path: &str) -> Result<reqwest::Response, RestTestError> {
        if !path.starts_with('/') {
            return Err(RestTestError::InvalidPath(path.to_owned()));
        }
        self.exchange(get(path)).await
    }

    /// Spring Boot: `exchange(...)`. Request post-processors and in-process attributes are not
    /// transferred over HTTP; headers, method, target and body are transferred.
    pub async fn exchange(
        &self,
        request: RequestBuilder,
    ) -> Result<reqwest::Response, RestTestError> {
        let request = request.build_origin_relative()?;
        let method = http::Method::from_bytes(request.method().name().as_bytes())
            .map_err(|_| RequestError::InvalidMethod(request.method().name().to_owned()))?;
        let mut url = format!("http://{}{}", self.addr, request.path());
        if let Some(query) = request.query() {
            url.push('?');
            url.push_str(query);
        }
        let mut outgoing = self
            .client
            .request(method, url)
            .body(request.body().clone());
        for (header, values) in request.headers().iter() {
            for value in values {
                outgoing = outgoing.header(header, value);
            }
        }
        Ok(outgoing.send().await?)
    }

    /// Spring: close the owned application context and wait for the listener to stop.
    pub async fn close(mut self) {
        if let Some(context) = self.context.take() {
            context.close_async().await;
        }
    }
}

impl Drop for TestRestTemplate {
    fn drop(&mut self) {
        if let Some(context) = self.context.take() {
            // Close on panic too. Prefer `close().await` to observe shutdown in tests.
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn_blocking(move || context.close());
            } else {
                context.close();
            }
        }
    }
}
