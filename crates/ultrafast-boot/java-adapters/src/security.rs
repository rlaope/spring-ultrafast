//! Production mounting for the translated servlet security policy.
use std::{collections::BTreeMap, sync::Arc};

use ultrafast_boot::web::mvc::{
    Dispatcher, HandlerError, Invocation, Reply, Request, Response,
    web::{CorsConfiguration, HttpHeaders, HttpMethod, MediaType, PathContainer},
};
use ultrafast_context::StandardEnvironment;
use ultrafast_security_host::{dsl, servlet};
use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

pub(super) const CONFIGURATION: &str =
    "org.springframework.security.config.annotation.web.configuration.WebSecurityConfiguration";
pub(super) const HTTP: &str =
    "Lorg/springframework/security/config/annotation/web/builders/HttpSecurity;";
pub(super) const CHAIN: &str = "Lorg/springframework/security/web/SecurityFilterChain;";
pub(super) const CUSTOMIZER: &str =
    "Lorg/springframework/security/config/annotation/web/configuration/WebSecurityCustomizer;";
pub(super) const PASSWORD_ENCODER: &str =
    "Lorg/springframework/security/crypto/password/PasswordEncoder;";

pub(super) struct Plan<'a> {
    pub chain: &'a str,
    pub customizer: Option<&'a str>,
}

pub(super) struct Security {
    chain: Value,
    web: Value,
    legacy_cors: bool,
    error_dispatch: Option<ErrorDispatch>,
}

struct ErrorDispatch {
    path: String,
    problem_details: bool,
}

impl ErrorDispatch {
    fn plan(env: &StandardEnvironment) -> Result<Option<Self>, String> {
        let types = env
            .get_property_vec::<String>("spring.security.filter.dispatcher-types")
            .map_err(|error| error.to_string())?;
        if types.is_some_and(|values| {
            !values
                .iter()
                .any(|item| item.trim().eq_ignore_ascii_case("ERROR"))
        }) {
            return Ok(None);
        }
        let path = env
            .get_property_or("spring.web.error.path", "/error")
            .map_err(|error| error.to_string())?;
        let problem_details = env
            .get_property_as_or("spring.mvc.problemdetails.enabled", false)
            .map_err(|error| error.to_string())?;
        Ok(Some(Self {
            path,
            problem_details,
        }))
    }
}

impl Plan<'_> {
    pub fn install(
        &self,
        heap: &mut Heap,
        beans: &BTreeMap<String, Value>,
        env: &StandardEnvironment,
    ) -> JavaResult<Security> {
        let chain = beans[self.chain];
        dsl::validate_chain(heap, chain)?;
        let customizer = self.customizer.map_or(Value::Null, |name| beans[name]);
        let legacy_cors = heap.app_metadata().is_some_and(|metadata| {
            metadata.classpath.iter().any(|class| {
                class.binary_name
                    == "org.springframework.web.servlet.handler.HandlerMappingIntrospector"
            })
        });
        Ok(Security {
            chain,
            web: dsl::new_web(heap, customizer)?,
            legacy_cors,
            error_dispatch: ErrorDispatch::plan(env).map_err(|error| {
                heap.throw_with_message("java.lang.IllegalStateException", &error)
            })?,
        })
    }
}

impl Security {
    pub fn roots(&self) -> [Value; 2] {
        [self.chain, self.web]
    }
}

pub(super) type Handler =
    dyn Fn(&mut Heap, &Invocation) -> Result<Result<Reply, HandlerError>, Thrown> + Send + Sync;
pub(super) type Handlers = BTreeMap<String, Box<Handler>>;

struct Exchange {
    dispatcher: Dispatcher,
    request: Option<Request>,
    handlers: Arc<Handlers>,
    outcome: Option<(Response, Arc<Request>)>,
    unhandled: Option<Thrown>,
    mvc_cors: Option<CorsConfiguration>,
    saved_headers: Option<HttpHeaders>,
}

fn mvc(heap: &mut Heap, _: Value, servlet_response: Value, binding: Value) -> JavaResult<()> {
    let exchange = heap.native_mut::<Exchange>(binding)?;
    let dispatcher = exchange.dispatcher.clone();
    let handlers = Arc::clone(&exchange.handlers);
    let Some(mut request) = exchange.request.take() else {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "servlet chain called MVC twice",
        ));
    };
    if let Some(headers) = exchange.saved_headers.take() {
        request.use_saved_headers(headers);
    }
    let cors_headers = match exchange.mvc_cors.as_ref() {
        Some(config) => match dsl::http_cors::process_optional(&request, Some(config)) {
            Ok(headers) => headers,
            Err(response) => {
                let status = i32::from(response.status().value());
                exchange.outcome = Some((*response, Arc::new(request)));
                servlet::response_set_status(heap, servlet_response, status)?;
                return servlet::response_commit(heap, servlet_response);
            }
        },
        None => Vec::new(),
    };
    let mut unhandled = None;
    let (response, request) = tokio::runtime::Handle::current().block_on(
        dispatcher.dispatch_using(request, |handler, invocation| {
            handlers
                .get(&handler.name)
                // MVC's dispatcher is async, but translated Java and its JDBC
                // adapters are synchronous. Reenter the blocking region with
                // the borrowed heap, not the original execution lock.
                .map(
                    |route| match tokio::task::block_in_place(|| route(heap, invocation)) {
                        Ok(reply) => reply,
                        Err(thrown) => {
                            unhandled = Some(thrown);
                            Err(
                                std::io::Error::other("unhandled translated security exception")
                                    .into(),
                            )
                        }
                    },
                )
        }),
    );
    let outcome = (dsl::http_cors::apply(response, cors_headers), request);
    let exchange = heap.native_mut::<Exchange>(binding)?;
    exchange.unhandled = unhandled;
    let status = i32::from(outcome.0.status().value());
    let committed = !outcome.0.body().is_empty();
    exchange.outcome = Some(outcome);
    if let Some(thrown) = unhandled {
        return Err(thrown);
    }
    servlet::response_set_status(heap, servlet_response, status)?;
    if committed {
        servlet::response_commit(heap, servlet_response)?;
    }
    Ok(())
}

fn rejecting(request: Request, status: u16) -> (Response, Arc<Request>) {
    let mut response = Response::new();
    response.set_status(status);
    (response, Arc::new(request))
}

impl Security {
    pub fn uses_cors(&self, heap: &mut Heap) -> JavaResult<bool> {
        dsl::cors_enabled(heap, self.chain)
    }

    pub fn dispatch(
        &self,
        heap: &mut Heap,
        dispatcher: &Dispatcher,
        request: Request,
        handlers: Arc<Handlers>,
        cors: &super::cors::Mappings,
        sessions: &mut super::flash::Sessions,
    ) -> (Response, Arc<Request>) {
        let method = request.method().to_string();
        let path = request.path().to_owned();
        if !ultrafast_security_host::dsl::firewall(&method, &path) {
            return rejecting(request, 400);
        }
        let Ok(ignored) = dsl::request_ignored(heap, self.web, &method, &path) else {
            return rejecting(request, 500);
        };
        let Ok(cors_enabled) = dsl::cors_enabled(heap, self.chain) else {
            return rejecting(request, 500);
        };
        let lookup = PathContainer::parse_path(&path);
        let config = cors
            .iter()
            .find(|(path, _)| path.matches(&lookup))
            .map(|(_, config)| config);
        let preflight = request.method() == &HttpMethod::OPTIONS
            && request.header("Origin").is_some()
            && request.header("Access-Control-Request-Method").is_some();
        // MVC 7.0 exposes the legacy mapping introspector for a full CorsFilter.
        // MVC 7.1's dedicated handler only runs preflights before authorization.
        let early_cors = !ignored && cors_enabled && (self.legacy_cors || preflight);
        let cors_headers = if early_cors {
            match dsl::http_cors::process_optional(&request, config) {
                Ok(headers) if preflight => {
                    let mut response = dsl::http_cors::apply(Response::new(), headers);
                    if !ignored {
                        dsl::add_security_headers(&mut response);
                    }
                    return (response, Arc::new(request));
                }
                Ok(headers) => headers,
                Err(mut response) => {
                    if !ignored {
                        dsl::add_security_headers(&mut response);
                    }
                    return (*response, Arc::new(request));
                }
            }
        } else {
            Vec::new()
        };
        let saved_headers = if ignored {
            None
        } else {
            sessions.continue_security_request(&request)
        };
        let mvc_cors = if early_cors { None } else { config.cloned() };
        let headers = request
            .headers()
            .iter()
            .flat_map(|(name, values)| {
                values
                    .iter()
                    .map(move |value| (name.to_owned(), value.to_owned()))
            })
            .collect::<Vec<_>>();
        let binding = heap.object("ultrafast.servlet.MvcExchange", &[]);
        if heap
            .set_native_traced(
                binding,
                Exchange {
                    dispatcher: dispatcher.clone(),
                    request: Some(request),
                    handlers,
                    outcome: None,
                    unhandled: None,
                    saved_headers,
                    mvc_cors,
                },
                |state, visit| {
                    state
                        .unhandled
                        .into_iter()
                        .map(|error| error.0)
                        .for_each(visit)
                },
            )
            .is_err()
        {
            return rejecting(Request::get(&path), 500);
        }
        let status = dsl::dispatch_with_cache(
            heap,
            self.web,
            self.chain,
            (&method, &path),
            headers.iter().cloned(),
            binding,
            mvc,
        );
        let filter_failed = status.is_err();
        let Ok(exchange) = heap.native_mut::<Exchange>(binding) else {
            return rejecting(Request::get(&path), 500);
        };
        let unhandled = exchange.unhandled.is_some();
        let (mut response, request) = exchange.outcome.take().unwrap_or_else(|| {
            (
                Response::new(),
                Arc::new(
                    exchange
                        .request
                        .take()
                        .unwrap_or_else(|| Request::get(&path)),
                ),
            )
        });
        let save_request = status.as_ref().is_ok_and(|(_, save)| *save);
        let status = status
            .ok()
            .and_then(|(status, _)| u16::try_from(status).ok())
            .filter(|status| (100..=599).contains(status));
        // Clear the completed dispatch binding; the unit sentinel has no edges.
        let status = match (heap.set_native_leaf(binding, ()), status) {
            (Ok(()), Some(status)) => status,
            _ => {
                response = Response::new();
                500
            }
        };
        if unhandled {
            response = Response::new();
        }
        response.set_status(status);
        if let Some(error) = &self.error_dispatch
            && (filter_failed
                || response.is_default_error()
                    && !(error.problem_details && response.is_mvc_error()))
        {
            // ERROR authorization is a separate dispatch; do not reuse the JWT
            // context or rerun application filters. Header writers are once per request.
            let result = dsl::dispatch_error_policy(
                heap,
                self.web,
                self.chain,
                (&method, &error.path),
                headers,
            );
            if let Ok((code @ 400..=599, _)) = result {
                response.set_status(code as u16);
                response.set_body(Vec::new());
                response.headers_mut().remove(HttpHeaders::CONTENT_TYPE);
                response.headers_mut().remove(HttpHeaders::CONTENT_LENGTH);
            }
        }
        if !ignored {
            dsl::add_security_headers(&mut response);
        }
        if save_request
            && cacheable_request(&request)
            && let Some(cookie) = sessions.save_security_request(&request)
        {
            response.headers_mut().add("Set-Cookie", cookie);
        }
        (dsl::http_cors::apply(response, cors_headers), request)
    }
}

fn cacheable_request(request: &Request) -> bool {
    let path = request.path();
    if path.starts_with("/favicon.")
        || path.starts_with("/apple-touch-icon")
            && path.ends_with(".png")
            && !path[1..].contains('/')
        || matches!(
            path,
            "/manifest.json"
                | "/manifest.webmanifest"
                | "/browserconfig.xml"
                | "/.well-known/appspecific/com.chrome.devtools.json"
        )
        || request.header("X-Requested-With") == Some("XMLHttpRequest")
        || request.header("Upgrade") == Some("websocket")
    {
        return false;
    }
    !request
        .headers()
        .get("Accept")
        .iter()
        .flat_map(|values| values.iter())
        .flat_map(|value| value.split(','))
        .filter_map(|value| MediaType::parse_media_type(value).ok())
        .any(|media| {
            !(media.get_type() == "*" && media.get_subtype() == "*")
                && [
                    ("application", "json"),
                    ("multipart", "form-data"),
                    ("text", "event-stream"),
                ]
                .iter()
                .any(|(ty, sub)| {
                    (media.get_type() == *ty || media.get_type() == "*")
                        && (media.get_subtype() == *sub || media.get_subtype() == "*")
                })
        })
}
