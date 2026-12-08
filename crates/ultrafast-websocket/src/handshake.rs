//! The HTTP handshake. Spring: `ServerHttpRequest`/`ServerHttpResponse` (the parts used here),
//! `HandshakeInterceptor`, `HandshakeInterceptorChain`, `OriginHandshakeInterceptor`,
//! `HandshakeHandler`, `AbstractHandshakeHandler`/`DefaultHandshakeHandler` and
//! `RequestUpgradeStrategy`.

use std::sync::{Arc, Mutex};

use ultrafast_messaging::{Principal, SessionAttributes};
use ultrafast_web::{CorsConfiguration, HttpHeaders, HttpMethod, HttpStatus, UriComponentsBuilder};

use crate::handler::{BoxError, WebSocketHandler};
use crate::message::{WebSocketExtension, WebSocketHttpHeaders};

/// The handshake request. Spring: `ServerHttpRequest` (`ServletServerHttpRequest`).
#[derive(Clone, Debug)]
pub struct ServerHttpRequest {
    /// Request method.
    pub method: HttpMethod,
    /// Path and query (`/ws?x=1`).
    pub uri: String,
    /// Request headers.
    pub headers: HttpHeaders,
    /// Scheme the server was reached with (`http`).
    pub scheme: String,
    /// Server name (from `Host`, without the port). Spring: `getServerName`.
    pub server_name: String,
    /// Server port (from `Host`, else the scheme's default). Spring: `getServerPort`.
    pub server_port: i32,
    /// Authenticated user, if a filter established one. Spring: `getPrincipal`.
    pub principal: Option<Arc<dyn Principal>>,
}

impl ServerHttpRequest {
    /// A request; `server_name`/`server_port` come from the `Host` header.
    pub fn new(method: HttpMethod, uri: &str, headers: HttpHeaders) -> Self {
        let scheme = "http".to_string();
        let (server_name, server_port) =
            split_host(headers.get_first("Host").unwrap_or("localhost"));
        ServerHttpRequest {
            method,
            uri: uri.to_string(),
            headers,
            scheme,
            server_name,
            server_port,
            principal: None,
        }
    }

    /// The request path (without query).
    pub fn path(&self) -> &str {
        self.uri.split('?').next().unwrap_or("/")
    }

    /// Spring: `HttpHeaders#getOrigin`.
    pub fn origin(&self) -> Option<&str> {
        self.headers.get_first(HttpHeaders::ORIGIN)
    }
}

/// Splits a `Host` value into name and port (`80` when absent). Handles `[::1]:8080`.
fn split_host(host: &str) -> (String, i32) {
    let host = host.trim();
    if let Some(rest) = host.strip_prefix('[') {
        if let Some((name, after)) = rest.split_once(']') {
            let port = after
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .unwrap_or(80);
            return (name.to_string(), port);
        }
    }
    match host.rsplit_once(':') {
        Some((n, p)) => (n.to_string(), p.parse().unwrap_or(80)),
        None => (host.to_string(), 80),
    }
}

/// The handshake response: status, headers and an optional body (a rejected handshake).
#[derive(Clone, Debug, Default)]
pub struct ServerHttpResponse {
    /// `None` until something sets it (Spring's servlet default `200`).
    pub status: Option<HttpStatus>,
    /// Response headers.
    pub headers: HttpHeaders,
    /// Response body.
    pub body: Vec<u8>,
}

impl ServerHttpResponse {
    /// An empty response.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setStatusCode`.
    pub fn set_status_code(&mut self, status: HttpStatus) {
        self.status = Some(status);
    }

    /// The status, `200` when unset.
    pub fn get_status(&self) -> u16 {
        self.status.map(|s| s.value()).unwrap_or(200)
    }
}

/// Spring: `WebUtils.isSameOrigin`: scheme, host and port (with default ports for
/// `http`/`ws` 80 and `https`/`wss` 443) of `Origin` equal those of the request.
pub fn is_same_origin(request: &ServerHttpRequest) -> bool {
    let Some(origin) = request.origin() else {
        return true;
    };
    let Ok(b) = UriComponentsBuilder::from_uri_string(origin) else {
        return false;
    };
    let url = b.build();
    fn port(scheme: Option<&str>, port: i32) -> i32 {
        if port == -1 {
            match scheme {
                Some("http") | Some("ws") => 80,
                Some("https") | Some("wss") => 443,
                _ => port,
            }
        } else {
            port
        }
    }
    Some(request.scheme.as_str()) == url.get_scheme()
        && Some(request.server_name.as_str()) == url.get_host()
        && port(Some(&request.scheme), request.server_port)
            == port(url.get_scheme(), url.get_port())
}

/// Spring: `org.springframework.web.socket.server.HandshakeInterceptor`.
pub trait HandshakeInterceptor: Send + Sync {
    /// Spring: `beforeHandshake`: `false` stops the handshake (set the response status).
    fn before_handshake(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        handler: &Arc<dyn WebSocketHandler>,
        attributes: &SessionAttributes,
    ) -> Result<bool, BoxError>;

    /// Spring: `afterHandshake`.
    fn after_handshake(
        &self,
        _request: &ServerHttpRequest,
        _response: &mut ServerHttpResponse,
        _handler: &Arc<dyn WebSocketHandler>,
        _error: Option<&BoxError>,
    ) {
    }
}

/// Spring: `org.springframework.web.socket.server.support.HandshakeInterceptorChain`.
pub struct HandshakeInterceptorChain {
    interceptors: Vec<Arc<dyn HandshakeInterceptor>>,
    handler: Arc<dyn WebSocketHandler>,
    index: Mutex<isize>,
}

impl HandshakeInterceptorChain {
    /// A chain for `handler`.
    pub fn new(
        interceptors: Vec<Arc<dyn HandshakeInterceptor>>,
        handler: Arc<dyn WebSocketHandler>,
    ) -> Self {
        HandshakeInterceptorChain {
            interceptors,
            handler,
            index: Mutex::new(-1),
        }
    }

    /// Spring: `applyBeforeHandshake`: stops at the first `false`, then calls
    /// `afterHandshake` on the interceptors that already returned `true`, in reverse.
    pub fn apply_before_handshake(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        attributes: &SessionAttributes,
    ) -> Result<bool, BoxError> {
        for (i, interceptor) in self.interceptors.iter().enumerate() {
            if !interceptor.before_handshake(request, response, &self.handler, attributes)? {
                self.apply_after_handshake(request, response, None);
                return Ok(false);
            }
            *self.index.lock().unwrap_or_else(|e| e.into_inner()) = i as isize;
        }
        Ok(true)
    }

    /// Spring: `applyAfterHandshake`.
    pub fn apply_after_handshake(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        error: Option<&BoxError>,
    ) {
        let index = *self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut i = index;
        while i >= 0 {
            self.interceptors[i as usize].after_handshake(request, response, &self.handler, error);
            i -= 1;
        }
    }
}

/// Spring: `org.springframework.web.socket.server.support.OriginHandshakeInterceptor`: rejects
/// cross-origin handshakes whose `Origin` is not allowed with `403`. Same-origin requests
/// and requests without `Origin` always pass.
pub struct OriginHandshakeInterceptor {
    cors: Mutex<CorsConfiguration>,
}

impl Default for OriginHandshakeInterceptor {
    fn default() -> Self {
        OriginHandshakeInterceptor {
            cors: Mutex::new(CorsConfiguration::new()),
        }
    }
}

impl OriginHandshakeInterceptor {
    /// Spring: `new OriginHandshakeInterceptor()` (no cross-origin request allowed).
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `new OriginHandshakeInterceptor(allowedOrigins)`: `None` is Spring's `null`
    /// (`IllegalArgumentException`).
    pub fn with_allowed_origins(allowed: Option<Vec<&str>>) -> Result<Self, String> {
        let i = Self::new();
        i.set_allowed_origins(allowed)?;
        Ok(i)
    }

    /// Spring: `setAllowedOrigins`.
    pub fn set_allowed_origins(&self, allowed: Option<Vec<&str>>) -> Result<(), String> {
        let allowed =
            allowed.ok_or_else(|| "Allowed origins Collection must not be null".to_string())?;
        self.cors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_allowed_origins(Some(allowed));
        Ok(())
    }

    /// Spring: `setAllowedOriginPatterns`.
    pub fn set_allowed_origin_patterns(&self, patterns: Vec<&str>) {
        self.cors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_allowed_origin_patterns(Some(patterns));
    }

    /// Spring: `getAllowedOrigins`.
    pub fn get_allowed_origins(&self) -> Vec<String> {
        self.cors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_allowed_origins()
            .map(<[String]>::to_vec)
            .unwrap_or_default()
    }
}

impl HandshakeInterceptor for OriginHandshakeInterceptor {
    fn before_handshake(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        _handler: &Arc<dyn WebSocketHandler>,
        _attributes: &SessionAttributes,
    ) -> Result<bool, BoxError> {
        let allowed = || {
            self.cors
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .check_origin(request.origin())
                .ok()
                .flatten()
                .is_some()
        };
        if !is_same_origin(request) && !allowed() {
            response.set_status_code(HttpStatus::FORBIDDEN);
            return Ok(false);
        }
        Ok(true)
    }
}

/// What the handshake negotiated; handed to the [`RequestUpgradeStrategy`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upgrade {
    /// The selected sub-protocol.
    pub sub_protocol: Option<String>,
    /// The accepted extensions.
    pub extensions: Vec<WebSocketExtension>,
}

/// Spring: `org.springframework.web.socket.server.RequestUpgradeStrategy`: performs the
/// protocol switch once the handshake is validated.
pub trait RequestUpgradeStrategy: Send + Sync {
    /// Spring: `getSupportedVersions`.
    fn get_supported_versions(&self) -> Vec<String> {
        vec!["13".to_string()]
    }
    /// Spring: `getSupportedExtensions`.
    fn get_supported_extensions(&self, _request: &ServerHttpRequest) -> Vec<WebSocketExtension> {
        Vec::new()
    }
    /// Spring: `upgrade`.
    fn upgrade(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        upgrade: &Upgrade,
        user: Option<Arc<dyn Principal>>,
        handler: &Arc<dyn WebSocketHandler>,
        attributes: &SessionAttributes,
    ) -> Result<(), BoxError>;
}

/// Spring: `AbstractHandshakeHandler` / `DefaultHandshakeHandler`: validates the upgrade
/// request (method, `Upgrade`, `Connection`, key, version), selects a sub-protocol and the
/// extensions, then delegates to the [`RequestUpgradeStrategy`].
pub struct DefaultHandshakeHandler {
    strategy: Arc<dyn RequestUpgradeStrategy>,
    supported_protocols: Vec<String>,
}

impl DefaultHandshakeHandler {
    /// Spring: `new DefaultHandshakeHandler(upgradeStrategy)`.
    pub fn new(strategy: Arc<dyn RequestUpgradeStrategy>) -> Self {
        DefaultHandshakeHandler {
            strategy,
            supported_protocols: Vec::new(),
        }
    }

    /// Spring: `setSupportedProtocols` (matched case-insensitively).
    pub fn set_supported_protocols(&mut self, protocols: &[&str]) {
        self.supported_protocols = protocols.iter().map(|p| p.to_lowercase()).collect();
    }

    /// Spring: `getSupportedProtocols`.
    pub fn get_supported_protocols(&self) -> &[String] {
        &self.supported_protocols
    }

    /// Spring: `selectProtocol`: the first requested protocol the handler or this handshake
    /// handler supports.
    pub fn select_protocol(
        &self,
        requested: &[String],
        handler: &Arc<dyn WebSocketHandler>,
    ) -> Option<String> {
        let handler_protocols: Vec<String> = handler.get_sub_protocols();
        requested
            .iter()
            .find(|p| {
                let lower = p.to_lowercase();
                handler_protocols.contains(&lower) || self.supported_protocols.contains(&lower)
            })
            .cloned()
    }

    /// Spring: `doHandshake`: `Ok(false)` with the response describing the rejection.
    pub fn do_handshake(
        &self,
        request: &ServerHttpRequest,
        response: &mut ServerHttpResponse,
        handler: &Arc<dyn WebSocketHandler>,
        attributes: &SessionAttributes,
    ) -> Result<bool, BoxError> {
        let headers = WebSocketHttpHeaders(request.headers.clone());
        if request.method != HttpMethod::GET {
            response.set_status_code(HttpStatus::METHOD_NOT_ALLOWED);
            response.headers.set("Allow", "GET");
            return Ok(false);
        }
        if !headers
            .get_upgrade()
            .is_some_and(|u| u.eq_ignore_ascii_case("WebSocket"))
        {
            response.set_status_code(HttpStatus::BAD_REQUEST);
            response.body = b"Can \"Upgrade\" only to \"WebSocket\".".to_vec();
            return Ok(false);
        }
        if !headers
            .get_connection()
            .iter()
            .any(|c| c.eq_ignore_ascii_case("upgrade"))
        {
            response.set_status_code(HttpStatus::BAD_REQUEST);
            response.body = b"\"Connection\" must be \"upgrade\".".to_vec();
            return Ok(false);
        }
        if headers.get_sec_websocket_key().is_none() {
            response.set_status_code(HttpStatus::BAD_REQUEST);
            return Ok(false);
        }
        let versions = self.strategy.get_supported_versions();
        let version = headers.get_sec_websocket_version();
        if !versions
            .iter()
            .any(|v| Some(v.trim()) == version.as_deref())
        {
            response.set_status_code(HttpStatus::UPGRADE_REQUIRED);
            response.headers.set(
                WebSocketHttpHeaders::SEC_WEBSOCKET_VERSION,
                versions.join(","),
            );
            return Ok(false);
        }
        let sub_protocol = self.select_protocol(&headers.get_sec_websocket_protocol(), handler);
        let supported = self.strategy.get_supported_extensions(request);
        let extensions = headers
            .get_sec_websocket_extensions()
            .into_iter()
            .filter(|e| supported.contains(e))
            .collect();
        let upgrade = Upgrade {
            sub_protocol,
            extensions,
        };
        self.strategy.upgrade(
            request,
            response,
            &upgrade,
            request.principal.clone(),
            handler,
            attributes,
        )?;
        Ok(true)
    }
}
