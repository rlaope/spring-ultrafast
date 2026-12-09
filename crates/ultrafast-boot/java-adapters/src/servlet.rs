//! Metadata-selected handlers on the existing servlet dispatcher.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use ultrafast_boot::{
    unsupported,
    web::mvc::{Dispatcher, DispatcherBuilder, HandlerMethod, RequestMappingInfo, web::HttpMethod},
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, ClassMetadata, MemberId, Value,
};

use super::{
    arguments::Argument,
    beans::site,
    responses::{ADVICE, Advice, ExceptionHandlers, Response},
};

pub(crate) const REST: &str = "org.springframework.web.bind.annotation.RestController";
const GET: &str = "org.springframework.web.bind.annotation.GetMapping";
const POST: &str = "org.springframework.web.bind.annotation.PostMapping";
pub(super) type UsedSites = BTreeSet<(&'static str, &'static str)>;

pub(crate) struct Routes {
    routes: Vec<Route>,
    advice: Vec<Advice>,
}
struct Route {
    bean: String,
    member: MemberId<'static>,
    info: RequestMappingInfo,
    arguments: Box<[Argument]>,
    response: Response,
}

pub(super) fn at(site: &AnnotationSite, message: &str) -> String {
    unsupported("UF0100", message, site.file, site.line)
}

fn valid_path(path: &str) -> bool {
    path.starts_with('/')
        && path.split('/').all(|segment| {
            if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            } else {
                !segment.contains(['$', '?', '#', '{', '}', '*'])
            }
        })
}

fn path_mappings(
    site: &AnnotationSite,
    verb: &HttpMethod,
    arguments: &[Argument],
) -> Result<Vec<RequestMappingInfo>, String> {
    let mut paths = Vec::new();
    let mut produces = Vec::new();
    for (name, value) in site.arguments {
        match (*name, value) {
            ("value" | "path" | "produces", AnnotationValue::Array(values)) => {
                let list = values
                    .iter()
                    .map(|v| match v {
                        AnnotationValue::Constant("STRING", s) => Ok(*s),
                        _ => Err(at(site, "route requires String attributes")),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if *name == "produces" {
                    produces = list;
                } else if !list.is_empty() {
                    if !paths.is_empty() && paths != list {
                        return Err(at(site, "conflicting request mapping path aliases"));
                    }
                    paths = list;
                }
            }
            ("params" | "headers" | "consumes", AnnotationValue::Array([])) => {}
            ("name" | "version", AnnotationValue::Constant("STRING", "")) => {}
            _ => {
                return Err(at(
                    site,
                    &format!("unsupported request mapping option {name}"),
                ));
            }
        }
    }
    if paths.is_empty()
        || paths
            .iter()
            .any(|p| !valid_path(p) || arguments.iter().any(|arg| !arg.matches_path(p)))
        || !produces.is_empty() && produces != ["text/plain"]
    {
        return Err(at(
            site,
            "translated REST route requires an absolute path, bound simple variables and optional produces=text/plain",
        ));
    }
    paths
        .into_iter()
        .map(|path| {
            RequestMappingInfo::paths(&[path])
                .methods(std::slice::from_ref(verb))
                .produces(&produces)
                .build()
                .map_err(|e| at(site, &e))
        })
        .collect()
}

impl Routes {
    pub fn plan<'a>(
        controllers: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
    ) -> Result<(Self, UsedSites), String> {
        let mut used = BTreeSet::new();
        let mut routes = Vec::<Route>::new();
        let mut advice = Vec::<Advice>::new();
        let mut advice_seen = false;
        for (bean, class) in controllers {
            let rest = site(class.annotations, REST);
            let error_handler = site(class.annotations, ADVICE);
            let Some(stereotype) = rest.or(error_handler) else {
                continue;
            };
            if class.superclass.is_some_and(|c| c != "java.lang.Object")
                || !class.interfaces.is_empty()
            {
                return Err(at(
                    stereotype,
                    "translated controllers and advice do not yet inherit handlers",
                ));
            }
            if let Some(error_handler) = error_handler {
                if rest.is_some() || std::mem::replace(&mut advice_seen, true) {
                    return Err(at(
                        error_handler,
                        "translated MVC supports one independent global advice bean",
                    ));
                }
                let before = advice.len();
                for method in class.methods {
                    if let Some(handler) = Advice::plan(bean, method, error_handler, &mut used)? {
                        if advice
                            .iter()
                            .any(|prior| prior.exception() == handler.exception())
                        {
                            return Err(at(
                                error_handler,
                                "ambiguous translated @ExceptionHandler class",
                            ));
                        }
                        advice.push(handler);
                    }
                }
                if advice.len() == before {
                    return Err(at(
                        error_handler,
                        "translated @ControllerAdvice needs an @ExceptionHandler",
                    ));
                }
                continue;
            }
            for method in class.methods {
                let (mapping, verb) = match (
                    site(method.annotations, GET),
                    site(method.annotations, POST),
                ) {
                    (Some(get), None) => (get, HttpMethod::GET),
                    (None, Some(post)) => (post, HttpMethod::POST),
                    (None, None) => continue,
                    (Some(get), Some(_)) => {
                        return Err(at(
                            get,
                            "multiple request mapping annotations on one handler",
                        ));
                    }
                };
                let response = Response::plan(method, mapping, true, &mut used)?;
                let arguments = method
                    .parameters
                    .iter()
                    .map(|parameter| {
                        let (argument, annotation) = Argument::plan(parameter, mapping)?;
                        used.insert((annotation.target, annotation.name));
                        Ok(argument)
                    })
                    .collect::<Result<Box<[_]>, String>>()?;
                for info in path_mappings(mapping, &verb, &arguments)? {
                    if routes.iter().any(|prior| prior.info == info) {
                        return Err(at(mapping, "duplicate translated request mapping"));
                    }
                    routes.push(Route {
                        bean: bean.into(),
                        member: method.id,
                        info,
                        arguments: arguments.clone(),
                        response,
                    });
                }
                used.insert((mapping.target, mapping.name));
            }
        }
        Ok((Self { routes, advice }, used))
    }

    pub fn build(
        self,
        host: Box<dyn AppHost>,
        beans: &BTreeMap<String, Value>,
    ) -> Result<Dispatcher, String> {
        // Every request takes the same owner. No heap borrow spans HTTP I/O.
        let host = Arc::new(Mutex::new(host));
        let advice = Arc::new(ExceptionHandlers::new(self.advice, beans)?);
        let mut dispatcher = DispatcherBuilder::new();
        for Route {
            bean,
            member,
            info,
            arguments,
            response,
        } in self.routes
        {
            let receiver = *beans
                .get(&bean)
                .ok_or_else(|| format!("unregistered controller {bean}"))?;
            let execution = Arc::clone(&host);
            let advice = Arc::clone(&advice);
            let arguments = Arc::from(arguments);
            let handler = HandlerMethod {
                name: format!("{}#{}{}", member.class, member.name, member.descriptor),
                mapping: info.clone(),
                response_status: None,
                invoke: Arc::new(move |invocation| {
                    let execution = Arc::clone(&execution);
                    let advice = Arc::clone(&advice);
                    let arguments: Arc<[Argument]> = Arc::clone(&arguments);
                    Box::pin(async move {
                        let values = arguments
                            .iter()
                            .map(|arg| arg.resolve(&invocation))
                            .collect::<Result<Vec<_>, _>>()?;
                        let mut host = execution.lock().map_err(|_| {
                            std::io::Error::other("translated application heap poisoned")
                        })?;
                        let args: Vec<_> = values
                            .into_iter()
                            .map(|value| value.in_heap(host.heap()))
                            .collect();
                        match host.invoke(member, Some(receiver), &args) {
                            Ok(value) => response.reply(host.heap(), value),
                            Err(thrown) => advice.resolve(host.as_mut(), thrown),
                        }
                    })
                }),
            };
            dispatcher = dispatcher.route(info, handler);
        }
        Ok(dispatcher.build())
    }
}
