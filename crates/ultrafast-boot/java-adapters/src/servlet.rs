//! Metadata-selected handlers on the existing servlet dispatcher.
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write as _,
    sync::{Arc, Mutex},
};
use ultrafast_boot::{
    messages::MessageSource,
    web::mvc::{
        Dispatcher, DispatcherBuilder, HandlerError, HandlerMethod, Invocation, RequestMappingInfo,
        Response as HttpResponse, web::HttpMethod,
    },
};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, AppMetadata, ClassMetadata, CollectionDeferred, Heap,
    MemberId, Thrown, Value,
};

use super::{
    arguments::Argument,
    beans::site,
    flash::{self, Sessions},
    forms::{self, Form},
    responses::{ADVICE, Advice, ExceptionHandlers, Response, handler_error},
    views::{self, CONTROLLER},
};

pub(crate) const REST: &str = "org.springframework.web.bind.annotation.RestController";
pub(super) const REQUEST_MAPPING: &str = "org.springframework.web.bind.annotation.RequestMapping";
use ultrafast_mvc_host::pageable;
pub(super) type UsedSites = BTreeSet<(&'static str, &'static str)>;

pub(crate) struct Routes {
    routes: Vec<Route>,
    advice: Vec<Advice>,
    locale: super::locale::Plan,
    formatters: super::formatters::Plan,
    pub(super) security: Option<super::security::Security>,
    pub(super) cors: super::cors::Plan,
    pub(super) pageable_customizer: Option<String>,
}
struct Route {
    bean: String,
    member: MemberId<'static>,
    info: RequestMappingInfo,
    arguments: Box<[RouteArgument]>,
    response: Return,
    forms: Arc<[Form]>,
    factories: Arc<[super::model::Factory]>,
}

#[derive(Clone)]
enum RouteArgument {
    Body(Arc<super::body::Body>),
    Pageable,
    Named(Argument),
    Principal(super::principal::Argument),
    Model,
    Form(usize),
    Errors(usize),
    Redirect,
}

enum ArgumentError {
    Java(Thrown),
    Mvc(HandlerError),
}

impl RouteArgument {
    fn resolve(
        &self,
        heap: &mut Heap,
        invocation: &Invocation,
        pageable: &pageable::Resolver,
        messages: Option<&dyn MessageSource>,
    ) -> Result<Value, ArgumentError> {
        match self {
            Self::Named(argument) => argument
                .resolve(invocation)
                .map_err(ArgumentError::Mvc)?
                .in_heap(heap)
                .map_err(ArgumentError::Java),
            Self::Principal(argument) => argument.resolve(heap).map_err(ArgumentError::Java),
            Self::Body(body) => body
                .resolve(heap, &invocation.request, messages)
                .map_err(ArgumentError::Java),
            Self::Pageable => {
                let (page, size) = pageable.page_and_size(&invocation.request);
                let sort = invocation
                    .request
                    .param_values("sort")
                    .map_or(&[][..], Vec::as_slice);
                ultrafast_data_host::page_request_with_sort(heap, page, size, sort)
                    .map_err(ArgumentError::Java)
            }
            _ => Err(ArgumentError::Mvc(
                std::io::Error::other("translated request argument requires a view context").into(),
            )),
        }
    }
}

struct Execution {
    host: Option<Box<dyn AppHost>>,
    sessions: Sessions,
    locale: Option<ultrafast_spring_adapters::mvc_locale::LocaleInterceptors>,
    formatters: Option<Value>,
    security_roots: [Value; 2],
    reported_gc_blockers: BTreeSet<Option<&'static str>>,
}

impl Execution {
    fn collect_between_requests(&mut self) {
        let Some(host) = &mut self.host else { return };
        let heap = host.heap();
        if heap.collection_due() {
            let roots = self
                .sessions
                .roots()
                .chain(self.formatters)
                .chain(self.security_roots)
                .chain(self.locale.iter().flat_map(|locale| locale.roots()));
            if let Err(reason) = heap.collect_at_safe_point(roots) {
                let blocker = match &reason {
                    CollectionDeferred::OpaqueNative { state, .. } => Some(*state),
                    CollectionDeferred::StaleReference(_) => None,
                };
                if self.reported_gc_blockers.insert(blocker) {
                    let _ = writeln!(
                        std::io::stderr(),
                        "Ultrafast Java heap retained: {reason:?}"
                    );
                }
            }
        }
    }
}

#[derive(Clone)]
enum Return {
    Body(Response),
    View { model_and_view: bool },
}

pub(super) fn at(site: &AnnotationSite, message: &str) -> String {
    ultrafast_boot::unsupported_api("UF0100", site.name, message, site.file, site.line)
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

fn class_prefixes(site: &AnnotationSite) -> Result<Vec<&str>, String> {
    let (paths, _, _) = mapping_paths(site, true)?;
    if paths
        .iter()
        .any(|path| !path.is_empty() && !valid_path(path))
    {
        return Err(at(
            site,
            "translated class mapping requires absolute, simple paths",
        ));
    }
    Ok(if paths.is_empty() { vec![""] } else { paths })
}

type MappingConditions<'a> = (Vec<&'a str>, Vec<&'a str>, Vec<&'a str>);

fn mapping_paths(
    site: &AnnotationSite,
    class_level: bool,
) -> Result<MappingConditions<'_>, String> {
    let mut paths = Vec::new();
    let mut produces = Vec::new();
    let mut params = Vec::new();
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
                    if class_level && !list.is_empty() {
                        return Err(at(
                            site,
                            "translated class mapping supports path conditions only",
                        ));
                    }
                    produces = list;
                } else if !list.is_empty() {
                    if !paths.is_empty() && paths != list {
                        return Err(at(site, "conflicting request mapping path aliases"));
                    }
                    paths = list;
                }
            }
            ("params", AnnotationValue::Array(values)) => {
                if class_level && !values.is_empty() {
                    return Err(at(
                        site,
                        "translated class mapping supports path conditions only",
                    ));
                }
                for value in *values {
                    match value {
                        AnnotationValue::Constant("STRING", name)
                            if !name.is_empty()
                                && name.bytes().all(|c| {
                                    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
                                }) =>
                        {
                            params.push(*name)
                        }
                        _ => {
                            return Err(at(
                                site,
                                "translated params requires simple parameter presence conditions",
                            ));
                        }
                    }
                }
            }
            ("headers" | "consumes", AnnotationValue::Array([])) => {}
            ("method", AnnotationValue::Array([])) if class_level => {}
            ("name" | "version", AnnotationValue::Constant("STRING", "")) => {}
            _ => {
                return Err(at(
                    site,
                    &format!("unsupported request mapping option {name}"),
                ));
            }
        }
    }
    Ok((paths, produces, params))
}

fn path_mappings(
    site: &AnnotationSite,
    prefixes: &[&str],
    verb: &HttpMethod,
    arguments: &[RouteArgument],
    response: &Return,
    factories: &[super::model::Factory],
) -> Result<Vec<RequestMappingInfo>, String> {
    let (paths, produces, params) = mapping_paths(site, false)?;
    let paths = if paths.is_empty() && prefixes.iter().any(|prefix| !prefix.is_empty()) {
        vec![""]
    } else {
        paths
    };
    if paths
        .iter()
        .any(|path| !path.is_empty() && !valid_path(path))
    {
        return Err(at(
            site,
            "translated method mapping requires absolute, simple paths",
        ));
    }
    let paths: Vec<_> = prefixes
        .iter()
        .flat_map(|prefix| {
            paths.iter().map(move |suffix| {
                if suffix.is_empty() {
                    (*prefix).to_owned()
                } else {
                    format!("{}{suffix}", prefix.trim_end_matches('/'))
                }
            })
        })
        .collect();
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
            for factory in factories {
                factory.validate_path(&path, site)?;
            }
            RequestMappingInfo::paths(&[path.as_str()])
                .methods(std::slice::from_ref(verb))
                .params(&params)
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
        metadata: &AppMetadata,
        controllers: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
        locale: super::locale::Plan,
        formatters: super::formatters::Plan,
        security: bool,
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
                    if let Some(handler) =
                        Advice::plan(bean, method, Some(error_handler), &mut used)?
                    {
                        if advice
                            .iter()
                            .any(|prior| !prior.local && prior.exception() == handler.exception())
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
            let prefixes = if let Some(mapping) = site(class.annotations, REQUEST_MAPPING) {
                let prefixes = class_prefixes(mapping)?;
                used.insert((mapping.target, mapping.name));
                prefixes
            } else {
                vec![""]
            };
            let factories: Arc<[_]> = super::model::plan(metadata, class, &mut used)?.into();
            for method in class.methods {
                let mapping = ultrafast_mvc_host::route_mapping(method)?;
                if let Some(handler) = Advice::plan(bean, method, None, &mut used)? {
                    if mapping.is_some()
                        || advice.iter().any(|prior| {
                            prior.bean == bean && prior.exception() == handler.exception()
                        })
                    {
                        return Err(at(
                            stereotype,
                            "ambiguous translated local exception handler",
                        ));
                    }
                    advice.push(handler);
                    continue;
                }
                let Some((mapping, verb)) = mapping else {
                    continue;
                };
                let response = if rest.is_some()
                    || site(method.annotations, super::responses::BODY).is_some()
                    || method
                        .id
                        .descriptor
                        .ends_with(")Lorg/springframework/http/ResponseEntity;")
                {
                    Return::Body(Response::plan(
                        method,
                        mapping,
                        rest.is_some(),
                        &mut used,
                        Some(metadata),
                    )?)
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
                let forms: Arc<[Form]> = if matches!(response, Return::View { .. }) {
                    Form::plan(metadata, class, method, mapping, &formatters, &mut used)?.into()
                } else {
                    if !factories.is_empty() {
                        return Err(at(
                            mapping,
                            "translated model factories require a view handler",
                        ));
                    }
                    Arc::from([])
                };
                let mut body_found = false;
                let arguments = method
                    .parameters
                    .iter()
                    .enumerate()
                    .map(|(index, parameter)| {
                        for (form_id, form) in forms.iter().enumerate() {
                            if index == form.index {
                                return Ok(RouteArgument::Form(form_id));
                            }
                            if Some(index) == form.errors {
                                return Ok(RouteArgument::Errors(form_id));
                            }
                        }
                        if matches!(response, Return::View { .. })
                            && parameter.annotations.is_empty()
                            && parameter.descriptor == flash::DESCRIPTOR
                        {
                            return Ok(RouteArgument::Redirect);
                        }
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
                        if let Some(annotation) =
                            site(parameter.annotations, super::principal::ANNOTATION)
                        {
                            let principal = super::principal::Argument::plan(
                                metadata, parameter, annotation, security,
                            )?;
                            used.insert((annotation.target, annotation.name));
                            return Ok(RouteArgument::Principal(principal));
                        }
                        if let Some(body) = super::body::Body::plan(metadata, parameter, &mut used)? {
                            if std::mem::replace(&mut body_found, true) || matches!(response, Return::View { .. }) {
                                return Err(at(mapping, "translated MVC requires one body consumer on a response-body route"));
                            }
                            return Ok(RouteArgument::Body(Arc::new(body)));
                        }
                        if parameter.descriptor == pageable::PAGEABLE_DESCRIPTOR && parameter.annotations.is_empty() {
                            return Ok(RouteArgument::Pageable);
                        }
                        let (argument, annotation) = Argument::plan(metadata, parameter, mapping)?;
                        used.insert((annotation.target, annotation.name));
                        Ok(RouteArgument::Named(argument))
                    })
                    .collect::<Result<Box<[_]>, String>>()?;
                for info in
                    path_mappings(mapping, &prefixes, &verb, &arguments, &response, &factories)?
                {
                    if routes.iter().any(|prior| prior.info == info) {
                        return Err(at(mapping, "duplicate translated request mapping"));
                    }
                    routes.push(Route {
                        bean: bean.into(),
                        member: method.id,
                        info,
                        arguments: arguments.clone(),
                        response: response.clone(),
                        forms: Arc::clone(&forms),
                        factories: Arc::clone(&factories),
                    });
                }
                used.insert((mapping.target, mapping.name));
            }
        }
        Ok((
            Self {
                routes,
                advice,
                locale,
                formatters,
                security: None,
                cors: super::cors::Plan::default(),
                pageable_customizer: None,
            },
            used,
        ))
    }

    pub fn build(
        self,
        mut host: Box<dyn AppHost>,
        beans: &BTreeMap<String, Value>,
        resolver: Option<Arc<ultrafast_thymeleaf::spring::ThymeleafViewResolver>>,
        context_path: String,
        messages: Option<Arc<dyn MessageSource>>,
        mut dispatcher: DispatcherBuilder,
    ) -> Result<Dispatcher, String> {
        // A view temporarily takes the same owner while this request lock is held.
        // Java references and the lock never cross an async I/O boundary.
        let formatters = self
            .formatters
            .install(host.heap(), beans)
            .map_err(|thrown| handler_error(host.heap(), thrown).to_string())?;
        let locale = self
            .locale
            .install(host.heap(), beans)
            .map_err(|thrown| handler_error(host.heap(), thrown).to_string())?;
        let cors = self
            .cors
            .install(host.heap(), beans)
            .map_err(|thrown| handler_error(host.heap(), thrown).to_string())?;
        if let Some(security) = &self.security
            && !cors.is_empty()
            && !security
                .uses_cors(host.heap())
                .map_err(|thrown| handler_error(host.heap(), thrown).to_string())?
        {
            return Err(
                "translated MVC CORS mappings require HttpSecurity.cors on the mounted chain"
                    .into(),
            );
        }
        let pageable = match self.pageable_customizer.as_deref() {
            Some(name) => {
                let customizer = *beans
                    .get(name)
                    .ok_or_else(|| format!("unregistered pageable customizer {name}"))?;
                pageable::Resolver::install(host.heap(), customizer)
                    .map_err(|thrown| handler_error(host.heap(), thrown).to_string())?
            }
            None => pageable::Resolver::default(),
        };
        let pageable = Arc::new(pageable);
        let host = Arc::new(Mutex::new(Execution {
            host: Some(host),
            sessions: Sessions::new(context_path),
            locale,
            formatters,
            reported_gc_blockers: BTreeSet::new(),
            security_roots: self
                .security
                .as_ref()
                .map_or([Value::Null; 2], |security| security.roots()),
        }));
        let advice = Arc::new(ExceptionHandlers::new(self.advice, beans)?);
        let mut secured = super::security::Handlers::new();
        if let Some(resolver) = &resolver {
            dispatcher = dispatcher.view_resolver(resolver.clone());
        }
        for Route {
            bean,
            member,
            info,
            arguments,
            response,
            forms,
            factories,
        } in self.routes
        {
            let receiver = *beans
                .get(&bean)
                .ok_or_else(|| format!("unregistered controller {bean}"))?;
            let name = format!("{}#{}{}", member.class, member.name, member.descriptor);
            let pageable = Arc::clone(&pageable);
            let messages = messages.clone();
            if self.security.is_some() {
                let Return::Body(response) = response else {
                    return Err("translated security requires a response-body route".into());
                };
                let advice = Arc::clone(&advice);
                secured.entry(name.clone()).or_insert_with(|| {
                    Box::new(move |heap, invocation| {
                        let mut args = Vec::with_capacity(arguments.len());
                        for argument in &arguments {
                            match argument.resolve(heap, invocation, &pageable, messages.as_deref())
                            {
                                Ok(value) => args.push(value),
                                Err(ArgumentError::Mvc(error)) => return Ok(Err(error)),
                                Err(ArgumentError::Java(thrown))
                                    if ultrafast_security_host::dsl::is_security_exception(
                                        heap, thrown,
                                    ) =>
                                {
                                    return Err(thrown);
                                }
                                Err(ArgumentError::Java(thrown)) => {
                                    return Ok(advice.resolve_in_heap(heap, receiver, thrown));
                                }
                            }
                        }
                        let result = match heap.app_invoke(member, Some(receiver), &args) {
                            Ok(value) => response.reply(heap, value, Some(&invocation.request)),
                            Err(thrown)
                                if ultrafast_security_host::dsl::is_security_exception(
                                    heap, thrown,
                                ) =>
                            {
                                return Err(thrown);
                            }
                            Err(thrown) => advice.resolve_in_heap(heap, receiver, thrown),
                        };
                        Ok(result)
                    })
                });
                dispatcher = dispatcher.route(
                    info.clone(),
                    HandlerMethod {
                        name,
                        mapping: info,
                        response_status: None,
                        invoke: Arc::new(|_| {
                            Box::pin(async {
                                Err(std::io::Error::other(
                                    "secured route invoked outside the servlet chain",
                                )
                                .into())
                            })
                        }),
                    },
                );
                continue;
            }
            let execution = Arc::clone(&host);
            let advice = Arc::clone(&advice);
            let arguments = Arc::from(arguments);
            let resolver = resolver.clone();
            let handler = HandlerMethod {
                name,
                mapping: info.clone(),
                response_status: None,
                invoke: Arc::new(move |invocation| {
                    let execution = Arc::clone(&execution);
                    let advice = Arc::clone(&advice);
                    let arguments: Arc<[RouteArgument]> = Arc::clone(&arguments);
                    let resolver = resolver.clone();
                    let forms = Arc::clone(&forms);
                    let factories = Arc::clone(&factories);
                    let response = response.clone();
                    let messages = messages.clone();
                    let pageable = Arc::clone(&pageable);
                    Box::pin(async move {
                        tokio::task::block_in_place(move || {
                            let mut execution = execution.lock().map_err(|_| {
                                std::io::Error::other("translated application heap poisoned")
                            })?;
                            // The previous route has returned an owned reply and reclaimed
                            // any view scope; no translated stack frames are live here.
                            execution.collect_between_requests();
                            let Execution {
                                host: owner,
                                sessions,
                                locale,
                                formatters,
                                ..
                            } = &mut *execution;
                            let host = owner.as_mut().ok_or_else(|| {
                                std::io::Error::other("missing translated application heap")
                            })?;
                            let default_locale =
                                ultrafast_spring_adapters::mvc_locale::LocaleInterceptors::default(
                                );
                            if let Some(locale) = locale
                                .as_ref()
                                .or(formatters.as_ref().map(|_| &default_locale))
                            {
                                let request = &invocation.request;
                                let prior = sessions.locale(request);
                                let mut current = prior;
                                let preferred =
                                    ultrafast_boot::web::mvc::dispatcher::request_locale(request);
                                let outcome = locale.before_handler(
                                    host.heap(),
                                    &mut current,
                                    preferred.as_deref(),
                                    |name| request.param(name),
                                );
                                if current != prior
                                    || outcome.as_ref().is_ok_and(|value| value.changed)
                                {
                                    sessions.update_locale(request, current);
                                }
                                match outcome {
                                    Ok(outcome) => {
                                        if let Some(formatters) = formatters {
                                            super::formatters::set_locale(
                                                host.heap(),
                                                *formatters,
                                                outcome.value,
                                            )
                                            .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                        }
                                        request.set_resolved_locale(outcome.tag);
                                    }
                                    Err(thrown) => {
                                        return advice.resolve(host.as_mut(), receiver, thrown);
                                    }
                                }
                            }
                            let model = if matches!(response, Return::View { .. }) {
                                views::new_model(host.heap())
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?
                            } else {
                                Value::Null
                            };
                            let flash = sessions.consume(&invocation.request);
                            if model != Value::Null {
                                views::merge(host.heap(), model, flash)
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?;
                            }
                            for factory in factories.iter() {
                                factory.populate(host.heap(), receiver, &invocation, model)?;
                            }
                            let redirect = if arguments
                                .iter()
                                .any(|arg| matches!(arg, RouteArgument::Redirect))
                            {
                                flash::new_redirect(host.heap())
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?
                            } else {
                                Value::Null
                            };
                            let mut form_values = Vec::with_capacity(forms.len());
                            for form in forms.iter() {
                                let existing = views::model_get(host.heap(), model, &form.name)
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                let (value, errors) = match form.resolve(
                                    host.heap(),
                                    receiver,
                                    &invocation.request,
                                    Some(existing),
                                    messages.as_deref(),
                                ) {
                                    Ok(values) => values,
                                    Err(thrown) => {
                                        return advice.resolve(host.as_mut(), receiver, thrown);
                                    }
                                };
                                views::put(host.heap(), model, form.name.clone(), value)
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                if form.errors.is_none()
                                    && forms::has_errors(host.heap(), errors, &[])
                                        .map_err(|thrown| handler_error(host.heap(), thrown))?
                                        == Value::Boolean(true)
                                {
                                    return Err(ultrafast_boot::web::mvc::MvcError::TypeMismatch {
                                        name: form.name.clone(),
                                        value: "invalid model attribute".into(),
                                    }
                                    .into());
                                }
                                form_values.push((value, errors));
                            }
                            let mut args = Vec::with_capacity(arguments.len());
                            for argument in arguments.iter() {
                                let value = match argument {
                                    RouteArgument::Model => model,
                                    RouteArgument::Form(index) => form_values[*index].0,
                                    RouteArgument::Errors(index) => form_values[*index].1,
                                    RouteArgument::Redirect => redirect,
                                    other => match other.resolve(
                                        host.heap(),
                                        &invocation,
                                        &pageable,
                                        messages.as_deref(),
                                    ) {
                                        Ok(value) => value,
                                        Err(ArgumentError::Mvc(error)) => return Err(error),
                                        Err(ArgumentError::Java(thrown)) => {
                                            return advice.resolve(host.as_mut(), receiver, thrown);
                                        }
                                    },
                                };
                                args.push(value);
                            }
                            let value = match host.invoke(member, Some(receiver), &args) {
                                Ok(value) => value,
                                Err(thrown) => {
                                    return advice.resolve(host.as_mut(), receiver, thrown);
                                }
                            };
                            match response {
                                Return::Body(response) => {
                                    response.reply(host.heap(), value, Some(&invocation.request))
                                }
                                Return::View { model_and_view } => {
                                    let mut render = views::Render::extract(
                                        host.heap(),
                                        model,
                                        value,
                                        model_and_view,
                                    )
                                    .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                    if let Some(target) = render.name.strip_prefix("redirect:") {
                                        let outgoing = flash::take(host.heap(), redirect)
                                            .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                        return sessions.redirect(
                                            target,
                                            outgoing,
                                            &invocation.request,
                                        );
                                    }
                                    let resolver = resolver.as_deref().ok_or_else(|| {
                                        std::io::Error::other("missing Thymeleaf view resolver")
                                    })?;
                                    for (form, (_, errors)) in forms.iter().zip(form_values) {
                                        let binding = forms::binding_copy(host.heap(), errors)
                                            .map_err(|thrown| handler_error(host.heap(), thrown))?;
                                        render.bindings.push((form.name.clone(), binding));
                                    }
                                    render.reply(owner, resolver, &invocation.request)
                                }
                            }
                        })
                    })
                }),
            };
            dispatcher = dispatcher.route(info, handler);
        }
        if let Some(security) = self.security {
            let secured = Arc::new(secured);
            dispatcher = dispatcher.request_dispatch(move |dispatcher, request| {
                tokio::task::block_in_place(|| {
                    if let Ok(mut execution) = host.lock() {
                        // Collect outside the entire synchronous filter/MVC chain.
                        execution.collect_between_requests();
                        let Execution { host, sessions, .. } = &mut *execution;
                        if let Some(host) = host.as_mut() {
                            return security.dispatch(
                                host.heap(),
                                dispatcher,
                                request,
                                Arc::clone(&secured),
                                &cors,
                                sessions,
                            );
                        }
                    }
                    let mut response = HttpResponse::new();
                    response.set_status(500u16);
                    (response, Arc::new(request))
                })
            });
        } else {
            for (path, configuration) in cors {
                dispatcher = dispatcher.cors(path, configuration);
            }
        }
        Ok(dispatcher.build())
    }
}
