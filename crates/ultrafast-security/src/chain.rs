use std::{collections::HashSet, future::Future, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use ultrafast_web::{
    CorsConfiguration, HttpHeaders, HttpMethod, PathContainer, PathPattern, PathPatternParser,
    util::parse_query_string,
};
use ultrafast_webmvc::{Request, Response};

use crate::{
    Access, Authentication, AuthenticationError, CsrfToken, JwtDecoder, JwtError,
    SecurityContextHolder, UsernamePasswordAuthentication,
    session::{SESSION_COOKIE, SessionData, Sessions, session_cookie},
};

#[derive(Debug, thiserror::Error)]
pub enum SecurityBuildError {
    #[error(
        "At least one mapping is required (for example, authorizeHttpRequests().anyRequest().authenticated())"
    )]
    NoAuthorizationRules,
    #[error("Can't configure request matchers after anyRequest")]
    AfterAnyRequest,
    #[error("invalid security path pattern: {0}")]
    Path(String),
    #[error("invalid security configuration: {0}")]
    Configuration(String),
}

/// Case-sensitive matching against the servlet path (without the context path or query).
pub struct RequestMatcher {
    path: Option<PathPattern>,
    method: Option<HttpMethod>,
}

impl RequestMatcher {
    pub fn any() -> Self {
        Self {
            path: None,
            method: None,
        }
    }
    pub fn path(pattern: &str) -> Result<Self, SecurityBuildError> {
        if !pattern.starts_with('/') {
            return Err(SecurityBuildError::Path("expected a leading '/'".into()));
        }
        let path = PathPatternParser::default()
            .parse(pattern)
            .map_err(|err| SecurityBuildError::Path(err.to_string()))?;
        Ok(Self {
            path: Some(path),
            method: None,
        })
    }
    pub fn method(mut self, method: HttpMethod) -> Self {
        self.method = Some(method);
        self
    }
    fn matches(&self, request: &Request, path: &PathContainer) -> bool {
        self.method
            .as_ref()
            .is_none_or(|method| request.method() == method)
            && self
                .path
                .as_ref()
                .is_none_or(|pattern| pattern.matches(path))
    }
}

#[derive(Default)]
pub struct AuthorizationRules {
    rules: Vec<(RequestMatcher, Access)>,
    any_request_configured: bool,
}

impl AuthorizationRules {
    pub fn request_matcher(
        mut self,
        matcher: RequestMatcher,
        access: Access,
    ) -> Result<Self, SecurityBuildError> {
        if self.any_request_configured {
            return Err(SecurityBuildError::AfterAnyRequest);
        }
        self.any_request_configured = matcher.path.is_none() && matcher.method.is_none();
        self.rules.push((matcher, access));
        Ok(self)
    }
    pub fn any_request(self, access: Access) -> Result<Self, SecurityBuildError> {
        self.request_matcher(RequestMatcher::any(), access)
    }

    fn allows(&self, request: &Request, authentication: Option<&Authentication>) -> bool {
        let path = PathContainer::parse_path(request.path());
        self.rules
            .iter()
            .find(|(matcher, _)| matcher.matches(request, &path))
            .is_some_and(|(_, rule)| rule.allows(authentication))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum FilterPosition {
    UsernamePasswordAuthentication,
    BearerTokenAuthentication,
    BasicAuthentication,
    Authorization,
}

/// A security failure that crosses the filter or method-invocation boundary.
#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("authentication required")]
    AuthenticationRequired,
    #[error("access denied")]
    AccessDenied,
    #[error("security service unavailable")]
    Unavailable,
    #[error("invalid security expression")]
    InvalidExpression,
}

#[derive(Default)]
pub struct FilterState {
    authentication: Option<Authentication>,
}

impl FilterState {
    pub fn authentication(&self) -> Option<&Authentication> {
        self.authentication.as_ref()
    }
    pub fn set_authentication(&mut self, authentication: Authentication) {
        self.authentication = Some(authentication);
    }
    pub fn clear_authentication(&mut self) {
        self.authentication = None;
    }
}

type FilterFn = dyn Fn(&mut Request, &mut FilterState) -> Result<(), SecurityError> + Send + Sync;

/// One filter per name in the selected chain, with servlet-style request access.
#[derive(Clone)]
pub struct OncePerRequestFilter {
    name: Arc<str>,
    apply: Arc<FilterFn>,
}

impl OncePerRequestFilter {
    pub fn new(
        name: impl Into<Arc<str>>,
        apply: impl Fn(&mut Request, &mut FilterState) -> Result<(), SecurityError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            apply: Arc::new(apply),
        }
    }
}

pub struct BasicLogin {
    realm: String,
}
impl Default for BasicLogin {
    fn default() -> Self {
        Self {
            realm: "Realm".into(),
        }
    }
}
impl BasicLogin {
    pub fn realm_name(mut self, realm: impl Into<String>) -> Self {
        self.realm = realm.into();
        self
    }
}

pub struct FormLogin {
    login: String,
    success: String,
    username: String,
    password: String,
}
impl Default for FormLogin {
    fn default() -> Self {
        Self {
            login: "/login".into(),
            success: "/".into(),
            username: "username".into(),
            password: "password".into(),
        }
    }
}
impl FormLogin {
    pub fn default_success_url(mut self, path: impl Into<String>) -> Self {
        self.success = path.into();
        self
    }
    pub fn username_parameter(mut self, name: impl Into<String>) -> Self {
        self.username = name.into();
        self
    }
    pub fn password_parameter(mut self, name: impl Into<String>) -> Self {
        self.password = name.into();
        self
    }
}

pub struct CsrfConfig {
    enabled: bool,
    ignoring: Vec<RequestMatcher>,
}
impl Default for CsrfConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ignoring: Vec::new(),
        }
    }
}
impl CsrfConfig {
    pub fn disable(mut self) -> Self {
        self.enabled = false;
        self
    }
    pub fn ignoring_request_matcher(mut self, matcher: RequestMatcher) -> Self {
        self.ignoring.push(matcher);
        self
    }
}

#[derive(Default)]
pub struct CorsConfig {
    configuration: Option<CorsConfiguration>,
}
impl CorsConfig {
    pub fn configuration(mut self, configuration: CorsConfiguration) -> Self {
        self.configuration = Some(configuration);
        self
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum SessionCreationPolicy {
    #[default]
    IfRequired,
    Stateless,
}

/// Native counterpart of the Java lambda DSL; the Java translator must lower to these calls.
#[derive(Default)]
pub struct HttpSecurity {
    matcher: Option<RequestMatcher>,
    rules: AuthorizationRules,
    form: Option<FormLogin>,
    basic: Option<BasicLogin>,
    jwt: Option<JwtDecoder>,
    authentication: Option<UsernamePasswordAuthentication>,
    csrf: CsrfConfig,
    cors: Option<CorsConfiguration>,
    custom: Vec<(FilterPosition, OncePerRequestFilter)>,
    session_policy: SessionCreationPolicy,
    secure_cookies: bool,
    context_path: String,
}

impl HttpSecurity {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn security_matcher(mut self, matcher: RequestMatcher) -> Self {
        self.matcher = Some(matcher);
        self
    }
    pub fn authorize_http_requests(
        mut self,
        configure: impl FnOnce(AuthorizationRules) -> Result<AuthorizationRules, SecurityBuildError>,
    ) -> Result<Self, SecurityBuildError> {
        self.rules = configure(self.rules)?;
        Ok(self)
    }
    pub fn form_login(mut self, configure: impl FnOnce(FormLogin) -> FormLogin) -> Self {
        self.form = Some(configure(self.form.unwrap_or_default()));
        self
    }
    pub fn http_basic(mut self, configure: impl FnOnce(BasicLogin) -> BasicLogin) -> Self {
        self.basic = Some(configure(self.basic.unwrap_or_default()));
        self
    }
    pub fn oauth2_resource_server_jwt(mut self, decoder: JwtDecoder) -> Self {
        self.jwt = Some(decoder);
        self
    }
    pub fn authentication_provider(mut self, provider: UsernamePasswordAuthentication) -> Self {
        self.authentication = Some(provider);
        self
    }
    pub fn csrf(mut self, configure: impl FnOnce(CsrfConfig) -> CsrfConfig) -> Self {
        self.csrf = configure(self.csrf);
        self
    }
    pub fn cors(mut self, configure: impl FnOnce(CorsConfig) -> CorsConfig) -> Self {
        self.cors = configure(CorsConfig {
            configuration: self.cors,
        })
        .configuration;
        self
    }
    pub fn add_filter_before(
        mut self,
        filter: OncePerRequestFilter,
        position: FilterPosition,
    ) -> Self {
        self.custom.push((position, filter));
        self
    }
    pub fn session_creation_policy(mut self, policy: SessionCreationPolicy) -> Self {
        self.session_policy = policy;
        self
    }
    pub fn secure_session_cookies(mut self, secure: bool) -> Self {
        self.secure_cookies = secure;
        self
    }
    pub fn servlet_context_path(mut self, path: impl Into<String>) -> Self {
        self.context_path = path.into();
        self
    }

    pub fn build(self) -> Result<SecurityFilterChain, SecurityBuildError> {
        if self.rules.rules.is_empty() {
            return Err(SecurityBuildError::NoAuthorizationRules);
        }
        if self
            .form
            .as_ref()
            .is_some_and(|form| !local_path(&form.success))
        {
            return Err(SecurityBuildError::Configuration(
                "default login success URL must be an application-relative path".into(),
            ));
        }
        if self.form.is_some() && self.authentication.is_none() {
            return Err(SecurityBuildError::Configuration(
                "form login requires an authentication provider".into(),
            ));
        }
        if self.session_policy == SessionCreationPolicy::Stateless
            && (self.form.is_some() || self.csrf.enabled)
        {
            return Err(SecurityBuildError::Configuration(
                "stateless session-backed CSRF or form login".into(),
            ));
        }
        if self.basic.as_ref().is_some_and(|basic| {
            !basic
                .realm
                .bytes()
                .all(|b| (32..127).contains(&b) && !matches!(b, b'"' | b'\\'))
        }) {
            return Err(SecurityBuildError::Configuration(
                "invalid HTTP Basic realm".into(),
            ));
        }
        if !self.context_path.is_empty()
            && (!local_path(&self.context_path)
                || self.context_path.ends_with('/')
                || self.context_path.contains([';', '?', '#', ' ']))
        {
            return Err(SecurityBuildError::Configuration(
                "invalid servlet context path".into(),
            ));
        }
        if let Some(cors) = &self.cors {
            cors.validate_allow_credentials()
                .and_then(|_| cors.validate_allow_private_network())
                .map_err(SecurityBuildError::Configuration)?;
        }
        Ok(SecurityFilterChain {
            config: self,
            sessions: Sessions::default(),
        })
    }
}

pub struct SecurityFilterChain {
    config: HttpSecurity,
    sessions: Sessions,
}

impl SecurityFilterChain {
    pub fn matches(&self, request: &Request) -> bool {
        self.config.matcher.as_ref().is_none_or(|matcher| {
            matcher.matches(request, &PathContainer::parse_path(request.path()))
        })
    }

    pub async fn handle<F: Future<Output = Response>>(
        &self,
        request: Request,
        next: impl FnOnce(Request) -> F,
    ) -> Response {
        self.handle_result(request, |request| async { Ok(next(request).await) })
            .await
    }

    pub async fn handle_result<F: Future<Output = Result<Response, SecurityError>>>(
        &self,
        mut request: Request,
        next: impl FnOnce(Request) -> F,
    ) -> Response {
        if !strict_path(request.path()) {
            return send_error(&request, &self.config.context_path, 400);
        }
        if !self.matches(&request) {
            let error = send_error(&request, &self.config.context_path, 500);
            return next(request).await.unwrap_or(error);
        }
        let cors_headers = match self
            .config
            .cors
            .as_ref()
            .map(|cors| crate::cors::process(&request, cors))
        {
            Some(Err(response)) => return *response,
            Some(Ok(headers)) => headers,
            None => Vec::new(),
        };
        if request.method() == &HttpMethod::OPTIONS
            && request.header("Origin").is_some()
            && request.header("Access-Control-Request-Method").is_some()
            && self.config.cors.is_some()
        {
            return crate::cors::apply(Response::new(), cors_headers);
        }
        let mut response = self.secure(&mut request, next).await;
        add_security_headers(&mut response);
        crate::cors::apply(response, cors_headers)
    }

    async fn secure<F: Future<Output = Result<Response, SecurityError>>>(
        &self,
        request: &mut Request,
        next: impl FnOnce(Request) -> F,
    ) -> Response {
        let cookie = request.cookie(SESSION_COOKIE);
        let loaded = if self.config.session_policy == SessionCreationPolicy::Stateless {
            None
        } else {
            self.sessions.load(cookie)
        };
        let session_id = loaded.as_ref().and(cookie).map(str::to_owned);
        let session = loaded.unwrap_or_default();
        let csrf = self
            .config
            .csrf
            .enabled
            .then(|| CsrfToken::new(session.csrf));
        if let Some(token) = &csrf {
            token.attach(request);
        }
        let mut state = FilterState {
            authentication: session.authentication,
        };
        let mut once = HashSet::new();
        let mut saved_request = None;
        let form_values = form_values(request);
        let path = &self.config.context_path;
        let mut rotated = false;

        let response = 'flow: {
            if let Some(csrf) = &csrf
                && self.requires_csrf(request)
            {
                let supplied = request
                    .header(CsrfToken::HEADER_NAME)
                    .or_else(|| request.param(CsrfToken::PARAMETER_NAME))
                    .or_else(|| form_values.as_ref()?.get_first(CsrfToken::PARAMETER_NAME));
                match csrf.verifies(supplied) {
                    Ok(true) => {}
                    Ok(false) => break 'flow send_error(request, path, 403),
                    Err(_) => break 'flow send_error(request, path, 503),
                }
            }
            if let Err(error) = self.custom(
                FilterPosition::UsernamePasswordAuthentication,
                request,
                &mut state,
                &mut once,
            ) {
                break 'flow self.translate(request, error, state.authentication());
            }
            if let Some(form) = &self.config.form
                && request.path() == form.login
            {
                if request.method() == &HttpMethod::GET {
                    break 'flow login_page(form, request, csrf.as_ref(), path);
                }
                if request.method() == &HttpMethod::POST {
                    let username = request
                        .param(&form.username)
                        .or_else(|| form_values.as_ref()?.get_first(&form.username))
                        .unwrap_or_default()
                        .trim();
                    let password = request
                        .param(&form.password)
                        .or_else(|| form_values.as_ref()?.get_first(&form.password))
                        .unwrap_or_default();
                    match self.password(username, password).await {
                        Ok(auth) => {
                            let Ok(id) = self.sessions.rotate(session_id.as_deref(), auth) else {
                                break 'flow send_error(request, path, 503);
                            };
                            let mut response =
                                redirect(path, session.saved.as_deref().unwrap_or(&form.success));
                            session_cookie(
                                &mut response,
                                &id,
                                self.config.secure_cookies,
                                cookie_path(path),
                            );
                            rotated = true;
                            break 'flow response;
                        }
                        Err(AuthenticationError::BadCredentials) => {
                            break 'flow redirect(path, "/login?error");
                        }
                        Err(_) => break 'flow send_error(request, path, 503),
                    }
                }
            }
            if let Err(error) = self.custom(
                FilterPosition::BearerTokenAuthentication,
                request,
                &mut state,
                &mut once,
            ) {
                break 'flow self.translate(request, error, state.authentication());
            }
            if let Some(jwt) = &self.config.jwt {
                match credential(request, "Bearer") {
                    Ok(Some(token)) => match jwt.authenticate(token) {
                        Ok(authentication) => state.set_authentication(authentication),
                        Err(error) => break 'flow bearer_failure(request, Some(&error), false),
                    },
                    Err(()) => {
                        break 'flow bearer_failure(request, Some(&JwtError::Malformed), false);
                    }
                    Ok(None) => {}
                }
            }
            if let Err(error) = self.custom(
                FilterPosition::BasicAuthentication,
                request,
                &mut state,
                &mut once,
            ) {
                break 'flow self.translate(request, error, state.authentication());
            }
            if let Some(basic) = &self.config.basic {
                let creds = credential(request, "Basic");
                if !matches!(creds, Ok(None)) {
                    let Some((username, password)) =
                        creds.ok().flatten().and_then(basic_credentials)
                    else {
                        break 'flow basic_failure(request, path, basic);
                    };
                    match self.password(&username, &password).await {
                        Ok(authentication) => state.set_authentication(authentication),
                        Err(AuthenticationError::BadCredentials) => {
                            break 'flow basic_failure(request, path, basic);
                        }
                        Err(_) => break 'flow send_error(request, path, 503),
                    }
                }
            }
            if let Err(error) = self.custom(
                FilterPosition::Authorization,
                request,
                &mut state,
                &mut once,
            ) {
                break 'flow self.translate(request, error, state.authentication());
            }
            if !self.config.rules.allows(request, state.authentication()) {
                if state.authentication().is_none()
                    && self.form_entry_point(request)
                    && request.method() == &HttpMethod::GET
                {
                    saved_request = Some(request.query().map_or_else(
                        || request.path().to_owned(),
                        |query| format!("{}?{query}", request.path()),
                    ));
                }
                break 'flow self.translate(
                    request,
                    SecurityError::AccessDenied,
                    state.authentication(),
                );
            }
            // Keep only exception-translation inputs when the downstream future takes ownership.
            let mut headers = HttpHeaders::new();
            for name in ["Accept", "X-Requested-With"] {
                if let Some(value) = request.header(name) {
                    headers.set(name, value);
                }
            }
            let error_request = Request::new(
                request.method().clone(),
                request.path(),
                headers,
                Default::default(),
            );
            let owned = std::mem::replace(request, Request::get("/"));
            match SecurityContextHolder::scope(state.authentication.clone(), async move {
                next(owned).await
            })
            .await
            {
                Ok(response) => response,
                Err(error) => self.translate(&error_request, error, state.authentication()),
            }
        };
        let mut response = response;
        let new_csrf = csrf
            .as_ref()
            .and_then(CsrfToken::stored)
            .filter(|new| session.csrf.as_ref() != Some(new));
        if !rotated && (new_csrf.is_some() || saved_request.is_some()) {
            match self
                .sessions
                .update(session_id.as_deref(), |data: &mut SessionData| {
                    if data.csrf.is_none() {
                        data.csrf = new_csrf;
                    }
                    if saved_request.is_some() {
                        data.saved = saved_request;
                    }
                }) {
                Ok(Some(id)) => session_cookie(
                    &mut response,
                    &id,
                    self.config.secure_cookies,
                    cookie_path(path),
                ),
                Ok(None) => {}
                Err(()) => {
                    response = empty(503);
                }
            }
        }
        response
    }

    fn requires_csrf(&self, request: &Request) -> bool {
        if matches!(
            request.method().name(),
            "GET" | "HEAD" | "TRACE" | "OPTIONS"
        ) {
            return false;
        }
        let path = PathContainer::parse_path(request.path());
        !self
            .config
            .csrf
            .ignoring
            .iter()
            .any(|ignore| ignore.matches(request, &path))
    }

    async fn password(
        &self,
        username: &str,
        password: &str,
    ) -> Result<Authentication, AuthenticationError> {
        let provider = self
            .config
            .authentication
            .as_ref()
            .ok_or(AuthenticationError::BadCredentials)?;
        provider.authenticate(username, password).await
    }

    fn custom<'a>(
        &'a self,
        position: FilterPosition,
        request: &mut Request,
        state: &mut FilterState,
        once: &mut HashSet<&'a str>,
    ) -> Result<(), SecurityError> {
        for (at, filter) in &self.config.custom {
            if *at == position && once.insert(&filter.name) {
                (filter.apply)(request, state)?;
            }
        }
        Ok(())
    }

    fn form_entry_point(&self, request: &Request) -> bool {
        self.config.form.is_some()
            && self.config.jwt.is_none()
            && (self.config.basic.is_none()
                || request
                    .header("Accept")
                    .is_some_and(|value| value.contains("text/html")))
    }

    fn translate(
        &self,
        request: &Request,
        error: SecurityError,
        authentication: Option<&Authentication>,
    ) -> Response {
        let path = &self.config.context_path;
        match error {
            SecurityError::Unavailable => send_error(request, path, 503),
            SecurityError::InvalidExpression => send_error(request, path, 500),
            SecurityError::AccessDenied if authentication.is_some() => {
                if self.config.jwt.is_some()
                    && authentication.is_some_and(|auth| auth.jwt_claims().is_some())
                {
                    bearer_failure(request, None, true)
                } else {
                    send_error(request, path, 403)
                }
            }
            _ if self.config.jwt.is_some() => bearer_failure(request, None, false),
            _ if self.form_entry_point(request) => redirect(path, "/login"),
            _ if self.config.basic.is_some() => self.config.basic.as_ref().map_or_else(
                || send_error(request, path, 403),
                |basic| basic_failure(request, path, basic),
            ),
            _ => send_error(request, path, 403),
        }
    }
}

/// Ordered chain selection. As in Spring, an unmatched chain does not run.
#[derive(Default)]
pub struct FilterChainProxy {
    chains: Vec<SecurityFilterChain>,
    ignoring: Vec<RequestMatcher>,
}
impl FilterChainProxy {
    pub fn new(chains: Vec<SecurityFilterChain>) -> Self {
        Self {
            chains,
            ignoring: Vec::new(),
        }
    }
    pub fn ignoring(mut self, matcher: RequestMatcher) -> Self {
        self.ignoring.push(matcher);
        self
    }
    pub async fn handle<F: Future<Output = Response>>(
        &self,
        request: Request,
        next: impl FnOnce(Request) -> F,
    ) -> Response {
        if !strict_path(request.path()) {
            return send_error(&request, "", 400);
        }
        let path = PathContainer::parse_path(request.path());
        if !self
            .ignoring
            .iter()
            .any(|matcher| matcher.matches(&request, &path))
            && let Some(chain) = self.chains.iter().find(|chain| chain.matches(&request))
        {
            return chain.handle(request, next).await;
        }
        SecurityContextHolder::scope(None, async { next(request).await }).await
    }
}

fn form_values(request: &Request) -> Option<ultrafast_web::MultiValueMap> {
    let media = request.header("Content-Type")?.split(';').next()?.trim();
    if !media.eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        return None;
    }
    std::str::from_utf8(request.body())
        .ok()
        .map(parse_query_string)
}

fn credential<'a>(request: &'a Request, scheme: &str) -> Result<Option<&'a str>, ()> {
    let Some(values) = request.headers().get("Authorization") else {
        return Ok(None);
    };
    let mut specific = values.iter().filter(|value| {
        value
            .split([' ', '\t'])
            .next()
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
    });
    let Some(value) = specific.next() else {
        return Ok(None);
    };
    if values.len() != 1 {
        return Err(());
    }
    let (_, token) = value.split_once(' ').ok_or(())?;
    if token.is_empty() || token.bytes().any(|b| b.is_ascii_whitespace() || b == b',') {
        return Err(());
    }
    Ok(Some(token))
}

fn basic_credentials(token: &str) -> Option<(String, String)> {
    let decoded = STANDARD.decode(token).ok()?;
    let decoded = String::from_utf8_lossy(&decoded);
    let (user, password) = decoded.split_once(':')?;
    Some((user.to_owned(), password.to_owned()))
}

fn basic_failure(request: &Request, path: &str, basic: &BasicLogin) -> Response {
    if request.header("X-Requested-With") == Some("XMLHttpRequest") {
        return empty(401);
    }
    let mut response = send_error(request, path, 401);
    response.set_header(
        "WWW-Authenticate",
        format!("Basic realm=\"{}\"", basic.realm),
    );
    response
}

fn bearer_failure(
    _request: &Request,
    error: Option<&JwtError>,
    insufficient_scope: bool,
) -> Response {
    let mut response = empty(if insufficient_scope { 403 } else { 401 });
    let uri = "https://tools.ietf.org/html/rfc6750#section-3.1";
    let value = if insufficient_scope {
        format!(
            "Bearer error=\"insufficient_scope\", error_description=\"The request requires higher privileges than provided by the access token.\", error_uri=\"{uri}\""
        )
    } else if let Some(error) = error {
        format!(
            "Bearer error=\"invalid_token\", error_description=\"{error}\", error_uri=\"{uri}\""
        )
    } else {
        "Bearer".into()
    };
    response.set_header("WWW-Authenticate", value);
    response
}

fn cookie_path(context_path: &str) -> &str {
    if context_path.is_empty() {
        "/"
    } else {
        context_path
    }
}
fn local_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.bytes().any(|b| b.is_ascii_control())
}

/// Validate a servlet path before security matcher evaluation.
pub fn strict_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    local_path(path)
        && !path.contains([';', '\0'])
        && !path.contains("//")
        && !["%2f", "%5c", "%25", "%2e", "%00", "%3b", "%0a", "%0d"]
            .iter()
            .any(|value| lower.contains(value))
        && !path.split('/').any(|part| matches!(part, "." | ".."))
}

fn empty(status: u16) -> Response {
    let mut response = Response::new();
    response.set_status(status);
    response
}

pub(crate) fn send_error(request: &Request, context_path: &str, status: u16) -> Response {
    let mut response = empty(status);
    let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let reason = match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    if request
        .header("Accept")
        .is_some_and(|value| value.contains("text/html"))
    {
        response.set_header("Content-Type", "text/html;charset=UTF-8");
        if request.method() != &HttpMethod::HEAD {
            response.set_body(format!("<html><body><h1>Whitelabel Error Page</h1><p>This application has no explicit mapping for /error, so you are seeing this as a fallback.</p><div id='created'>{timestamp}</div><div>There was an unexpected error (type={reason}, status={status}).</div></body></html>"));
        }
    } else {
        response.set_header("Content-Type", "application/json");
        if request.method() != &HttpMethod::HEAD {
            response.set_body(serde_json::json!({ "timestamp":timestamp, "status":status, "error":reason, "path":format!("{context_path}{}", request.path()) }).to_string());
        }
    }
    response
}

fn redirect(context: &str, location: &str) -> Response {
    let mut response = empty(302);
    response.set_header("Location", format!("{context}{location}"));
    response
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn login_page(
    form: &FormLogin,
    request: &Request,
    csrf: Option<&CsrfToken>,
    context: &str,
) -> Response {
    let mut response = Response::new();
    let hidden = match csrf.map(CsrfToken::value).transpose() {
        Ok(Some(value)) => format!("<input name=\"_csrf\" type=\"hidden\" value=\"{value}\">"),
        Ok(None) => String::new(),
        Err(_) => return send_error(request, context, 503),
    };
    let action = escape_html(&format!("{context}{}", form.login));
    let error = if request.param("error").is_some() {
        "<p>Bad credentials</p>"
    } else {
        ""
    };
    response.set_header("Content-Type", "text/html;charset=UTF-8");
    response.set_body(format!("<!DOCTYPE html><html><head><title>Please sign in</title></head><body>{error}<form method=\"post\" action=\"{action}\"><h1>Please sign in</h1><input name=\"{}\" autocomplete=\"username\" required><input type=\"password\" name=\"{}\" autocomplete=\"current-password\" required>{hidden}<button type=\"submit\">Sign in</button></form></body></html>", escape_html(&form.username), escape_html(&form.password)));
    response
}

/// Apply Spring Security's default headers without overwriting application headers.
pub fn add_security_headers(response: &mut Response) {
    for (name, value) in [
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        ("X-XSS-Protection", "0"),
        (
            "Cache-Control",
            "no-cache, no-store, max-age=0, must-revalidate",
        ),
        ("Pragma", "no-cache"),
        ("Expires", "0"),
    ] {
        if response.headers().get_first(name).is_none() {
            response.set_header(name, value);
        }
    }
}
