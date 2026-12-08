//! Request-scoped web support the PetClinic relies on, Spring-shaped:
//!
//! - [`WebRequest`]: a handler argument (`FromRequest`) holding the bound request parameters,
//!   the HTTP session, the input flash attributes and the resolved locale. Spring:
//!   `HttpServletRequest` + `Model` + `RequestContextUtils.getInputFlashMap`, with
//!   `LocaleChangeInterceptor` (`?lang=`) and `SessionLocaleResolver` (default English) applied
//!   when the argument is resolved.
//! - [`View`]: what a `#[controller]` method returns. Spring: a view name with its `Model`, or
//!   `"redirect:..."` with `RedirectAttributes` (query attributes and flash attributes). It
//!   renders through the `ViewResolver` bean (`crate::view`) and adds what the servlet
//!   container adds: `Content-Language`, the `JSESSIONID` cookie and URL rewriting
//!   (`;jsessionid=` while the session is new and not known from a cookie).
//! - The HTTP session store (Tomcat's `StandardManager`, in memory) with Spring's
//!   `SessionFlashMapManager` semantics.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use ultrafast_webmvc::web::{HttpHeaders, HttpStatus, MultiValueMap};
use ultrafast_webmvc::{
    FromRequest, HandlerError, IntoReply, Invocation, ModelAndView, Reply, ReplyBody, Request,
};

/// Spring's `SessionFlashMapManager` default flash map timeout (180 s).
const FLASH_MAP_TIMEOUT: Duration = Duration::from_secs(180);

/// Tomcat's default session timeout (30 min).
const SESSION_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// The session cookie name. Tomcat: `JSESSIONID`.
pub const SESSION_COOKIE: &str = "JSESSIONID";

/// Spring: `org.springframework.web.servlet.FlashMap`.
#[derive(Clone, Debug)]
struct FlashMap {
    target_path: String,
    attributes: Map<String, Value>,
    expires: Instant,
}

/// One HTTP session. Spring keeps the locale (`SessionLocaleResolver`) and the flash maps
/// (`SessionFlashMapManager`) in it.
#[derive(Clone, Debug)]
struct Session {
    locale: Option<String>,
    flash_maps: Vec<FlashMap>,
    last_access: Instant,
}

impl Session {
    fn new() -> Session {
        Session {
            locale: None,
            flash_maps: Vec::new(),
            last_access: Instant::now(),
        }
    }
}

/// In-memory session store. Tomcat: `StandardManager`.
struct SessionStore {
    sessions: Mutex<HashMap<String, Session>>,
}

static SESSIONS: LazyLock<SessionStore> = LazyLock::new(|| SessionStore {
    sessions: Mutex::new(HashMap::new()),
});

impl SessionStore {
    fn with<R>(&self, f: impl FnOnce(&mut HashMap<String, Session>) -> R) -> R {
        let mut guard = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        guard.retain(|_, s| now.duration_since(s.last_access) < SESSION_TIMEOUT);
        f(&mut guard)
    }
}

/// A new session id: 16 random bytes as 32 upper-case hex digits, like Tomcat's
/// `StandardSessionIdGenerator`.
fn new_session_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_err() {
        // No OS randomness: fall back to the clock (ids stay unique per process).
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        bytes.copy_from_slice(&nanos.to_be_bytes());
    }
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// The request's view of its session.
#[derive(Debug, Default)]
struct SessionState {
    /// The session id, when a session exists.
    id: Option<String>,
    /// Created while handling this request.
    created: bool,
    /// The request carried a `JSESSIONID` cookie (Tomcat then never rewrites URLs).
    from_cookie: bool,
}

impl SessionState {
    /// Spring: `request.getSession(true)`.
    fn get_or_create(&mut self) -> String {
        if let Some(id) = &self.id {
            return id.clone();
        }
        let id = new_session_id();
        SESSIONS.with(|m| m.insert(id.clone(), Session::new()));
        self.id = Some(id.clone());
        self.created = true;
        id
    }

    /// The `;jsessionid=...` suffix Tomcat's `encodeURL` adds, or `""`.
    fn url_suffix(&self) -> String {
        match &self.id {
            Some(id) if self.created && !self.from_cookie => format!(";jsessionid={id}"),
            _ => String::new(),
        }
    }
}

/// Tomcat: `Response#encodeURL` / `encodeRedirectURL`: inserts the path parameter before the
/// query string or fragment.
pub fn encode_url(url: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        return url.to_string();
    }
    let cut = url.find(['?', '#']).unwrap_or(url.len());
    format!("{}{}{}", &url[..cut], suffix, &url[cut..])
}

/// Spring `StringUtils.parseLocale` + `Locale#toLanguageTag` for the values `?lang=` takes
/// (`de`, `de_DE`, `pt-BR`). `None` for something that is not a locale.
pub fn parse_locale(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    let mut parts = v.split(['_', '-']);
    let lang = parts.next()?.to_ascii_lowercase();
    if lang.is_empty() || !lang.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    match parts.next() {
        Some(region) if !region.is_empty() => {
            if !region.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            Some(format!("{lang}-{}", region.to_ascii_uppercase()))
        }
        _ => Some(lang),
    }
}

/// The request parameters as the servlet API merges them: query string first, then an
/// `application/x-www-form-urlencoded` body.
fn request_parameters(req: &Request) -> MultiValueMap {
    let mut params = req.params().clone();
    let is_form = req
        .header(HttpHeaders::CONTENT_TYPE)
        .map(|ct| {
            ct.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        })
        .unwrap_or(false);
    if is_form && !req.body().is_empty() {
        for (k, v) in form_urlencoded::parse(req.body()) {
            params.add(k.into_owned(), v.into_owned());
        }
    }
    params
}

/// The decoded request path without path parameters (`;jsessionid=...`). Spring:
/// `UrlPathHelper#getOriginatingRequestUri` as `SessionFlashMapManager` matches it.
fn lookup_path(req: &Request) -> String {
    let without_params: String = req
        .path()
        .split('/')
        .map(|seg| seg.split(';').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("/");
    ultrafast_webmvc::web::util::uri_decode(&without_params).unwrap_or(without_params)
}

/// The request-scoped state a handler works with. Resolve it as a handler argument.
#[derive(Clone)]
pub struct WebRequest {
    request: Arc<Request>,
    params: Arc<MultiValueMap>,
    session: Arc<Mutex<SessionState>>,
    locale: String,
    flash: Map<String, Value>,
}

impl std::fmt::Debug for WebRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRequest")
            .field("path", &self.request.path())
            .field("locale", &self.locale)
            .finish()
    }
}

impl WebRequest {
    /// Builds the request state: session from the cookie, `LocaleChangeInterceptor` for
    /// `?lang=`, the locale from the session (default English), and the input flash map.
    pub fn from_request(req: Arc<Request>) -> WebRequest {
        let params = request_parameters(&req);
        let mut state = SessionState::default();
        if let Some(id) = req.cookie(SESSION_COOKIE) {
            state.from_cookie = true;
            let known = SESSIONS.with(|m| match m.get_mut(id) {
                Some(s) => {
                    s.last_access = Instant::now();
                    true
                }
                None => false,
            });
            if known {
                state.id = Some(id.to_string());
            }
        }
        // Spring: `LocaleChangeInterceptor#preHandle` with `paramName = "lang"`, storing the
        // locale through `SessionLocaleResolver#setLocale` (creates the session).
        if let Some(locale) = params.get_first("lang").and_then(parse_locale) {
            let id = state.get_or_create();
            SESSIONS.with(|m| {
                if let Some(s) = m.get_mut(&id) {
                    s.locale = Some(locale);
                }
            });
        }
        // Spring: `SessionLocaleResolver#resolveLocale` (`setDefaultLocale(Locale.ENGLISH)`).
        let locale = state
            .id
            .as_ref()
            .and_then(|id| SESSIONS.with(|m| m.get(id).and_then(|s| s.locale.clone())))
            .unwrap_or_else(|| "en".to_string());
        // Spring: `SessionFlashMapManager#retrieveAndUpdate`.
        let mut flash = Map::new();
        if let Some(id) = &state.id {
            let path = lookup_path(&req);
            SESSIONS.with(|m| {
                if let Some(s) = m.get_mut(id) {
                    let now = Instant::now();
                    s.flash_maps.retain(|f| f.expires > now);
                    if let Some(pos) = s.flash_maps.iter().position(|f| f.target_path == path) {
                        flash = s.flash_maps.remove(pos).attributes;
                    }
                }
            });
        }
        WebRequest {
            request: req,
            params: Arc::new(params),
            session: Arc::new(Mutex::new(state)),
            locale,
            flash,
        }
    }

    /// The request.
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// The bound parameters (query + form body).
    pub fn params(&self) -> &MultiValueMap {
        &self.params
    }

    /// Spring: `request.getParameter(name)`.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.get_first(name)
    }

    /// The locale as a language tag (`en`, `de`, `pt-BR`).
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// The language part of the locale, used for message bundles.
    pub fn lang(&self) -> &str {
        self.locale.split('-').next().unwrap_or("en")
    }

    /// Spring: returning a view name; the model starts with the input flash attributes.
    pub fn view(&self, name: &str) -> View {
        View {
            target: Target::Render {
                name: name.to_string(),
                model: self.flash.clone(),
            },
            status: None,
            web: self.clone(),
        }
    }

    /// Spring: returning `"redirect:" + url` (context relative).
    pub fn redirect(&self, url: &str) -> View {
        View {
            target: Target::Redirect {
                url: url.to_string(),
                query: Vec::new(),
                flash: Map::new(),
            },
            status: None,
            web: self.clone(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SessionState> {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The headers the servlet container adds to every rendered response or redirect:
    /// `Content-Language` (Spring's `DispatcherServlet#render` sets the locale) and the
    /// session cookie when the session was created by this request.
    fn container_headers(&self, reply: Reply) -> Reply {
        let mut reply = reply.with_header("Content-Language", self.locale.clone());
        let state = self.lock();
        if let (Some(id), true) = (&state.id, state.created) {
            reply = reply.with_header(
                "Set-Cookie",
                format!("{SESSION_COOKIE}={id}; Path=/; HttpOnly"),
            );
        }
        reply
    }

    /// The URL-rewriting suffix for links rendered in this response.
    pub fn url_suffix(&self) -> String {
        self.lock().url_suffix()
    }
}

impl FromRequest for WebRequest {
    fn from_request(inv: &Invocation) -> Result<Self, HandlerError> {
        Ok(WebRequest::from_request(inv.request.clone()))
    }
}

#[derive(Debug)]
enum Target {
    Render {
        name: String,
        model: Map<String, Value>,
    },
    Redirect {
        url: String,
        query: Vec<(String, String)>,
        flash: Map<String, Value>,
    },
}

/// A handler result: a rendered view or a redirect. Spring: a view name + `Model`, or
/// `"redirect:..."` + `RedirectAttributes`.
#[derive(Debug)]
pub struct View {
    target: Target,
    status: Option<HttpStatus>,
    web: WebRequest,
}

/// Model key of the request locale (read by the view resolver).
pub const MODEL_LOCALE: &str = "__locale";
/// Model key of the URL-rewriting suffix (`;jsessionid=...` or empty).
pub const MODEL_URL_SUFFIX: &str = "__url_suffix";

impl View {
    /// Spring: `Model#addAttribute(name, value)`; on a redirect,
    /// `RedirectAttributes#addAttribute` (appended as a query parameter).
    pub fn add_attribute(mut self, name: &str, value: impl Into<Value>) -> View {
        match &mut self.target {
            Target::Render { model, .. } => {
                model.insert(name.to_string(), value.into());
            }
            Target::Redirect { query, .. } => {
                let s = match value.into() {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                query.push((name.to_string(), s));
            }
        }
        self
    }

    /// Spring: `RedirectAttributes#addFlashAttribute(name, value)`. Ignored for a rendered
    /// view, as in Spring (flash attributes only survive a redirect).
    pub fn add_flash_attribute(mut self, name: &str, value: impl Into<Value>) -> View {
        if let Target::Redirect { flash, .. } = &mut self.target {
            flash.insert(name.to_string(), value.into());
        }
        self
    }

    /// Sets the response status (error pages).
    pub fn with_status(mut self, status: HttpStatus) -> View {
        self.status = Some(status);
        self
    }
}

impl IntoReply for View {
    fn into_reply(self) -> Result<Reply, HandlerError> {
        let web = self.web;
        match self.target {
            Target::Render { name, mut model } => {
                model.insert(MODEL_LOCALE.into(), Value::String(web.locale.clone()));
                model.insert(MODEL_URL_SUFFIX.into(), Value::String(web.url_suffix()));
                let mut mav = ModelAndView::new(&name);
                mav.model = model;
                let reply = Reply {
                    status: self.status.map(Into::into),
                    headers: HttpHeaders::new(),
                    body: ReplyBody::View(mav),
                };
                Ok(web.container_headers(reply))
            }
            Target::Redirect { url, query, flash } => {
                // Spring: `RedirectView#appendQueryProperties` (`URLEncoder` encoding).
                let mut target = url;
                if !query.is_empty() {
                    let encoded: Vec<String> = query
                        .iter()
                        .map(|(k, v)| {
                            format!(
                                "{}={}",
                                form_urlencoded::byte_serialize(k.as_bytes()).collect::<String>(),
                                form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>()
                            )
                        })
                        .collect();
                    let sep = if target.contains('?') { '&' } else { '?' };
                    target = format!("{target}{sep}{}", encoded.join("&"));
                }
                // Spring: `SessionFlashMapManager#saveOutputFlashMap` (creates the session).
                if !flash.is_empty() {
                    let id = web.lock().get_or_create();
                    let path = target.split(['?', '#']).next().unwrap_or("").to_string();
                    SESSIONS.with(|m| {
                        if let Some(s) = m.get_mut(&id) {
                            s.flash_maps.push(FlashMap {
                                target_path: path,
                                attributes: flash,
                                expires: Instant::now() + FLASH_MAP_TIMEOUT,
                            });
                        }
                    });
                }
                let location = encode_url(&target, &web.url_suffix());
                let reply = Reply::empty()
                    .with_status(HttpStatus::FOUND)
                    .with_header("Location", location);
                Ok(web.container_headers(reply))
            }
        }
    }
}

/// Thymeleaf's `th:text` escaping (markup-significant characters only).
pub fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Spring `HtmlUtils.htmlEscape` (HTML 4 named character references, `'` as `&#39;`), which
/// Spring's form field binding (`th:field`) applies to input values.
pub fn html_escape(s: &str) -> String {
    static ENTITIES: LazyLock<HashMap<u32, String>> = LazyLock::new(|| {
        crate::i18n::parse_properties(include_str!(
            "../resources/HtmlCharacterEntityReferences.properties"
        ))
        .into_iter()
        .filter_map(|(k, v)| k.trim().parse::<u32>().ok().map(|code| (code, v)))
        .collect()
    });
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match ENTITIES.get(&(c as u32)) {
            Some(name) => {
                out.push('&');
                out.push_str(name);
                out.push(';');
            }
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ultrafast_webmvc::web::HttpMethod;

    fn get_with_cookie(path: &str, id: &str) -> Arc<Request> {
        let mut headers = HttpHeaders::new();
        headers.add("Cookie", format!("{SESSION_COOKIE}={id}"));
        Arc::new(Request::new(
            HttpMethod::GET,
            path,
            headers,
            bytes::Bytes::new(),
        ))
    }

    #[test]
    fn url_rewriting_goes_before_the_query() {
        assert_eq!(
            encode_url("/owners?page=1", ";jsessionid=AB"),
            "/owners;jsessionid=AB?page=1"
        );
        assert_eq!(
            encode_url("6/edit", ";jsessionid=AB"),
            "6/edit;jsessionid=AB"
        );
        assert_eq!(encode_url("/x", ""), "/x");
    }

    #[test]
    fn html_escape_uses_named_references() {
        assert_eq!(
            html_escape("Zoë <b>&'\""),
            "Zo&euml; &lt;b&gt;&amp;&#39;&quot;"
        );
        assert_eq!(escape_text("Zoë <b>&'\""), "Zoë &lt;b&gt;&amp;&#39;&quot;");
    }

    #[test]
    fn locales_parse_like_spring() {
        assert_eq!(parse_locale("de").as_deref(), Some("de"));
        assert_eq!(parse_locale("pt_br").as_deref(), Some("pt-BR"));
        assert_eq!(parse_locale(""), None);
        assert_eq!(parse_locale("1x"), None);
    }

    #[test]
    fn session_ids_look_like_tomcat() {
        let id = new_session_id();
        assert_eq!(id.len(), 32);
        assert!(
            id.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        );
    }

    #[test]
    fn flash_redirect_creates_a_session_and_rewrites_the_location() {
        let web = WebRequest::from_request(Arc::new(Request::get("/owners/new")));
        let reply = web
            .redirect("/owners/11")
            .add_flash_attribute("message", "New Owner Created")
            .into_reply()
            .expect("reply");
        let location = reply
            .headers
            .get_first("Location")
            .expect("location")
            .to_string();
        assert!(location.starts_with("/owners/11;jsessionid="), "{location}");
        let id = location.rsplit('=').next().expect("id").to_string();
        let cookie = reply.headers.get_first("Set-Cookie").expect("cookie");
        assert_eq!(cookie, format!("JSESSIONID={id}; Path=/; HttpOnly"));
        // The next request with the cookie sees the flash attribute exactly once.
        let next = WebRequest::from_request(get_with_cookie("/owners/11", &id));
        assert_eq!(
            next.flash.get("message"),
            Some(&Value::from("New Owner Created"))
        );
        assert_eq!(next.url_suffix(), "");
        let again = WebRequest::from_request(get_with_cookie("/owners/11", &id));
        assert!(again.flash.is_empty());
    }
}
