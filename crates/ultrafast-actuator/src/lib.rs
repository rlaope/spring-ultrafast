//! Native Spring Boot Actuator endpoints. Install with [`register`].
#![forbid(unsafe_code)]

mod caches;
mod info;
mod metrics;
pub use info::info_resources;
mod sbom;
pub use sbom::Sboms;
mod settings;
mod snapshot;

use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    net::SocketAddr,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;
use ultrafast_boot::{AutoConfiguration, Condition, Plan, WebApplication};
use ultrafast_context::{
    ApplicationContext, BeanDefinition, BeansError, Lifecycle, LifecycleRegistration,
    SmartLifecycle, StandardEnvironment, core::BoxError,
};
use ultrafast_jdbc::JdbcTemplate;
use ultrafast_webmvc::{
    Controller, Dispatcher, HandlerError, HandlerInterceptor, HandlerMethod, MappedInterceptor,
    Reply, Request, RequestMappingInfo, Response, WebMvcConfigurer, build_dispatcher,
    handler::InterceptorRegistry,
    web::{HttpMethod, MediaType, PathContainer},
};

use metrics::Registry;
use settings::Settings;
use snapshot::Snapshot;

const JSON: &str = "application/vnd.spring-boot.actuator.v3+json";
const V2: &str = "application/vnd.spring-boot.actuator.v2+json";
const TEXT: &str = "text/plain;version=0.0.4;charset=utf-8";

/// Boot's servlet actuator auto-configuration. Also validates management options in
/// `Plan::evaluate_build`; provide a source origin for the diagnostic.
pub fn register(plan: Plan, source: impl Into<String>, line: usize) -> Plan {
    register_with_endpoints(plan, source.into(), line, None, None, Sboms::default())
}

/// Use the Java build's resolved available endpoint IDs for drop-in startup and
/// preflight. In particular `*` expands against the Java set, not the subset that
/// native Actuator happens to implement. Excluded endpoints are not served.
pub fn register_for_classpath(
    plan: Plan,
    source: impl Into<String>,
    line: usize,
    endpoints: impl IntoIterator<Item = impl Into<String>>,
) -> Plan {
    let endpoints = endpoints
        .into_iter()
        .map(|id| id.into().to_ascii_lowercase())
        .collect();
    register_with_endpoints(
        plan,
        source.into(),
        line,
        Some(Arc::new(endpoints)),
        None,
        Sboms::default(),
    )
}

/// Register management beans without binding a second listener. The generated
/// servlet mounts the routes on its existing dispatcher after Java main returns.
pub fn register_translated_servlet(
    plan: Plan,
    source: impl Into<String>,
    line: usize,
    endpoints: impl IntoIterator<Item = &'static str>,
    complete_inventory: bool,
    sboms: Sboms,
) -> Plan {
    let endpoints = endpoints.into_iter().map(str::to_owned).collect();
    register_with_endpoints(
        plan,
        source.into(),
        line,
        Some(Arc::new(endpoints)),
        Some(complete_inventory),
        sboms,
    )
}

fn register_with_endpoints(
    plan: Plan,
    source: String,
    line: usize,
    endpoints: Option<Arc<BTreeSet<String>>>,
    translated_inventory: Option<bool>,
    sboms: Sboms,
) -> Plan {
    let translated = translated_inventory.is_some();
    let complete_inventory = translated_inventory.unwrap_or(false);
    let runtime_endpoints = endpoints.clone();
    let conditions = plan.condition_report();
    let define = move || {
        let conditions = conditions.clone();
        let endpoints = runtime_endpoints.clone();
        let sboms = sboms.clone();
        let mut lifecycle = BeanDefinition::builder::<Management>("actuatorManagement")
            .factory(|bf| {
                Ok(Arc::new(Management {
                    state: bf.inject::<Actuator>(None, None)?,
                    context: bf.inject::<ApplicationContext>(None, None)?,
                    running: Mutex::new(None),
                }))
            })
            .build();
        LifecycleRegistration::smart::<Management>().attach(&mut lifecycle);
        let actuator = BeanDefinition::builder::<Actuator>("actuator")
            .factory(move |bf| {
                let env = bf.inject::<StandardEnvironment>(None, None)?;
                let settings =
                    Settings::read(&env, endpoints.as_deref(), translated, complete_inventory)
                        .map_err(|e| BeansError::User(Box::new(e)))?;
                Ok(Arc::new(Actuator::new(
                    settings,
                    env,
                    sboms.clone(),
                    conditions.clone(),
                )))
            })
            .provides::<dyn Controller>(|bean| bean)
            .provides::<dyn WebMvcConfigurer>(|bean| bean)
            .build();
        if translated {
            vec![actuator]
        } else {
            vec![actuator, lifecycle]
        }
    };
    plan.configuration(
        AutoConfiguration::new(
            "org.springframework.boot.actuate.autoconfigure.endpoint.web.WebEndpointAutoConfiguration",
            define,
        )
        .origin(source, line)
        .when(Condition::Web(Some(WebApplication::Servlet)))
        .validate_at_build(move |env| Settings::read(env, endpoints.as_deref(), translated, complete_inventory).map(|_| ())),
    )
}

/// A contributor bean for `/info`, consumed in bean registration order.
pub trait InfoContributor: Send + Sync {
    fn contribute(&self, details: &mut serde_json::Map<String, Value>);
}

/// Non-value metadata supplied by generated configuration-properties bean definitions.
/// Attach to the bean definition using `set_extension`.
pub struct ConfigurationPropertiesMetadata {
    pub prefix: String,
    pub properties: Vec<String>,
}

/// Shared endpoint and metrics state for one servlet application.
pub struct Actuator {
    settings: Settings,
    env: Arc<StandardEnvironment>,
    snapshot: RwLock<Snapshot>,
    registry: Arc<Mutex<Registry>>,
    starts: Arc<Mutex<HashMap<usize, Instant>>>,
    ready: AtomicBool,
    alive: AtomicBool,
    local_addr: Mutex<Option<SocketAddr>>,
    sboms: Sboms,
    conditions: ultrafast_boot::condition_report::ConditionReport,
    caches: RwLock<caches::Caches>,
    threads: RwLock<Option<ultrafast_boot::runtime_threads::RuntimeThreads>>,
}

impl Actuator {
    fn new(
        settings: Settings,
        env: Arc<StandardEnvironment>,
        sboms: Sboms,
        conditions: ultrafast_boot::condition_report::ConditionReport,
    ) -> Self {
        Self {
            settings,
            env,
            snapshot: RwLock::default(),
            registry: Arc::new(Mutex::new(Registry::new())),
            starts: Arc::default(),
            ready: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            local_addr: Mutex::new(None),
            sboms,
            conditions,
            caches: RwLock::default(),
            threads: RwLock::default(),
        }
    }

    /// Add management handlers and their observation interceptor to the same
    /// dispatcher that serves translated Java MVC handlers.
    pub fn mount_translated(
        self: &Arc<Self>,
        mut dispatcher: ultrafast_webmvc::dispatcher::DispatcherBuilder,
    ) -> ultrafast_webmvc::dispatcher::DispatcherBuilder {
        for route in self.routes(false) {
            dispatcher = dispatcher.route(route.mapping.clone(), route);
        }
        dispatcher.interceptor(self.interceptor())
    }

    /// Capture the dispatcher assembled after the Java startup lifecycle.
    pub fn translated_ready(
        &self,
        context: &ApplicationContext,
        dispatcher: &Dispatcher,
        threads: ultrafast_boot::runtime_threads::RuntimeThreads,
    ) -> Result<(), BoxError> {
        *self
            .caches
            .write()
            .map_err(|_| "actuator cache inventory unavailable")? = caches::Caches(
            context
                .get_beans_of_type::<dyn ultrafast_context_support::CacheManager>()?
                .into_iter()
                .collect(),
        );
        *self
            .threads
            .write()
            .map_err(|_| "actuator thread inventory unavailable")? = Some(threads);
        *self
            .snapshot
            .write()
            .map_err(|_| "actuator snapshot unavailable")? =
            Snapshot::capture(context, dispatcher, None)?;
        self.set_readiness(true);
        Ok(())
    }

    pub fn set_readiness(&self, accepting_traffic: bool) {
        self.ready.store(accepting_traffic, Ordering::Relaxed);
    }
    pub fn set_liveness(&self, correct: bool) {
        self.alive.store(correct, Ordering::Relaxed);
    }
    pub fn management_addr(&self) -> Option<SocketAddr> {
        *self.local_addr.lock().ok()?
    }

    fn routes(self: &Arc<Self>, dedicated: bool) -> Vec<HandlerMethod> {
        if self.settings.port.is_some() != dedicated {
            return Vec::new();
        }
        let base = &self.settings.base;
        let context = if dedicated {
            self.settings.context.as_str()
        } else {
            ""
        };
        let mut routes = Vec::new();
        for id in &self.settings.exposed {
            let path = if id.is_empty() {
                format!("{context}{base}")
            } else {
                format!("{context}{base}/{id}")
            };
            routes.push(self.route(id, &path, HttpMethod::GET));
            match id.as_str() {
                "health" => {
                    routes.push(self.route(id, &format!("{path}/{{component}}"), HttpMethod::GET));
                    if self.settings.probes {
                        routes.push(self.route(
                            id,
                            &format!("{path}/{{group}}/{{component}}"),
                            HttpMethod::GET,
                        ));
                    }
                }
                "metrics" | "env" => {
                    routes.push(self.route(id, &format!("{path}/{{name}}"), HttpMethod::GET))
                }
                "configprops" => {
                    routes.push(self.route(id, &format!("{path}/{{prefix}}"), HttpMethod::GET))
                }
                "sbom" => routes.push(self.route(id, &format!("{path}/{{id}}"), HttpMethod::GET)),
                "caches" => {
                    let cache = format!("{path}/{{cache}}");
                    routes.push(self.route(id, &cache, HttpMethod::GET));
                    routes.push(self.route(id, &cache, HttpMethod::DELETE));
                    routes.push(self.route(id, &path, HttpMethod::DELETE));
                }
                "loggers" => {
                    let logger = format!("{path}/{{name}}");
                    routes.push(self.route(id, &logger, HttpMethod::GET));
                    routes.push(self.route(id, &logger, HttpMethod::POST));
                }
                _ => {}
            }
        }
        routes
    }

    fn route(self: &Arc<Self>, id: &str, path: &str, method: HttpMethod) -> HandlerMethod {
        let media = if id == "prometheus" {
            &[TEXT][..]
        } else if method != HttpMethod::GET || id == "sbom" && path.ends_with("/{id}") {
            &[]
        } else if id == "threaddump" {
            &[JSON, V2, "application/json", "text/plain"][..]
        } else {
            &[JSON, V2, "application/json"][..]
        };
        let mapping = RequestMappingInfo::paths(&[path])
            .methods(&[method])
            .produces(media)
            .build()
            .expect("validated Actuator route");
        let state = self.clone();
        let id = id.to_owned();
        HandlerMethod {
            name: format!("Actuator::{}", if id.is_empty() { "links" } else { &id }),
            mapping,
            response_status: None,
            invoke: Arc::new(move |inv| {
                let state = state.clone();
                let id = id.clone();
                Box::pin(async move { state.respond(&id, &inv.request).await })
            }),
        }
    }

    async fn respond(&self, id: &str, request: &Request) -> Result<Reply, HandlerError> {
        let value = match id {
            "" => self.links(request),
            "health" => return self.health(request).await,
            "info" => {
                let mut info = self
                    .snapshot
                    .read()
                    .map_err(|_| "actuator snapshot unavailable")?
                    .info
                    .clone();
                if self.settings.info_env
                    && let Value::Object(properties) = self.env.bind::<Value>("info")?
                {
                    info.extend(properties);
                }
                Value::Object(info)
            }
            "caches" => {
                return Ok(self
                    .caches
                    .read()
                    .map_err(|_| "actuator cache inventory unavailable")?
                    .respond(request));
            }
            "conditions" => {
                let report = self
                    .conditions
                    .snapshot()
                    .ok_or("actuator condition report unavailable")?;
                let context = self
                    .env
                    .get_property_or("spring.application.name", "application")?;
                json!({"contexts": {(context): report}})
            }
            "loggers" => {
                let Some(logging) = ultrafast_boot::logging::LoggingLevels::active() else {
                    return Ok(Reply::empty().with_status(503u16));
                };
                let name = request.path_variable("name");
                if request.method() == &HttpMethod::POST {
                    let name = name.ok_or("missing logger selector")?;
                    let Ok(Value::Object(body)) = serde_json::from_slice(request.body()) else {
                        return Ok(Reply::empty().with_status(400u16));
                    };
                    let level = match body.get("configuredLevel") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(level)) => Some(level.as_str()),
                        _ => return Ok(Reply::empty().with_status(400u16)),
                    };
                    return Ok(Reply::empty().with_status(
                        if logging.configure(name, level).is_ok() {
                            204u16
                        } else {
                            400u16
                        },
                    ));
                }
                let Some(report) = logging.report(name) else {
                    return Ok(not_found());
                };
                report
            }
            "threaddump" => {
                let Some(threads) = self
                    .threads
                    .read()
                    .map_err(|_| "actuator thread inventory unavailable")?
                    .as_ref()
                    .and_then(ultrafast_boot::runtime_threads::RuntimeThreads::capture)
                else {
                    return Ok(Reply::empty().with_status(503u16));
                };
                let mut accepted =
                    ultrafast_webmvc::condition::accepted_media_types(request).unwrap_or_default();
                MediaType::sort_by_specificity(&mut accepted);
                if accepted.first().is_some_and(|media| {
                    media.get_type() == "text" && media.get_subtype() == "plain"
                }) {
                    use std::fmt::Write as _;
                    let mut dump = String::new();
                    for thread in &threads {
                        let _ = writeln!(
                            dump,
                            "\"{}\" #{} {}",
                            thread.thread_name, thread.thread_id, thread.thread_state
                        );
                        for frame in &thread.stack_trace {
                            let _ = writeln!(dump, "\tat {}", frame.function_name);
                        }
                        dump.push('\n');
                    }
                    return Ok(Reply::bytes(
                        dump,
                        Some(media_type("text/plain;charset=UTF-8")),
                    ));
                }
                json!({"threads": threads})
            }
            "sbom" => match request.path_variable("id") {
                Some(id) => return Ok(self.sboms.document(id).unwrap_or_else(not_found)),
                None => self.sboms.ids(),
            },
            // The translated scheduling annotations and task registrar are not linked.
            // Like Boot without a ScheduledTaskHolder, this context has no scheduled tasks.
            "scheduledtasks" => json!({"cron":[],"custom":[],"fixedDelay":[],"fixedRate":[]}),
            "metrics" => {
                let registry = self
                    .registry
                    .lock()
                    .map_err(|_| "actuator registry unavailable")?;
                if let Some(name) = request.path_variable("name") {
                    let mut tags = Vec::new();
                    for tag in request.param_values("tag").into_iter().flatten() {
                        let Some(tag) = tag.split_once(':') else {
                            return Ok(Reply::empty().with_status(400));
                        };
                        tags.push(tag);
                    }
                    let Some(value) = registry.measure(name, &tags) else {
                        return Ok(not_found());
                    };
                    value
                } else {
                    registry.names()
                }
            }
            "prometheus" => {
                return Ok(Reply::bytes(
                    self.registry
                        .lock()
                        .map_err(|_| "actuator registry unavailable")?
                        .scrape(),
                    Some(media_type(TEXT)),
                ));
            }
            "env" => {
                let Some(value) = snapshot::environment(&self.env, request.path_variable("name"))?
                else {
                    return Ok(not_found());
                };
                value
            }
            "configprops" => self
                .snapshot
                .read()
                .map_err(|_| "actuator snapshot unavailable")?
                .configprops(request.path_variable("prefix")),
            "beans" => self
                .snapshot
                .read()
                .map_err(|_| "actuator snapshot unavailable")?
                .beans
                .clone(),
            "mappings" => self
                .snapshot
                .read()
                .map_err(|_| "actuator snapshot unavailable")?
                .mappings
                .clone(),
            _ => return Ok(not_found()),
        };
        Ok(json_response(request, value))
    }

    fn links(&self, request: &Request) -> Value {
        let origin = request
            .header("Host")
            .filter(|host| {
                host.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'[' | b']' | b':' | b'.' | b'-')
                })
            })
            .map_or_else(String::new, |host| format!("http://{host}"));
        let root = format!("{origin}{}{}", self.settings.context, self.settings.base);
        let mut links =
            BTreeMap::from([("self".to_owned(), json!({"href":root,"templated":false}))]);
        for id in self.settings.exposed.iter().filter(|id| !id.is_empty()) {
            links.insert(
                id.clone(),
                json!({"href":format!("{root}/{id}"),"templated":false}),
            );
            for (key, tail) in match id.as_str() {
                "health" => &[("health-path", "{*path}")][..],
                "env" => &[("env-toMatch", "{toMatch}")][..],
                "metrics" => &[("metrics-requiredMetricName", "{requiredMetricName}")][..],
                "configprops" => &[("configprops-prefix", "{prefix}")][..],
                "sbom" => &[("sbom-id", "{id}")][..],
                "caches" => &[("caches-cache", "{cache}")][..],
                "loggers" => &[("loggers-name", "{name}")][..],
                _ => &[],
            } {
                links.insert(
                    (*key).to_owned(),
                    json!({"href":format!("{root}/{id}/{tail}"),"templated":true}),
                );
            }
        }
        json!({"_links":links})
    }

    async fn health(&self, request: &Request) -> Result<Reply, HandlerError> {
        let component = request.path_variable("component");
        let group = request.path_variable("group");
        if group.is_some() || matches!(component, Some("liveness" | "readiness")) {
            let group_name = group.or(component).unwrap_or_default();
            let (name, up) = match group_name {
                "liveness" => ("livenessState", self.alive.load(Ordering::Relaxed)),
                "readiness" => ("readinessState", self.ready.load(Ordering::Relaxed)),
                _ => return Ok(not_found()),
            };
            if !self.settings.probes
                || (group.is_some() && (component != Some(name) || !self.settings.components))
            {
                return Ok(not_found());
            }
            let status = if up { "UP" } else { "OUT_OF_SERVICE" };
            let state = match (group_name, up) {
                ("liveness", true) => "CORRECT",
                ("liveness", false) => "BROKEN",
                (_, true) => "ACCEPTING_TRAFFIC",
                _ => "REFUSING_TRAFFIC",
            };
            let mut child = json!({"status": status});
            if self.settings.details {
                child["details"] = json!({"status":state});
            }
            let body = if group.is_none() && self.settings.components {
                json!({"status":status,"components":{(name):child}})
            } else if group.is_none() {
                json!({"status":status})
            } else {
                child
            };
            return Ok(json_response(request, body).with_status(if up { 200 } else { 503 }));
        }
        if component.is_some() && !self.settings.components {
            return Ok(not_found());
        }
        let mut components = serde_json::Map::new();
        if let Some(path) = &self.settings.disk
            && component.is_none_or(|n| n == "diskSpace")
        {
            let stat = rustix::fs::statvfs(path);
            let (status, details) = match stat {
                Ok(v) => {
                    let free = v.f_bavail.saturating_mul(v.f_frsize);
                    (
                        if free >= self.settings.threshold {
                            "UP"
                        } else {
                            "DOWN"
                        },
                        json!({"total":v.f_blocks.saturating_mul(v.f_frsize),"free":free,"threshold":self.settings.threshold,"exists":true}),
                    )
                }
                Err(_) => ("DOWN", json!({"exists":path.exists()})),
            };
            components.insert("diskSpace".into(), self.component(status, details));
        }
        let sources = self
            .snapshot
            .read()
            .map_err(|_| "actuator snapshot unavailable")?
            .sources
            .clone();
        if self.settings.db && !sources.is_empty() && component.is_none_or(|n| n == "db") {
            let mut db = serde_json::Map::new();
            for (name, source) in sources {
                let jdbc = JdbcTemplate::new((*source).clone());
                let up = matches!(
                    tokio::time::timeout(
                        Duration::from_secs(2),
                        jdbc.query_for_value::<i32>("SELECT 1", &[])
                    )
                    .await,
                    Ok(Ok(1))
                );
                db.insert(
                    name,
                    self.component(
                        if up { "UP" } else { "DOWN" },
                        if up {
                            json!({"database":"PostgreSQL","validationQuery":"SELECT 1"})
                        } else {
                            json!({})
                        },
                    ),
                );
            }
            let status = if db.values().any(|value| value["status"] == "DOWN") {
                "DOWN"
            } else {
                "UP"
            };
            let value = if db.len() == 1 {
                db.into_values().next().unwrap_or_default()
            } else if self.settings.components {
                json!({"status":status,"components":db})
            } else {
                json!({"status":status})
            };
            components.insert("db".into(), value);
        }
        if component.is_none_or(|n| n == "ping") {
            components.insert("ping".into(), json!({"status":"UP"}));
        }
        if self.settings.probes {
            for (name, up, state) in [
                (
                    "livenessState",
                    self.alive.load(Ordering::Relaxed),
                    "CORRECT",
                ),
                (
                    "readinessState",
                    self.ready.load(Ordering::Relaxed),
                    "ACCEPTING_TRAFFIC",
                ),
            ] {
                if component.is_none_or(|n| n == name) {
                    components.insert(name.into(), self.component(if up { "UP" } else { "OUT_OF_SERVICE" }, json!({"status":if up { state } else if name == "livenessState" { "BROKEN" } else { "REFUSING_TRAFFIC" }})));
                }
            }
        }
        let body = if let Some(name) = component {
            let Some(value) = components.remove(name) else {
                return Ok(not_found());
            };
            value
        } else {
            let status = if components.values().any(|part| part["status"] == "DOWN") {
                "DOWN"
            } else if components
                .values()
                .any(|part| part["status"] == "OUT_OF_SERVICE")
            {
                "OUT_OF_SERVICE"
            } else {
                "UP"
            };
            let mut body = json!({"status":status});
            if self.settings.components {
                body["components"] = Value::Object(components);
            }
            if self.settings.probes {
                body["groups"] = json!(["liveness", "readiness"]);
            }
            body
        };
        let status = if matches!(body["status"].as_str(), Some("DOWN" | "OUT_OF_SERVICE")) {
            503
        } else {
            200
        };
        Ok(json_response(request, body).with_status(status))
    }

    fn component(&self, status: &str, details: Value) -> Value {
        if self.settings.details {
            json!({"status":status,"details":details})
        } else {
            json!({"status":status})
        }
    }
}

fn media_type(value: &str) -> MediaType {
    value.parse().expect("static Actuator media type")
}
fn json_response(request: &Request, value: Value) -> Reply {
    let supported = [JSON, V2, "application/json"];
    let accept = ultrafast_webmvc::condition::accepted_media_types(request).unwrap_or_default();
    let content_type = accept
        .iter()
        .find_map(|wanted| {
            supported
                .iter()
                .map(|value| media_type(value))
                .find(|candidate| wanted.is_compatible_with(candidate))
        })
        .unwrap_or_else(|| media_type(JSON));
    Reply::bytes(value.to_string(), Some(content_type))
}
fn not_found() -> Reply {
    Reply::empty().with_status(404)
}

impl Controller for Actuator {
    fn handler_methods(self: Arc<Self>) -> Vec<HandlerMethod> {
        self.routes(false)
    }
}

impl WebMvcConfigurer for Actuator {
    fn add_interceptors(&self, registry: &mut InterceptorRegistry) {
        registry.add(self.interceptor());
    }
}

impl Actuator {
    fn interceptor(&self) -> MappedInterceptor {
        MappedInterceptor::new(Arc::new(Observation {
            registry: self.registry.clone(),
            starts: self.starts.clone(),
        }))
        .order(i32::MIN)
    }
}

struct Observation {
    registry: Arc<Mutex<Registry>>,
    starts: Arc<Mutex<HashMap<usize, Instant>>>,
}

impl HandlerInterceptor for Observation {
    fn pre_handle(
        &self,
        request: &Request,
        _: &mut Response,
        _: &HandlerMethod,
    ) -> Result<bool, HandlerError> {
        if let Ok(mut starts) = self.starts.lock() {
            if starts.len() >= 4096 {
                starts.retain(|_, time| time.elapsed() < Duration::from_secs(60));
            }
            if starts.len() < 4096 {
                starts.insert(std::ptr::from_ref(request).addr(), Instant::now());
            }
        }
        Ok(true)
    }
    fn after_completion(
        &self,
        request: &Request,
        response: &Response,
        handler: &HandlerMethod,
        _: Option<&HandlerError>,
    ) {
        let Some(start) = self
            .starts
            .lock()
            .ok()
            .and_then(|mut starts| starts.remove(&std::ptr::from_ref(request).addr()))
        else {
            return;
        };
        let path = PathContainer::parse_path(request.path());
        let patterns = handler.mapping.patterns.get_patterns();
        let uri = patterns
            .iter()
            .find(|pattern| pattern.matches(&path))
            .or_else(|| patterns.first())
            .map_or("UNKNOWN", |p| p.get_pattern_string());
        let method = request.method().name();
        let status = response.status().value();
        let elapsed = start.elapsed();
        if let Ok(mut registry) = self.registry.lock() {
            registry.observe(method, status, uri, elapsed);
        }
        #[cfg(feature = "otel")]
        {
            use opentelemetry::{
                KeyValue, global,
                trace::{SpanKind, Tracer},
            };
            let now = std::time::SystemTime::now();
            let tracer = global::tracer("ultrafast-actuator");
            let trace = tracer
                .span_builder(format!("{method} {uri}"))
                .with_kind(SpanKind::Server)
                .with_start_time(now.checked_sub(elapsed).unwrap_or(now))
                .with_end_time(now)
                .with_attributes([
                    KeyValue::new("http.request.method", method.to_owned()),
                    KeyValue::new("http.route", uri.to_owned()),
                    KeyValue::new("http.response.status_code", i64::from(status)),
                ]);
            let _span = tracer.build(trace);
        }
    }
}

struct Management {
    state: Arc<Actuator>,
    context: Arc<ApplicationContext>,
    running: Mutex<Option<JoinHandle<()>>>,
}

impl Lifecycle for Management {
    fn start(&self) -> Result<(), BoxError> {
        let env = self.context.get_environment();
        let dispatcher = build_dispatcher(&self.context, &env)?;
        let dedicated = if self.state.settings.port.is_some() {
            let mut builder = Dispatcher::builder().interceptor(self.state.interceptor());
            for route in self.state.routes(true) {
                builder = builder.route(route.mapping.clone(), route);
            }
            Some(builder.build())
        } else {
            None
        };
        *self
            .state
            .snapshot
            .write()
            .map_err(|_| "actuator snapshot unavailable")? =
            Snapshot::capture(&self.context, &dispatcher, dedicated.as_ref())?;
        if let Some((port, dispatcher)) = self.state.settings.port.zip(dedicated) {
            let listener = std::net::TcpListener::bind((self.state.settings.address, port))?;
            listener.set_nonblocking(true)?;
            let address = listener.local_addr()?;
            let runtime = tokio::runtime::Handle::try_current()?;
            let _guard = runtime.enter();
            let listener = tokio::net::TcpListener::from_std(listener)?;
            let task = runtime.spawn(serve(listener, dispatcher));
            *self
                .running
                .lock()
                .map_err(|_| "management service unavailable")? = Some(task);
            *self
                .state
                .local_addr
                .lock()
                .map_err(|_| "management address unavailable")? = Some(address);
        }
        self.state.set_readiness(true);
        Ok(())
    }
    fn stop(&self) -> Result<(), BoxError> {
        self.state.set_readiness(false);
        if let Some(task) = self
            .running
            .lock()
            .map_err(|_| "management service unavailable")?
            .take()
        {
            task.abort();
        }
        *self
            .state
            .local_addr
            .lock()
            .map_err(|_| "management address unavailable")? = None;
        Ok(())
    }
    fn is_running(&self) -> bool {
        self.state.ready.load(Ordering::Relaxed) || self.state.management_addr().is_some()
    }
}
impl SmartLifecycle for Management {}

async fn serve(listener: tokio::net::TcpListener, dispatcher: Dispatcher) {
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            _ = tasks.join_next(), if !tasks.is_empty() => {},
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { break; };
                let dispatcher = dispatcher.clone();
                tasks.spawn(async move {
                    let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), service_fn(move |request| ultrafast_webmvc::server::serve_one(dispatcher.clone(), request))).await;
                });
            }
        }
    }
}
