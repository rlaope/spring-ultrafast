//! Spring MVC view resolution and the Boot auto-configuration entry point.
use crate::{Binding, Engine, FieldError, MessageLookup, Model, Resources, Value};
use std::{collections::BTreeMap, sync::Arc};
use ultrafast_boot::{
    AutoConfiguration, BeanSelector, BootError, Condition, Plan, WebApplication,
    messages::MessageSource,
};
use ultrafast_context::{BeanDefinition, BeansError, StandardEnvironment};
use ultrafast_webmvc::{
    ModelAndView, RenderedView, Request, ViewResolver, error::HandlerError, web::MediaType,
};

pub const AUTO_CONFIGURATION: &str =
    "org.springframework.boot.thymeleaf.autoconfigure.ThymeleafAutoConfiguration";
pub const REQUIRED_CLASSES: [&str; 2] = [
    "org.thymeleaf.templatemode.TemplateMode",
    "org.thymeleaf.spring6.SpringTemplateEngine",
];
/// ConfigData property locations provided by the build front end.
pub type PropertyOrigins = BTreeMap<String, (String, usize)>;

pub fn register(plan: Plan, resources: Resources) -> Plan {
    register_with_origins(plan, resources, PropertyOrigins::new())
}

pub fn register_with_origins(plan: Plan, resources: Resources, origins: PropertyOrigins) -> Plan {
    let resources = Arc::new(resources);
    let check_resources = resources.clone();
    let origins = Arc::new(origins);
    let check_origins = origins.clone();
    let engine_origins = origins.clone();
    let engine = AutoConfiguration::new(AUTO_CONFIGURATION, move || {
        let resources = resources.clone();
        let origins = engine_origins.clone();
        vec![
            BeanDefinition::builder::<Engine>("templateEngine")
                .factory(move |factory| {
                    let env = factory.inject::<StandardEnvironment>(None, None)?;
                    let props = Properties::load(&env, &origins).map_err(user_error)?;
                    Ok(Arc::new(props.engine((*resources).clone())))
                })
                .build(),
        ]
    })
    .after("org.springframework.boot.webmvc.autoconfigure.WebMvcAutoConfiguration")
    .when(Condition::Classes(
        REQUIRED_CLASSES.into_iter().map(str::to_owned).collect(),
    ))
    .when(Condition::property(
        "spring.thymeleaf",
        ["enabled"],
        "true",
        true,
    ))
    .when(Condition::MissingBeans(vec![BeanSelector::of::<Engine>()]))
    .validate_at_build(move |env| {
        Properties::load(env, &check_origins)?
            .engine((*check_resources).clone())
            .preflight()
            .map_err(|e| BootError::Config(e.to_string()))
    });
    let mvc = AutoConfiguration::new(
        format!("{AUTO_CONFIGURATION}$ThymeleafWebMvcConfiguration"),
        move || {
            let origins = origins.clone();
            vec![
                BeanDefinition::builder::<ThymeleafViewResolver>("thymeleafViewResolver")
                    .factory(move |factory| {
                        let env = factory.inject::<StandardEnvironment>(None, None)?;
                        let messages = factory.inject_optional::<dyn MessageSource>(None, None)?;
                        let engine = factory.inject::<Engine>(None, None)?;
                        let props = Properties::load(&env, &origins).map_err(user_error)?;
                        Ok(Arc::new(ThymeleafViewResolver {
                            engine,
                            props,
                            messages,
                        }))
                    })
                    .provides::<dyn ViewResolver>(|v| v)
                    .order(i32::MAX - 5)
                    .build(),
            ]
        },
    )
    .after(AUTO_CONFIGURATION)
    .when(Condition::Classes(
        REQUIRED_CLASSES.into_iter().map(str::to_owned).collect(),
    ))
    .when(Condition::property(
        "spring.thymeleaf",
        ["enabled"],
        "true",
        true,
    ))
    .when(Condition::Web(Some(WebApplication::Servlet)))
    .when(Condition::Beans(vec![BeanSelector::of::<Engine>()]))
    .when(Condition::MissingBeans(vec![BeanSelector::Name(
        "thymeleafViewResolver".into(),
    )]));
    plan.configuration(engine).configuration(mvc)
}
fn user_error(error: BootError) -> BeansError {
    BeansError::User(Box::new(error))
}

struct Properties {
    prefix: String,
    suffix: String,
    cache: bool,
    view_names: Vec<String>,
    excluded_view_names: Vec<String>,
    content_type: MediaType,
    context_path: String,
    check_template: bool,
}
impl Properties {
    fn load(
        env: &StandardEnvironment,
        origins: &PropertyOrigins,
    ) -> std::result::Result<Self, BootError> {
        let unsupported = |key: &str, what: &str| {
            let (source, line) = origins.get(key).map_or_else(
                || {
                    let source = env
                        .property_sources()
                        .iter()
                        .into_iter()
                        .find(|s| s.contains_property(key))
                        .map(|s| s.name().to_owned())
                        .unwrap_or_else(|| "application.properties".into());
                    (source, 1)
                },
                |(file, line)| (file.clone(), *line),
            );
            BootError::Config(ultrafast_boot::unsupported(
                "UF0110",
                &format!("{key} ({what})"),
                &source,
                line,
            ))
        };
        let mode = env.get_property_or("spring.thymeleaf.mode", "HTML")?;
        if !mode.eq_ignore_ascii_case("HTML") {
            return Err(unsupported(
                "spring.thymeleaf.mode",
                "only HTML mode is supported",
            ));
        }
        let encoding = env.get_property_or("spring.thymeleaf.encoding", "UTF-8")?;
        if !encoding.eq_ignore_ascii_case("UTF-8") && !encoding.eq_ignore_ascii_case("UTF8") {
            return Err(unsupported(
                "spring.thymeleaf.encoding",
                "only UTF-8 is supported",
            ));
        }
        for (key, why) in [
            (
                "spring.thymeleaf.enable-spring-el-compiler",
                "in-process SpEL has no JVM bytecode compiler",
            ),
            (
                "spring.thymeleaf.render-hidden-markers-before-checkboxes",
                "checkbox binding is not supported",
            ),
        ] {
            if env.get_property_as_or(key, false)? {
                return Err(unsupported(key, why));
            }
        }
        for key in [
            "spring.thymeleaf.template-resolver-order",
            "spring.thymeleaf.servlet.produce-partial-output-while-processing",
        ] {
            if env.contains_property(key) {
                return Err(unsupported(key, "unsupported resolver option"));
            }
        }
        let prefix = env.get_property_or("spring.thymeleaf.prefix", "classpath:/templates/")?;
        if !prefix.starts_with("classpath:") || prefix.contains("..") {
            return Err(unsupported(
                "spring.thymeleaf.prefix",
                "the resolver requires a packaged classpath prefix",
            ));
        }
        let content_type =
            env.get_property_or("spring.thymeleaf.servlet.content-type", "text/html")?;
        let key = "spring.thymeleaf.servlet.content-type";
        let mut media = MediaType::parse_media_type(&content_type)
            .map_err(|e| unsupported(key, &e.to_string()))?;
        if media.get_parameter("charset").is_none() {
            media = MediaType::parse_media_type(&format!("{content_type};charset=UTF-8"))
                .map_err(|e| unsupported(key, &e.to_string()))?;
        } else if !media
            .get_charset()
            .is_some_and(|s| s.eq_ignore_ascii_case("utf-8"))
        {
            return Err(unsupported(key, "only UTF-8 is supported"));
        }
        Ok(Self {
            prefix,
            suffix: env.get_property_or("spring.thymeleaf.suffix", ".html")?,
            cache: env.get_property_as_or("spring.thymeleaf.cache", true)?,
            check_template: env.get_property_as_or("spring.thymeleaf.check-template", true)?,
            view_names: env
                .get_property_vec("spring.thymeleaf.view-names")?
                .unwrap_or_default(),
            excluded_view_names: env
                .get_property_vec("spring.thymeleaf.excluded-view-names")?
                .unwrap_or_default(),
            content_type: media,
            context_path: env.get_property_or("server.servlet.context-path", "")?,
        })
    }
    fn engine(&self, resources: Resources) -> Engine {
        Engine::with_resources(resources)
            .resolver(&self.prefix, &self.suffix)
            .cache(self.cache)
    }
}

pub struct ThymeleafViewResolver {
    engine: Arc<Engine>,
    props: Properties,
    messages: Option<Arc<dyn MessageSource>>,
}
impl ThymeleafViewResolver {
    /// Entry point for a translated handler that already holds a typed, selection-capable model.
    pub fn render_model(
        &self,
        name: &str,
        request: &Request,
        mut model: Model,
    ) -> crate::Result<RenderedView> {
        model = model.context_path(&self.props.context_path);
        if let Some(id) = request.url_session() {
            model = model.url_session(id);
        }
        if let Some(locale) = request.resolved_locale().or_else(|| {
            request
                .headers()
                .get_first("accept-language")
                .and_then(preferred_language)
        }) {
            model = model.locale(locale);
        }
        if let Some(messages) = &self.messages {
            let messages = messages.clone();
            let lookup: Arc<MessageLookup> = Arc::new(move |key, locale, args| {
                let args = args.iter().map(String::as_str).collect::<Vec<_>>();
                messages.message(key, locale, &args, None).ok()
            });
            model = model.messages(lookup);
        }
        Ok(RenderedView {
            body: self.engine.render(name, &model)?.into(),
            content_type: self.props.content_type.clone(),
        })
    }
}
impl ViewResolver for ThymeleafViewResolver {
    fn render(
        &self,
        mav: &ModelAndView,
        request: &Request,
    ) -> Option<std::result::Result<RenderedView, HandlerError>> {
        let view = &mav.view_name;
        if (!self.props.view_names.is_empty()
            && !self.props.view_names.iter().any(|p| wildcard(p, view)))
            || self
                .props
                .excluded_view_names
                .iter()
                .any(|p| wildcard(p, view))
            || (self.props.check_template && !self.engine.contains(view))
        {
            return None;
        }
        let mut model = Model::default();
        for (name, value) in &mav.model {
            if let Some(bean) = name.strip_prefix("org.springframework.validation.BindingResult.") {
                match parse_binding(value) {
                    Ok(binding) => {
                        model = model.with_binding(bean, binding);
                    }
                    Err(err) => return Some(Err(Box::new(err))),
                }
            } else {
                model = model.with(name, Value::from(value.clone()));
            }
        }
        Some(
            self.render_model(view, request, model)
                .map_err(|e| Box::new(e) as HandlerError),
        )
    }
}
fn parse_binding(value: &serde_json::Value) -> crate::Result<Binding> {
    let invalid = || crate::Error::Render {
        source: "MVC ModelAndView".into(),
        line: 1,
        what: "expected native BindingResult { errors: [{ field, message, rejectedValue }] }"
            .into(),
    };
    let errors = value
        .get("errors")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(invalid)?;
    errors
        .iter()
        .map(|error| {
            let message = error
                .get("message")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(invalid)?;
            let mut item =
                if let Some(field) = error.get("field").and_then(serde_json::Value::as_str) {
                    FieldError::field(field, message)
                } else {
                    FieldError::global(message)
                };
            if let Some(v) = error.get("rejectedValue") {
                item = item.rejected(Value::from(v.clone()));
            }
            Ok(item)
        })
        .collect::<crate::Result<Vec<_>>>()
        .map(|errors| Binding { errors })
}
fn preferred_language(s: &str) -> Option<&str> {
    let mut best = None;
    let mut weight = 0.0;
    for candidate in s.split(',') {
        let mut pieces = candidate.split(';').map(str::trim);
        let Some(tag) = pieces.next().filter(|t| !t.is_empty() && *t != "*") else {
            continue;
        };
        let q = pieces
            .find_map(|piece| piece.strip_prefix("q="))
            .map_or(Some(1.0), |v| v.parse::<f64>().ok())
            .unwrap_or(0.0);
        if q > weight && q <= 1.0 {
            weight = q;
            best = Some(tag);
        }
    }
    best
}
fn wildcard(pattern: &str, value: &str) -> bool {
    let mut tokens = pattern.split('*');
    let Some(first) = tokens.next() else {
        return pattern == value;
    };
    if first == pattern {
        return pattern == value;
    }
    let Some(mut rest) = value.strip_prefix(first) else {
        return false;
    };
    let mut tokens = tokens.peekable();
    while let Some(part) = tokens.next() {
        if tokens.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some((_, suffix)) = rest.split_once(part) else {
            return false;
        };
        rest = suffix;
    }
    true
}
