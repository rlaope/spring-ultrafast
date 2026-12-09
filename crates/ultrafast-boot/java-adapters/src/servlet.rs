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
    responses::{ADVICE, Advice, ExceptionHandlers, Response, handler_error},
    views::{self, CONTROLLER},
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
    arguments: Box<[RouteArgument]>,
    response: Return,
}

#[derive(Clone, Copy)]
enum RouteArgument {
    Named(Argument),
    Model,
}

#[derive(Clone, Copy)]
enum Return {
    Body(Response),
    View { model_and_view: bool },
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
    arguments: &[RouteArgument],
    response: Return,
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
        || paths.iter().any(|p| {
            !valid_path(p)
                || arguments
                    .iter()
                    .any(|arg| matches!(arg, RouteArgument::Named(arg) if !arg.matches_path(p)))
        })
        || !produces.is_empty()
            && (produces != ["text/plain"] || matches!(response, Return::View { .. }))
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
    pub fn has_views(&self) -> bool {
        self.routes
            .iter()
            .any(|route| matches!(route.response, Return::View { .. }))
    }

    pub fn plan<'a>(
        controllers: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
    ) -> Result<(Self, UsedSites), String> {
        let mut used = BTreeSet::new();
        let mut routes = Vec::<Route>::new();
        let mut advice = Vec::<Advice>::new();
        let mut advice_seen = false;
        for (bean, class) in controllers {
            let rest = site(class.annotations, REST);
            let controller = site(class.annotations, CONTROLLER);
            let error_handler = site(class.annotations, ADVICE);
            let Some(stereotype) = rest.or(controller).or(error_handler) else {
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
                if rest.is_some()
                    || controller.is_some()
                    || std::mem::replace(&mut advice_seen, true)
                {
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
                let response = if rest.is_some()
                    || site(method.annotations, super::responses::BODY).is_some()
                    || method
                        .id
                        .descriptor
                        .ends_with(")Lorg/springframework/http/ResponseEntity;")
                {
                    Return::Body(Response::plan(method, mapping, rest.is_some(), &mut used)?)
                } else {
                    let model_and_view = method
                        .id
                        .descriptor
                        .split_once(')')
                        .is_some_and(|(_, ret)| ret == views::MAV_DESCRIPTOR);
                    if method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0
                        || !model_and_view && !method.id.descriptor.ends_with(")Ljava/lang/String;")
                    {
                        return Err(at(
                            mapping,
                            "translated view requires an accessible String or ModelAndView handler",
                        ));
                    }
                    Return::View { model_and_view }
                };
                let arguments = method
                    .parameters
                    .iter()
                    .map(|parameter| {
                        if matches!(response, Return::View { .. })
                            && parameter.annotations.is_empty()
                            && matches!(
                                parameter.descriptor,
                                "Lorg/springframework/ui/Model;"
                                    | "Lorg/springframework/ui/ModelMap;"
                            )
                        {
                            return Ok(RouteArgument::Model);
                        }
                        let (argument, annotation) = Argument::plan(parameter, mapping)?;
                        used.insert((annotation.target, annotation.name));
                        Ok(RouteArgument::Named(argument))
                    })
                    .collect::<Result<Box<[_]>, String>>()?;
                for info in path_mappings(mapping, &verb, &arguments, response)? {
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
        resolver: Option<Arc<ultrafast_thymeleaf::spring::ThymeleafViewResolver>>,
    ) -> Result<Dispatcher, String> {
        // A view temporarily takes the same owner while this request lock is held.
        // Java references and the lock never cross an async I/O boundary.
        let host = Arc::new(Mutex::new(Some(host)));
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
            let resolver = resolver.clone();
            let handler = HandlerMethod {
                name: format!("{}#{}{}", member.class, member.name, member.descriptor),
                mapping: info.clone(),
                response_status: None,
                invoke: Arc::new(move |invocation| {
                    let execution = Arc::clone(&execution);
                    let advice = Arc::clone(&advice);
                    let arguments: Arc<[RouteArgument]> = Arc::clone(&arguments);
                    let resolver = resolver.clone();
                    Box::pin(async move {
                        let mut owner = execution.lock().map_err(|_| {
                            std::io::Error::other("translated application heap poisoned")
                        })?;
                        let host = owner.as_mut().ok_or_else(|| {
                            std::io::Error::other("missing translated application heap")
                        })?;
                        let model = if matches!(response, Return::View { .. }) {
                            views::new_model(host.heap())
                                .map_err(|thrown| handler_error(host.heap(), thrown))?
                        } else {
                            Value::Null
                        };
                        let args = arguments
                            .iter()
                            .map(|arg| match arg {
                                RouteArgument::Named(arg) => arg
                                    .resolve(&invocation)
                                    .map(|value| value.in_heap(host.heap())),
                                RouteArgument::Model => Ok(model),
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        let value = match host.invoke(member, Some(receiver), &args) {
                            Ok(value) => value,
                            Err(thrown) => return advice.resolve(host.as_mut(), thrown),
                        };
                        match response {
                            Return::Body(response) => response.reply(host.heap(), value),
                            Return::View { model_and_view } => {
                                let render = views::Render::extract(
                                    host.heap(),
                                    model,
                                    value,
                                    model_and_view,
                                )
                                .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                let resolver = resolver.as_deref().ok_or_else(|| {
                                    std::io::Error::other("missing Thymeleaf view resolver")
                                })?;
                                render.reply(&mut owner, resolver, &invocation.request)
                            }
                        }
                    })
                }),
            };
            dispatcher = dispatcher.route(info, handler);
        }
        Ok(dispatcher.build())
    }
}
