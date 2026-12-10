//! Bounded translated `HttpSecurity` policy construction and servlet dispatch.

pub use ultrafast_security::{add_security_headers, cors as http_cors};
use ultrafast_translate::runtime::{Field, Heap, JavaResult, Thrown, Value};
use ultrafast_web::{PathContainer, PathPattern, PathPatternParser};

use crate::{
    authentication,
    servlet::{self, Terminal},
};

const HTTP: &str = "org.springframework.security.config.annotation.web.builders.HttpSecurity";
const HTTP_BUILDER: &str = "org.springframework.security.config.annotation.web.HttpSecurityBuilder";
const SECURITY_BUILDER: &str =
    "org.springframework.security.config.annotation.AbstractSecurityBuilder";
const CONFIGURER: &str =
    "org.springframework.security.config.annotation.web.configurers.AbstractHttpConfigurer";
const AUTH_REGISTRY: &str = "org.springframework.security.config.annotation.web.configurers.AuthorizeHttpRequestsConfigurer.AuthorizationManagerRequestMatcherRegistry";
const AUTH_URL: &str = "org.springframework.security.config.annotation.web.configurers.AuthorizeHttpRequestsConfigurer.AuthorizedUrl";
const REGISTRY: &str =
    "org.springframework.security.config.annotation.web.AbstractRequestMatcherRegistry";
const WEB: &str = "org.springframework.security.config.annotation.web.builders.WebSecurity";
const WEB_REGISTRY: &str = "org.springframework.security.config.annotation.web.builders.WebSecurity.IgnoredRequestConfigurer";
const WEB_CUSTOMIZER: &str =
    "org.springframework.security.config.annotation.web.configuration.WebSecurityCustomizer";
const CHAIN: &str = "org.springframework.security.web.SecurityFilterChain";
const DEFAULT_CHAIN: &str = "org.springframework.security.web.DefaultSecurityFilterChain";
const FILTER_POSITION: &str =
    "org.springframework.security.web.authentication.UsernamePasswordAuthenticationFilter";
const ONCE: &str = "org.springframework.web.filter.OncePerRequestFilter";
const CUSTOMIZE: &str = "customize(java.lang.Object)";
const WEB_CUSTOMIZE: &str =
    "customize(org.springframework.security.config.annotation.web.builders.WebSecurity)";
const SESSION_POLICY: &str = "org.springframework.security.config.http.SessionCreationPolicy";
const STATELESS_KEY: &str =
    "org.springframework.security.config.http.SessionCreationPolicy#STATELESS";
const AUTH_EXCEPTION: &str = "org.springframework.security.core.AuthenticationException";
const INSUFFICIENT: &str =
    "org.springframework.security.authentication.InsufficientAuthenticationException";
const DENIED: &str = "org.springframework.security.access.AccessDeniedException";
const AUTHORIZATION_DENIED: &str =
    "org.springframework.security.authorization.AuthorizationDeniedException";
const ENTRY_POINT: &str = "org.springframework.security.web.AuthenticationEntryPoint";
const DENIED_HANDLER: &str = "org.springframework.security.web.access.AccessDeniedHandler";
const COMMENCE: &str = "commence(jakarta.servlet.http.HttpServletRequest,jakarta.servlet.http.HttpServletResponse,org.springframework.security.core.AuthenticationException)";
const HANDLE_DENIED: &str = "handle(jakarta.servlet.http.HttpServletRequest,jakarta.servlet.http.HttpServletResponse,org.springframework.security.access.AccessDeniedException)";
const MATCHERS: &str = "requestMatchers(org.springframework.http.HttpMethod,java.lang.String[])";

#[derive(Clone, Copy)]
enum Access {
    Permit,
    Deny,
    Authenticated,
}

struct Matcher {
    method: Option<String>,
    path: Option<PathPattern>,
}

impl Matcher {
    fn matches(&self, method: &str, path: &PathContainer) -> bool {
        self.method
            .as_deref()
            .is_none_or(|configured| configured == method)
            && self
                .path
                .as_ref()
                .is_none_or(|configured| configured.matches(path))
    }
}

struct Http {
    // Spring Web configuration applies CSRF and logout by default. The oracle
    // supports only chains that explicitly disable both, and no form login.
    enabled: [bool; 6],
    configurers: [Value; 6],
    stateless: bool,
    errors: ErrorHandlers,
    registry: Value,
    any: bool,
    pending: bool,
    rules: Vec<(Matcher, Access)>,
    filters: Vec<Value>,
    built: bool,
}

#[derive(Clone, Copy)]
struct ErrorHandlers {
    entry_point: Value,
    denied: Value,
}

impl ErrorHandlers {
    fn trace(self, visit: &mut dyn FnMut(Value)) {
        visit(self.entry_point);
        visit(self.denied);
    }
}

const IMPLICIT_ERRORS: ErrorHandlers = ErrorHandlers {
    entry_point: Value::Null,
    denied: Value::Null,
};

struct Policy {
    rules: Vec<(Matcher, Access)>,
    filters: Vec<Value>,
    errors: ErrorHandlers,
    stateless: bool,
    cors: bool,
}

struct Web {
    ignoring: Value,
    ignored: Vec<Matcher>,
}

#[derive(Clone, Copy)]
struct Configurer {
    owner: Value,
    index: usize,
}

struct Url {
    registry: Value,
    matchers: Vec<Matcher>,
}

const CONFIGURERS: [&str; 6] = [
    "org.springframework.security.config.annotation.web.configurers.CsrfConfigurer",
    "org.springframework.security.config.annotation.web.configurers.FormLoginConfigurer",
    "org.springframework.security.config.annotation.web.configurers.LogoutConfigurer",
    "org.springframework.security.config.annotation.web.configurers.SessionManagementConfigurer",
    "org.springframework.security.config.annotation.web.configurers.ExceptionHandlingConfigurer",
    "org.springframework.security.config.annotation.web.configurers.CorsConfigurer",
];

pub fn types(heap: &mut Heap) {
    heap.set_parents(HTTP, &[SECURITY_BUILDER, HTTP_BUILDER]);
    heap.set_parents(AUTH_REGISTRY, &[REGISTRY]);
    heap.set_parents(WEB_REGISTRY, &[REGISTRY]);
    heap.set_parents(DEFAULT_CHAIN, &["java.lang.Object", CHAIN]);
    for class in CONFIGURERS {
        heap.set_parents(class, &[CONFIGURER]);
    }
    heap.register_virtual(CONFIGURER, "disable()", disable);
    heap.register_virtual(AUTH_REGISTRY, MATCHERS, request_matchers);
    heap.register_virtual(WEB_REGISTRY, MATCHERS, request_matchers);
    heap.register_virtual(AUTH_REGISTRY, "anyRequest()", any_request);
    heap.register_virtual(HTTP, "build()", build);
    heap.set_parents(WEB_CUSTOMIZER, &["java.lang.Object"]);
    heap.set_parents(ENTRY_POINT, &["java.lang.Object"]);
    heap.set_parents(DENIED_HANDLER, &["java.lang.Object"]);
    heap.set_parents(SESSION_POLICY, &["java.lang.Enum"]);
    heap.set_parents(AUTH_EXCEPTION, &["java.lang.RuntimeException"]);
    heap.set_parents(INSUFFICIENT, &[AUTH_EXCEPTION]);
    heap.set_parents(DENIED, &["java.lang.RuntimeException"]);
    heap.set_parents(AUTHORIZATION_DENIED, &[DENIED]);
    heap.set_parents(
        "org.springframework.security.config.annotation.AlreadyBuiltException",
        &["java.lang.IllegalStateException"],
    );
}

pub fn new_http(heap: &mut Heap) -> JavaResult {
    types(heap);
    let http = heap.object(HTTP, &[]);
    let registry = heap.object(AUTH_REGISTRY, &[]);
    heap.set_native_traced(registry, http, |value, visit| visit(*value))?;
    heap.set_native_traced(
        http,
        Http {
            enabled: [true, false, true, false, false, false],
            configurers: [Value::Null; 6],
            stateless: false,
            errors: IMPLICIT_ERRORS,
            registry,
            any: false,
            pending: false,
            rules: Vec::new(),
            filters: Vec::new(),
            built: false,
        },
        |state, visit| {
            visit(state.registry);
            state.errors.trace(visit);
            state.configurers.into_iter().for_each(&mut *visit);
            state.filters.iter().copied().for_each(visit);
        },
    )?;
    Ok(http)
}

pub fn new_web(heap: &mut Heap, customizer: Value) -> JavaResult {
    types(heap);
    let web = heap.object(WEB, &[]);
    let ignoring = heap.object(WEB_REGISTRY, &[]);
    heap.set_native_traced(ignoring, web, |value, visit| visit(*value))?;
    heap.set_native_traced(
        web,
        Web {
            ignoring,
            ignored: Vec::new(),
        },
        |state, visit| visit(state.ignoring),
    )?;
    if customizer != Value::Null {
        heap.invoke_virtual(customizer, WEB_CUSTOMIZE, &[web])?;
    }
    Ok(web)
}

/// Reject a custom or unbuilt chain before the listening socket starts serving.
pub fn validate_chain(heap: &mut Heap, chain: Value) -> JavaResult<()> {
    heap.native_mut::<Policy>(chain).map(|_| ())
}

/// Test for exceptions handled by the translated ExceptionTranslationFilter.
pub fn is_security_exception(heap: &Heap, thrown: Thrown) -> bool {
    heap.is_instance(thrown.0, AUTH_EXCEPTION) || heap.is_instance(thrown.0, DENIED)
}

fn configure(heap: &mut Heap, receiver: Value, args: &[Value], index: usize) -> JavaResult {
    let [callback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut config = heap.native_mut::<Http>(receiver)?.configurers[index];
    if config == Value::Null {
        config = heap.object(CONFIGURERS[index], &[]);
        heap.set_native_traced(
            config,
            Configurer {
                owner: receiver,
                index,
            },
            |state, visit| visit(state.owner),
        )?;
        heap.native_mut::<Http>(receiver)?.configurers[index] = config;
    }
    heap.native_mut::<Http>(receiver)?.enabled[index] = true;
    heap.invoke_virtual(callback, CUSTOMIZE, &[config])?;
    Ok(receiver)
}

pub fn cors(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 5)
}

pub fn cors_enabled(heap: &mut Heap, chain: Value) -> JavaResult<bool> {
    Ok(heap.native_mut::<Policy>(chain)?.cors)
}

pub fn csrf(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 0)
}

pub fn form_login(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 1)
}

pub fn logout(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 2)
}

pub fn session_management(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 3)
}

pub fn exception_handling(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    configure(heap, receiver, args, 4)
}

pub fn stateless(heap: &mut Heap) -> JavaResult {
    if let Ok(existing) = heap.get_static(STATELESS_KEY) {
        return Ok(existing);
    }
    let value = heap.object(
        SESSION_POLICY,
        &[
            Field::new("$enum_name", "java.lang.String"),
            Field::new("$enum_ordinal", "int"),
        ],
    );
    let label = heap.intern(&"STATELESS".encode_utf16().collect::<Vec<_>>());
    heap.put(value, "$enum_name", label)?;
    heap.put(value, "$enum_ordinal", Value::Int(3))?;
    heap.set_static(STATELESS_KEY, value);
    Ok(value)
}

pub fn session_policy(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [policy] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if policy != stateless(heap)? {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Only STATELESS session policy is linked",
        ));
    }
    let owner = heap.native_mut::<Configurer>(receiver)?.owner;
    heap.native_mut::<Http>(owner)?.stateless = true;
    Ok(receiver)
}

pub fn entry_point(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [callback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let owner = heap.native_mut::<Configurer>(receiver)?.owner;
    heap.native_mut::<Http>(owner)?.errors.entry_point = callback;
    Ok(receiver)
}

pub fn denied_handler(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [callback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let owner = heap.native_mut::<Configurer>(receiver)?.owner;
    heap.native_mut::<Http>(owner)?.errors.denied = callback;
    Ok(receiver)
}

pub fn disable(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Configurer { owner, index } = *heap.native_mut::<Configurer>(receiver)?;
    let http = heap.native_mut::<Http>(owner)?;
    http.enabled[index] = false;
    http.configurers[index] = Value::Null;
    match index {
        3 => http.stateless = false,
        4 => http.errors = IMPLICIT_ERRORS,
        _ => {}
    }
    Ok(owner)
}

pub fn ignoring(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Web>(receiver)?.ignoring)
}

pub fn authorize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [callback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let registry = heap.native_mut::<Http>(receiver)?.registry;
    heap.invoke_virtual(callback, CUSTOMIZE, &[registry])?;
    Ok(receiver)
}

pub fn add_filter_before(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [filter, position] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.represented_class(position) != Some(FILTER_POSITION) || !heap.is_instance(filter, ONCE)
    {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Only OncePerRequestFilter before UsernamePasswordAuthenticationFilter is linked",
        ));
    }
    heap.native_mut::<Http>(receiver)?.filters.push(filter);
    Ok(receiver)
}

fn java_text(heap: &mut Heap, value: Value) -> JavaResult<String> {
    if let Some(units) = heap.string_units(value) {
        Ok(String::from_utf16_lossy(units))
    } else if value == Value::Null {
        Err(heap.throw("java.lang.NullPointerException"))
    } else {
        Err(heap.throw("java.lang.VerifyError"))
    }
}

pub fn request_matchers(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [method, patterns] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let owner = *heap.native_mut::<Value>(receiver)?;
    let ignoring = heap.class(receiver) == Some(WEB_REGISTRY);
    if !ignoring && heap.native_mut::<Http>(owner)?.any {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "Can't configure requestMatchers after anyRequest",
        ));
    }
    let method = if method == Value::Null {
        None
    } else {
        let text = heap.invoke_virtual(method, "toString()", &[])?;
        Some(java_text(heap, text)?)
    };
    let Value::Int(length) = heap.array_length(patterns)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut matchers = Vec::new();
    for i in 0..length {
        let value = heap.array_get(patterns, i)?;
        let pattern = java_text(heap, value)?;
        if !pattern.starts_with('/') {
            return Err(heap.throw_with_message(
                "java.lang.IllegalArgumentException",
                "Pattern must start with a slash",
            ));
        }
        let path = PathPatternParser::default()
            .parse(&pattern)
            .map_err(|error| {
                heap.throw_with_message("java.lang.IllegalArgumentException", &error.to_string())
            })?;
        matchers.push(Matcher {
            method: method.clone(),
            path: Some(path),
        });
    }
    if ignoring {
        heap.native_mut::<Web>(owner)?.ignored.extend(matchers);
        Ok(receiver)
    } else {
        pending_url(heap, receiver, owner, matchers)
    }
}

pub fn any_request(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let http = *heap.native_mut::<Value>(receiver)?;
    if heap.native_mut::<Http>(http)?.any {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "Can't configure anyRequest after itself",
        ));
    }
    heap.native_mut::<Http>(http)?.any = true;
    pending_url(
        heap,
        receiver,
        http,
        vec![Matcher {
            method: None,
            path: None,
        }],
    )
}

fn pending_url(
    heap: &mut Heap,
    registry: Value,
    http: Value,
    matchers: Vec<Matcher>,
) -> JavaResult {
    if heap.native_mut::<Http>(http)?.pending {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "An authorization match is missing its access policy",
        ));
    }
    heap.native_mut::<Http>(http)?.pending = true;
    let url = heap.object(AUTH_URL, &[]);
    heap.set_native_traced(url, Url { registry, matchers }, |state, visit| {
        visit(state.registry)
    })?;
    Ok(url)
}

fn access(heap: &mut Heap, receiver: Value, rule: Access) -> JavaResult {
    let url = heap.native_mut::<Url>(receiver)?;
    let (registry, matchers) = (url.registry, std::mem::take(&mut url.matchers));
    let http = *heap.native_mut::<Value>(registry)?;
    let state = heap.native_mut::<Http>(http)?;
    state.pending = false;
    state
        .rules
        .extend(matchers.into_iter().map(|matcher| (matcher, rule)));
    Ok(registry)
}

pub fn permit(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    access(heap, receiver, Access::Permit)
}

pub fn deny(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    access(heap, receiver, Access::Deny)
}

pub fn authenticated(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    access(heap, receiver, Access::Authenticated)
}

pub fn build(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let state = heap.native_mut::<Http>(receiver)?;
    if std::mem::replace(&mut state.built, true) {
        return Err(heap.throw_with_message(
            "org.springframework.security.config.annotation.AlreadyBuiltException",
            "This object has already been built",
        ));
    }
    if state.pending
        || state.rules.is_empty()
        || state.enabled[..3].contains(&true)
        || (state.enabled[3] && !state.stateless)
    {
        return Err(heap.throw_with_message("java.lang.IllegalStateException", "Security policy requires complete authorization rules and disabled CSRF, form login and logout"));
    }
    let policy = Policy {
        rules: std::mem::take(&mut state.rules),
        filters: std::mem::take(&mut state.filters),
        errors: state.errors,
        stateless: state.stateless,
        cors: state.enabled[5],
    };
    let chain = heap.object(DEFAULT_CHAIN, &[]);
    heap.set_native_traced(chain, policy, |state, visit| {
        state.errors.trace(visit);
        state.filters.iter().copied().for_each(visit);
    })?;
    Ok(chain)
}

struct RequestPolicy {
    access: Access,
    errors: ErrorHandlers,
    terminate: Terminal,
    binding: Value,
    cache_request: bool,
    stateless: bool,
}

fn authorize_terminal(
    heap: &mut Heap,
    request: Value,
    response: Value,
    invocation: Value,
) -> JavaResult<()> {
    let state = heap.native_mut::<RequestPolicy>(invocation)?;
    let (access, errors, terminate, binding) =
        (state.access, state.errors, state.terminate, state.binding);
    let stateless = state.stateless;
    authentication::install_anonymous(heap)?;
    let allowed = match access {
        Access::Permit => true,
        Access::Deny => false,
        Access::Authenticated => authentication::request_authenticated(heap)?,
    };
    let thrown = if allowed {
        match terminate(heap, request, response, binding) {
            Ok(()) => return Ok(()),
            Err(thrown) => thrown,
        }
    } else {
        heap.throw_with_message(AUTHORIZATION_DENIED, "Access Denied")
    };
    let cache = process_security_exception(heap, request, response, errors, thrown)?;
    heap.native_mut::<RequestPolicy>(invocation)?.cache_request = cache && !stateless;
    Ok(())
}

fn process_security_exception(
    heap: &mut Heap,
    request: Value,
    response: Value,
    errors: ErrorHandlers,
    mut thrown: Thrown,
) -> JavaResult<bool> {
    let (callback, slot) = if heap.is_instance(thrown.0, AUTH_EXCEPTION) {
        (errors.entry_point, COMMENCE)
    } else if heap.is_instance(thrown.0, DENIED) {
        if !authentication::request_is_anonymous(heap)? {
            (errors.denied, HANDLE_DENIED)
        } else {
            thrown = heap.throw_with_message(
                INSUFFICIENT,
                "Full authentication is required to access this resource",
            );
            (errors.entry_point, COMMENCE)
        }
    } else {
        return Err(thrown);
    };
    if slot == COMMENCE {
        authentication::clear_context(heap, &[])?;
    }
    if callback == Value::Null {
        // Http403ForbiddenEntryPoint and AccessDeniedHandlerImpl default to 403.
        servlet::response_set_status(heap, response, 403)?;
    } else {
        heap.invoke_virtual(callback, slot, &[request, response, thrown.0])?;
    }
    Ok(slot == COMMENCE)
}

/// Apply the same strict servlet firewall path check as the native security chain.
pub fn firewall(method: &str, path: &str) -> bool {
    matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) && ultrafast_security::strict_path(path)
}

/// Reports whether the customizer selected an empty filter chain.
pub fn request_ignored(heap: &mut Heap, web: Value, method: &str, path: &str) -> JavaResult<bool> {
    let path = PathContainer::parse_path(path);
    Ok(heap
        .native_mut::<Web>(web)?
        .ignored
        .iter()
        .any(|matcher| matcher.matches(method, &path)))
}

/// Execute the bounded policy after the host has applied its firewall.
/// Only ordinary REQUEST dispatch is covered; no CORS, cookies, or error dispatch.
pub fn dispatch(
    heap: &mut Heap,
    web: Value,
    chain: Value,
    target: (&str, &str),
    headers: impl IntoIterator<Item = (String, String)>,
    binding: Value,
    terminate: Terminal,
) -> JavaResult<i32> {
    dispatch_with_cache(heap, web, chain, target, headers, binding, terminate)
        .map(|(status, _)| status)
}

/// The second result signals a default session-cache save at the entry point.
pub fn dispatch_with_cache(
    heap: &mut Heap,
    web: Value,
    chain: Value,
    target: (&str, &str),
    headers: impl IntoIterator<Item = (String, String)>,
    binding: Value,
    terminate: Terminal,
) -> JavaResult<(i32, bool)> {
    dispatch_policy(
        heap,
        web,
        chain,
        target,
        headers,
        (binding, terminate),
        false,
    )
}

/// Re-evaluate policy on the servlet error target with a fresh security context.
/// Linked OncePerRequestFilters skip ERROR by default; the host keeps the original
/// exception response if authorization lets the error controller run.
pub fn dispatch_error_policy(
    heap: &mut Heap,
    web: Value,
    chain: Value,
    target: (&str, &str),
    headers: impl IntoIterator<Item = (String, String)>,
) -> JavaResult<(i32, bool)> {
    dispatch_policy(
        heap,
        web,
        chain,
        target,
        headers,
        (Value::Null, |_, _, _, _| Ok(())),
        true,
    )
}

fn dispatch_policy(
    heap: &mut Heap,
    web: Value,
    chain: Value,
    target: (&str, &str),
    headers: impl IntoIterator<Item = (String, String)>,
    (binding, terminate): (Value, Terminal),
    error_dispatch: bool,
) -> JavaResult<(i32, bool)> {
    let (method, path) = target;
    let path = PathContainer::parse_path(path);
    let ignored = heap
        .native_mut::<Web>(web)?
        .ignored
        .iter()
        .any(|matcher| matcher.matches(method, &path));
    let policy = heap.native_mut::<Policy>(chain)?;
    if ignored {
        return servlet::dispatch_filters(heap, &[], headers, binding, terminate)
            .map(|status| (status, false));
    }
    let access = policy
        .rules
        .iter()
        .find_map(|(matcher, access)| matcher.matches(method, &path).then_some(*access))
        .unwrap_or(Access::Deny);
    let filters = if error_dispatch {
        Vec::new()
    } else {
        policy.filters.clone()
    };
    let (errors, stateless) = (policy.errors, policy.stateless);
    let invocation = heap.object("ultrafast.servlet.RequestPolicy", &[]);
    heap.set_native_traced(
        invocation,
        RequestPolicy {
            access,
            errors,
            terminate,
            binding,
            cache_request: false,
            stateless,
        },
        |state, visit| {
            state.errors.trace(visit);
            visit(state.binding);
        },
    )?;
    let result = servlet::dispatch_filters(heap, &filters, headers, invocation, authorize_terminal);
    let cache_request = heap.native_mut::<RequestPolicy>(invocation)?.cache_request;
    // The invocation ended; the unit sentinel holds no request handles.
    heap.set_native_leaf(invocation, ())?;
    result.map(|status| (status, cache_request))
}
