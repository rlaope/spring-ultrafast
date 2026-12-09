//! Metadata-selected handlers on the existing servlet dispatcher.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use ultrafast_boot::{
    unsupported,
    web::mvc::{
        Dispatcher, DispatcherBuilder, HandlerMethod, Reply, RequestMappingInfo, web::HttpMethod,
    },
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, ClassMetadata, MemberId, Value,
};

pub(crate) const REST: &str = "org.springframework.web.bind.annotation.RestController";
const GET: &str = "org.springframework.web.bind.annotation.GetMapping";

type UsedSites = BTreeSet<(&'static str, &'static str)>;

pub(crate) struct Routes(Vec<Route>);
struct Route {
    bean: String,
    member: MemberId<'static>,
    info: RequestMappingInfo,
}

fn at(site: &AnnotationSite, message: &str) -> String {
    unsupported("UF0100", message, site.file, site.line)
}

impl Routes {
    pub fn plan<'a>(
        controllers: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
    ) -> Result<(Self, UsedSites), String> {
        let mut used = BTreeSet::new();
        let mut mappings = Vec::<Route>::new();
        for (bean, class) in controllers {
            let Some(rest) = super::beans::site(class.annotations, REST) else {
                continue;
            };
            if class.superclass.is_some_and(|c| c != "java.lang.Object")
                || !class.interfaces.is_empty()
            {
                return Err(at(
                    rest,
                    "translated REST controllers do not yet inherit handler methods",
                ));
            }
            for method in class.methods {
                let Some(get) = super::beans::site(method.annotations, GET) else {
                    continue;
                };
                if method.id.descriptor != "()Ljava/lang/String;"
                    || method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0
                {
                    return Err(at(
                        get,
                        "translated @GetMapping requires a String handler with no arguments",
                    ));
                }
                let mut paths = Vec::new();
                let mut produces = Vec::new();
                for (name, value) in get.arguments {
                    match (*name, value) {
                        ("value" | "path" | "produces", AnnotationValue::Array(values)) => {
                            let list = values
                                .iter()
                                .map(|v| match v {
                                    AnnotationValue::Constant("STRING", s) => Ok(*s),
                                    _ => Err(at(get, "route requires String attributes")),
                                })
                                .collect::<Result<Vec<_>, _>>()?;
                            if *name == "produces" {
                                produces = list;
                            } else if !list.is_empty() {
                                if !paths.is_empty() && paths != list {
                                    return Err(at(get, "conflicting GetMapping path aliases"));
                                }
                                paths = list;
                            }
                        }
                        ("params" | "headers" | "consumes", AnnotationValue::Array([])) => {}
                        ("name" | "version", AnnotationValue::Constant("STRING", "")) => {}
                        _ => {
                            return Err(at(get, &format!("unsupported @GetMapping option {name}")));
                        }
                    }
                }
                if paths.is_empty()
                    || paths
                        .iter()
                        .any(|p| !p.starts_with('/') || p.contains(['$', '?', '#', '{', '}', '*']))
                    || produces != ["text/plain"]
                {
                    return Err(at(
                        get,
                        "translated REST route requires absolute literal paths and produces=text/plain",
                    ));
                }
                for path in paths {
                    let info = RequestMappingInfo::paths(&[path])
                        .methods(&[HttpMethod::GET])
                        .produces(&produces)
                        .build()
                        .map_err(|e| at(get, &e))?;
                    if mappings.iter().any(|prior| prior.info == info) {
                        return Err(at(get, &format!("duplicate translated GET route {path}")));
                    }
                    mappings.push(Route {
                        bean: bean.into(),
                        member: method.id,
                        info,
                    });
                }
                used.insert((get.target, get.name));
            }
        }
        Ok((Self(mappings), used))
    }

    pub fn build(
        self,
        host: Box<dyn AppHost>,
        beans: &BTreeMap<String, Value>,
    ) -> Result<Dispatcher, String> {
        // Every request takes the same owner. Nothing locks the heap while
        // waiting for HTTP I/O, and guest references stay inside invocation.
        let host = Arc::new(Mutex::new(host));
        let mut dispatcher = DispatcherBuilder::new();
        for Route { bean, member, info } in self.0 {
            let receiver = *beans
                .get(&bean)
                .ok_or_else(|| format!("unregistered controller {bean}"))?;
            let execution = Arc::clone(&host);
            let handler = HandlerMethod {
                name: format!("{}#{}{}", member.class, member.name, member.descriptor),
                mapping: info.clone(),
                response_status: None,
                invoke: Arc::new(move |_| {
                    let execution = Arc::clone(&execution);
                    Box::pin(async move {
                        let mut host = execution.lock().map_err(|_| {
                            std::io::Error::other("translated application heap poisoned")
                        })?;
                        let value = host.invoke(member, Some(receiver), &[]).map_err(|thrown| {
                            let class =
                                host.heap().class(thrown.0).unwrap_or("java.lang.Throwable");
                            std::io::Error::other(format!("translated handler threw {class}"))
                        })?;
                        if value == Value::Null {
                            return Ok(Reply::empty());
                        }
                        let units = host.heap().string_units(value).ok_or_else(|| {
                            std::io::Error::other("translated string handler returned a non-String")
                        })?;
                        let text = String::from_utf16(units)?;
                        Ok(Reply::value(text))
                    })
                }),
            };
            dispatcher = dispatcher.route(info, handler);
        }
        Ok(dispatcher.build())
    }
}
