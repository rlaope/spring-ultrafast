//! Same-heap Spring Boot startup for a primary configuration class.
//!
//! Startup and metadata-selected servlet dispatch use the original Java heap.
//! Unsupported startup, bean, and handler shapes are rejected in preflight.
#![forbid(unsafe_code)]

mod actuator;
mod advice;
mod arguments;
mod assets;
mod banner;
mod beans;
pub mod body;
pub mod cors;
pub mod flash;
mod formatters;
pub mod forms;
pub mod jcache;
mod jdbc;
mod locale;
mod model;
mod principal;
mod responses;
mod security;
mod servlet;
pub mod validation;
pub mod views;

use std::{collections::BTreeMap, sync::Arc};
use ultrafast_boot::{
    BootEnvironment, Plan, SpringApplication, WebApplication, unsupported,
    web::{BlockingRuntime, BoundServlet},
};
use ultrafast_context::{
    ApplicationContext, BeanDefinition, DefaultListableBeanFactory, StandardEnvironment,
};
use ultrafast_data_host::repository;
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, AppMetadata, ClassMetadata, Heap, JavaResult, Origin,
    Retention, Value,
};

const BOOT_APP: &str = "org.springframework.boot.autoconfigure.SpringBootApplication";
const APPLICATION: &str = "org.springframework.boot.SpringApplication";
const CONTEXT: &str = "org.springframework.context.ConfigurableApplicationContext";
const CONCRETE_CONTEXT: &str =
    "org.springframework.context.annotation.AnnotationConfigApplicationContext";

pub fn application_type(heap: &mut Heap) {
    heap.set_parents(APPLICATION, &["java.lang.Object"]);
}

pub fn context_type(heap: &mut Heap) {
    heap.set_parents(
        CONTEXT,
        &[
            "org.springframework.context.ApplicationContext",
            "java.lang.AutoCloseable",
        ],
    );
    heap.set_parents(CONCRETE_CONTEXT, &["java.lang.Object", CONTEXT]);
}

fn unsupported_site(site: &AnnotationSite, what: &str) -> String {
    ultrafast_boot::unsupported_api("UF0100", site.name, what, site.file, site.line)
}

fn check_annotation(site: &AnnotationSite) -> Result<(), String> {
    for (name, value) in site.arguments {
        let supported = match (*name, value) {
            (
                "exclude" | "excludeName" | "scanBasePackages" | "scanBasePackageClasses",
                AnnotationValue::Array(values),
            ) => values.is_empty(),
            ("nameGenerator", AnnotationValue::Class(name)) => {
                *name == "org.springframework.beans.factory.support.BeanNameGenerator"
            }
            ("proxyBeanMethods", AnnotationValue::Constant("BOOLEAN", value)) => {
                matches!(*value, "true" | "false")
            }
            _ => false,
        };
        if !supported {
            return Err(unsupported_site(site, &format!("{BOOT_APP}.{name}")));
        }
    }
    Ok(())
}

pub fn boot_application(heap: &mut Heap, site: AnnotationSite) -> JavaResult<()> {
    check_annotation(&site)
        .map_err(|err| heap.throw_with_message("java.lang.IllegalStateException", &err))
}

/// Bean annotations are validated and consumed by the metadata plan, not by
/// a per-object hook during generated heap initialization.
pub fn bean_annotation(_: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    Ok(())
}

struct Inputs {
    primary: &'static ClassMetadata,
    annotation: &'static AnnotationSite,
    beans: beans::Beans,
    repositories: repository::Plan,
    postgres_repositories: Option<repository::Plan>,
    advice: advice::Plan,
    jcache: bool,
    caffeine: bool,
    servlet: Option<servlet::Routes>,
    jdbc: jdbc::Drivers,
    banner: banner::Plan,
    environment: BootEnvironment,
    plan: Plan,
}

fn inputs(metadata: &AppMetadata) -> Result<Inputs, String> {
    let mut apps = metadata.classes.iter().filter_map(|class| {
        if !matches!(class.origin, Origin::Source { .. }) {
            return None;
        }
        class
            .annotations
            .iter()
            .find(|annotation| {
                annotation.name == BOOT_APP && annotation.retention == Retention::Runtime
            })
            .map(|annotation| (class, annotation))
    });
    let (primary, annotation) = apps.next().ok_or_else(|| {
        let (file, line) = metadata
            .classes
            .iter()
            .find_map(|class| match class.origin {
                Origin::Source { file, line } => Some((file, line)),
                _ => None,
            })
            .unwrap_or(("src/main/java", 1));
        unsupported(
            "UF0100",
            "missing primary @SpringBootApplication",
            file,
            line,
        )
    })?;
    if let Some((_, second)) = apps.next() {
        return Err(unsupported_site(
            second,
            "multiple primary @SpringBootApplication classes",
        ));
    }
    check_annotation(annotation)?;
    if primary.enclosing.is_some()
        || primary.modifiers & (0x0010 | 0x0200 | 0x0400) != 0
        || primary
            .superclass
            .is_some_and(|superclass| superclass != "java.lang.Object")
        || !primary.interfaces.is_empty()
        || !primary
            .methods
            .iter()
            .any(|method| method.id.name == "<init>" && method.id.descriptor == "()V")
    {
        return Err(unsupported_site(
            annotation,
            "primary configuration requires a top-level non-final class with a no-argument constructor",
        ));
    }
    let has_class = |binary_name| {
        metadata
            .classpath
            .iter()
            .any(|c| c.binary_name == binary_name)
    };
    let repositories = repository::Plan::build(metadata, primary, repository::DatabaseDriver::H2)?;
    let postgres_repositories = has_class(jdbc::POSTGRES)
        .then(|| repository::Plan::build(metadata, primary, repository::DatabaseDriver::PostgreSql))
        .transpose()?;
    let beans = beans::Beans::plan(metadata, primary, &repositories)?;
    beans.customizer()?;
    let security_required = has_class(security::CONFIGURATION);
    let chain = beans.security_factory(security::CHAIN)?;
    let web_customizer = beans.security_factory(security::CUSTOMIZER)?;
    if security_required && (!has_class("jakarta.servlet.Servlet") || chain.is_none()) {
        return Err(unsupported_site(
            annotation,
            "translated Spring Security requires one servlet SecurityFilterChain bean",
        ));
    }
    if !security_required && (chain.is_some() || web_customizer.is_some()) {
        return Err(unsupported_site(
            annotation,
            "translated security factories require a servlet Spring Security runtime",
        ));
    }
    let advice = advice::Plan::build(
        metadata,
        primary,
        &repositories,
        beans.enable_caching(primary, metadata)?,
    )?;
    let jcache = has_class(jcache::PROVIDER)
        && has_class("javax.cache.Caching")
        && has_class("org.springframework.cache.jcache.JCacheCacheManager");
    let caffeine = has_class(jcache::CAFFEINE);
    let servlet_enabled = has_class("jakarta.servlet.Servlet");
    let (servlet, route_sites) = if servlet_enabled {
        let (routes, sites) = servlet::Routes::plan(
            metadata,
            beans.controllers(),
            beans.locale_plan(metadata)?,
            formatters::Plan::new(metadata, beans.classes(metadata))?,
            security_required,
        )?;
        let mut routes = routes;
        routes.cors = cors::Plan::new(metadata, beans.classes(metadata))?;
        routes.pageable_customizer = beans
            .security_factory(ultrafast_mvc_host::pageable::CUSTOMIZER_DESCRIPTOR)?
            .map(str::to_owned);
        if security_required && routes.has_views() {
            return Err(unsupported_site(
                annotation,
                "translated security does not yet support view handlers",
            ));
        }
        (Some(routes), sites)
    } else {
        (None, Default::default())
    };
    if let Some(site) = metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
        .flat_map(|class| {
            class
                .annotations
                .iter()
                .chain(class.methods.iter().flat_map(|method| method.annotations))
                .chain(
                    class
                        .methods
                        .iter()
                        .flat_map(|method| method.parameters.iter().flat_map(|p| p.annotations)),
                )
                .chain(class.fields.iter().flat_map(|field| field.annotations))
        })
        .find(|site| {
            site.retention == Retention::Runtime
                && site.name != BOOT_APP
                && site.name != ultrafast_spring_adapters::aot::IMPORT
                && !beans.handles(site)
                && !repositories.handles(site)
                && !advice.handles(site)
                && !route_sites.contains(&(site.target, site.name))
                && (site.name.starts_with("org.springframework.")
                    || site.name.starts_with("jakarta."))
        })
    {
        return Err(unsupported_site(
            site,
            &format!("translated bean integration for {}", site.name),
        ));
    }
    if let Some(web) = metadata
        .classpath
        .iter()
        .find(|class| class.binary_name == "org.springframework.web.reactive.DispatcherHandler")
    {
        return Err(unsupported_site(
            annotation,
            &format!("translated web startup with {}", web.binary_name),
        ));
    }
    let mut environment = BootEnvironment::new();
    for resource in metadata.resources {
        let name = resource.path.rsplit('/').next().unwrap_or(resource.path);
        if !(name.starts_with("application.") || name.starts_with("application-"))
            || ![".properties", ".yaml", ".yml"]
                .iter()
                .any(|ext| name.ends_with(ext))
        {
            continue;
        }
        let content = std::str::from_utf8(resource.bytes)
            .map_err(|error| unsupported("UF0100", &error.to_string(), resource.origin, 1))?;
        environment = environment.embedded(resource.path, content);
    }
    let plan = Plan::new()
        .web(if servlet_enabled {
            WebApplication::Servlet
        } else {
            WebApplication::None
        })
        .classpath(
            metadata
                .classpath
                .iter()
                .map(|class| class.binary_name)
                .chain([primary.binary_name]),
        )
        .resources(metadata.resources.iter().map(|resource| resource.path));
    let (plan, jdbc) = jdbc::add_jdbc(plan, metadata, annotation)?;
    if has_class(repository::JPA) && (repositories.is_empty() || !jdbc.available()) {
        return Err(unsupported_site(
            annotation,
            "translated Spring Data JPA requires a translated repository and Boot's JDBC DataSource",
        ));
    }
    let plan = if servlet.as_ref().is_some_and(servlet::Routes::has_views) {
        if !ultrafast_thymeleaf::spring::REQUIRED_CLASSES
            .into_iter()
            .all(has_class)
        {
            return Err(unsupported_site(
                annotation,
                "translated view handlers require the Thymeleaf servlet starter",
            ));
        }
        views::register(plan, metadata)?
    } else {
        plan
    };
    let plan = actuator::register(
        plan,
        metadata,
        annotation,
        servlet_enabled,
        advice.has_cache(),
    );
    Ok(Inputs {
        primary,
        annotation,
        beans,
        repositories,
        postgres_repositories,
        advice,
        jcache,
        caffeine,
        servlet,
        jdbc,
        banner: banner::Plan::new(metadata, annotation),
        environment,
        plan,
    })
}

fn validate_environment(
    annotation: &AnnotationSite,
    servlet: bool,
    jdbc: jdbc::Drivers,
    thymeleaf: bool,
    jpa: bool,
    env: &StandardEnvironment,
) -> Result<(), String> {
    let setting_error = |what: &str| unsupported_site(annotation, what);
    let web = if servlet { "servlet" } else { "none" };
    let selected = env
        .get_property_or("spring.main.web-application-type", web)
        .map_err(|e| setting_error(&e.to_string()))?;
    if !selected.eq_ignore_ascii_case(web) {
        return Err(setting_error(&format!(
            "spring.main.web-application-type={selected} does not match the linked {web} application"
        )));
    }
    if thymeleaf
        && !env
            .get_property_as_or("spring.thymeleaf.enabled", true)
            .map_err(|e| setting_error(&e.to_string()))?
    {
        return Err(setting_error(
            "translated view handlers require spring.thymeleaf.enabled=true",
        ));
    }
    jdbc.validate(env, annotation)?;
    if jpa {
        let ddl = env
            .get_property_or("spring.jpa.hibernate.ddl-auto", "")
            .map_err(|e| setting_error(&e.to_string()))?;
        let open = env
            .get_property_as_or("spring.jpa.open-in-view", true)
            .map_err(|e| setting_error(&e.to_string()))?;
        if ddl != "none" || open {
            return Err(setting_error(
                "translated JPA requires spring.jpa.hibernate.ddl-auto=none and spring.jpa.open-in-view=false",
            ));
        }
    }
    for key in [
        "spring.main.lazy-initialization",
        "spring.main.allow-bean-definition-overriding",
    ] {
        if env
            .get_property_as_or(key, false)
            .map_err(|e| setting_error(&e.to_string()))?
        {
            return Err(setting_error(&format!(
                "translated Boot does not support {key}=true"
            )));
        }
    }
    Ok(())
}

pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for call in metadata.boot_calls {
        let is_configuration = metadata.classes.iter().any(|class| {
            class.name == call.primary
                && matches!(class.origin, Origin::Source { .. })
                && class
                    .annotations
                    .iter()
                    .any(|site| site.name == BOOT_APP && site.retention == Retention::Runtime)
        });
        if !is_configuration {
            return Err(unsupported(
                "UF0001",
                &format!(
                    "{}#{}{} with primary {} (expected a translated @SpringBootApplication)",
                    call.member.class, call.member.name, call.member.descriptor, call.primary
                ),
                call.file,
                call.line,
            ));
        }
    }
    let inputs = inputs(metadata)?;
    validation::preflight(metadata)?;
    let source_error = |error: &dyn std::fmt::Display| {
        let what = error.to_string();
        // Keep a nested preflight diagnostic (e.g. the H2 SQL compiler's UF0300)
        // together with its source site and issue identity. Wrapping its text
        // would splice the new location onto the original issue URL.
        if what.split_once(" unsupported ").is_some_and(|(code, _)| {
            code.strip_prefix("UF").is_some_and(|digits| {
                digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit())
            })
        }) {
            what
        } else {
            unsupported_site(inputs.annotation, &what)
        }
    };
    let env = inputs
        .environment
        .without_system_environment()
        .build()
        .map_err(|error| source_error(&error))?;
    validate_environment(
        inputs.annotation,
        inputs.servlet.is_some(),
        inputs.jdbc,
        inputs
            .servlet
            .as_ref()
            .is_some_and(servlet::Routes::has_views),
        !inputs.repositories.is_empty(),
        &env,
    )?;
    inputs
        .advice
        .validate(&env, inputs.jcache, inputs.caffeine)?;
    let factory = DefaultListableBeanFactory::new();
    for name in inputs.beans.names() {
        factory
            .register_bean_definition(BeanDefinition::builder::<Value>(name).build())
            .map_err(|error| source_error(&error))?;
    }
    inputs
        .plan
        .evaluate_build(&env, &factory)
        .map_err(|error| source_error(&error))?;
    if inputs.servlet.is_some() {
        BoundServlet::validate(&env).map_err(|error| source_error(&error))?;
        assets::Assets::cache_control(metadata, &env)?;
    }
    inputs.banner.text(&env)?;
    Ok(())
}

struct JavaContext {
    context: Arc<ApplicationContext>,
    beans: BTreeMap<String, Value>,
    servlet: Option<(BoundServlet, servlet::Routes)>,
    runtime: Option<BlockingRuntime>,
}

pub fn get_bean_named(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if name == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Name must not be null",
        ));
    }
    let Some(units) = heap.string_units(name) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = String::from_utf16(units).map_err(|e| {
        heap.throw_with_message("java.lang.IllegalArgumentException", &e.to_string())
    })?;
    let result = heap
        .native_mut::<JavaContext>(receiver)?
        .context
        .get_bean_named::<Value>(&name);
    result.map(|value| *value).map_err(|_| {
        heap.throw_with_message(
            "org.springframework.beans.factory.NoSuchBeanDefinitionException",
            &format!("No bean named '{name}' available"),
        )
    })
}

impl Drop for JavaContext {
    fn drop(&mut self) {
        if let Some(runtime) = &self.runtime {
            runtime.block_on(self.context.close_async());
        } else {
            self.context.close();
        }
    }
}

pub fn run(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [primary, argv] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Some(metadata) = heap.app_metadata() else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    let inputs = inputs(metadata)
        .map_err(|err| heap.throw_with_message("java.lang.IllegalStateException", &err))?;
    if heap.represented_class(primary) != Some(inputs.primary.name) {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "primary source does not match the translated Boot plan",
        ));
    }
    let Value::Int(length) = heap.array_length(argv)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut arguments = Vec::new();
    for index in 0..length {
        let value = heap.array_get(argv, index)?;
        let Some(units) = heap.string_units(value) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let arg = String::from_utf16(units).map_err(|error| {
            heap.throw_with_message("java.lang.IllegalArgumentException", &error.to_string())
        })?;
        arguments.push(arg);
    }
    let environment = inputs.environment.args(arguments);
    let active_env = environment.clone().build().map_err(|error| {
        heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
    })?;
    validate_environment(
        inputs.annotation,
        inputs.servlet.is_some(),
        inputs.jdbc,
        inputs
            .servlet
            .as_ref()
            .is_some_and(servlet::Routes::has_views),
        !inputs.repositories.is_empty(),
        &active_env,
    )
    .map_err(|e| heap.throw_with_message("java.lang.IllegalStateException", &e))?;
    let banner = inputs
        .banner
        .text(&active_env)
        .map_err(|error| heap.throw_with_message("java.lang.IllegalStateException", &error))?;
    let jcache = inputs
        .advice
        .validate(&active_env, inputs.jcache, inputs.caffeine)
        .map_err(|e| heap.throw_with_message("java.lang.IllegalStateException", &e))?
        .map(|names| jcache::Manager::new(heap, names))
        .transpose()?;
    let plan = if inputs.advice.has_cache() && jcache.is_none() {
        ultrafast_boot::cache::register(inputs.plan)
    } else {
        inputs.plan
    };
    let (native_jcache, java_jcache) = jcache.unzip();
    let needs_runtime_beans = !inputs.repositories.is_empty() || inputs.advice.has_cache();
    let mut beans = if !needs_runtime_beans {
        inputs
            .beans
            .create(heap, &active_env, BTreeMap::new(), &inputs.advice, None)?
    } else {
        BTreeMap::new()
    };
    let context_beans = beans.clone();
    let app = SpringApplication::new(plan)
        .observe_logging(inputs.servlet.is_some() && actuator::has_actuator(metadata))
        .banner(banner)
        .environment(environment)
        .configure(move |mut builder| {
            if let Some(manager) = native_jcache {
                builder = builder.register_definition(
                    BeanDefinition::builder::<jcache::Manager>("cacheManager")
                        .supplier(move || Arc::clone(&manager))
                        .provides::<dyn ultrafast_context_support::CacheManager>(|value| value)
                        .build(),
                );
            }
            for (name, bean) in context_beans {
                let source = Arc::new(bean);
                let definition = BeanDefinition::builder::<Value>(&name)
                    .supplier(move || Arc::clone(&source))
                    .build();
                builder = builder.register_definition(definition);
            }
            Ok(builder)
        });
    let runtime = (inputs.servlet.is_some() || inputs.jdbc.available())
        .then(BlockingRuntime::new)
        .transpose()
        .map_err(|error| {
            heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
        })?;
    let context = match &runtime {
        Some(runtime) => runtime.block_on(app.run()),
        None => app.run_blocking(),
    }
    .map_err(|error| {
        heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
    })?;
    if needs_runtime_beans {
        let initialize = |heap: &mut Heap| -> JavaResult<_> {
            let repositories = if !inputs.repositories.is_empty() {
                let source = context
                    .get_bean::<repository::DataSource>()
                    .map_err(|error| {
                        heap.throw_with_message(
                            "java.lang.IllegalStateException",
                            &error.to_string(),
                        )
                    })?;
                let handle = runtime
                    .as_ref()
                    .map(BlockingRuntime::handle)
                    .ok_or_else(|| heap.throw("java.lang.IllegalStateException"))?;
                let repositories = if source.driver() == repository::DatabaseDriver::PostgreSql {
                    inputs
                        .postgres_repositories
                        .ok_or_else(|| heap.throw("java.lang.IllegalStateException"))?
                } else {
                    inputs.repositories
                };
                repositories.install(heap, &source, handle, |interface| {
                    inputs.advice.proxies(interface)
                })?
            } else {
                BTreeMap::new()
            };
            let cache = inputs
                .advice
                .has_cache()
                .then(|| context.get_bean::<dyn ultrafast_context_support::CacheManager>())
                .transpose()
                .map_err(|error| {
                    heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
                })?;
            inputs.advice.install(heap, cache)?;
            let customizer = inputs
                .beans
                .customizer()
                .map_err(|e| heap.throw_with_message("java.lang.IllegalStateException", &e))?
                .zip(java_jcache);
            let beans =
                inputs
                    .beans
                    .create(heap, &active_env, repositories, &inputs.advice, customizer)?;
            for (name, &bean) in &beans {
                context
                    .bean_factory()
                    .register_singleton(name, Arc::new(bean))
                    .map_err(|error| {
                        heap.throw_with_message(
                            "java.lang.IllegalStateException",
                            &error.to_string(),
                        )
                    })?;
            }
            Ok(beans)
        };
        beans = match initialize(heap) {
            Ok(beans) => beans,
            Err(thrown) => {
                if let Some(runtime) = &runtime {
                    runtime.block_on(context.close_async());
                }
                return Err(thrown);
            }
        };
    }
    let source_error = |heap: &mut Heap, err: String| {
        heap.throw_with_message("java.lang.IllegalStateException", &err)
    };
    let chain = inputs
        .beans
        .security_factory(security::CHAIN)
        .map_err(|error| source_error(heap, error))?;
    let customizer = inputs
        .beans
        .security_factory(security::CUSTOMIZER)
        .map_err(|error| source_error(heap, error))?;
    let security = chain
        .map(|chain| security::Plan { chain, customizer }.install(heap, &beans, &active_env))
        .transpose()?;
    let servlet = inputs
        .servlet
        .map(|mut routes| {
            routes.security = security;
            BoundServlet::bind(&active_env).map(|bound| (bound, routes))
        })
        .transpose()
        .map_err(|error| {
            heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
        })?;
    let reference = heap.object(CONCRETE_CONTEXT, &[]);
    if servlet.is_some() {
        heap.schedule_launch(reference, launch_servlet)?;
    }
    heap.set_native_traced(
        reference,
        JavaContext {
            context: Arc::new(context),
            beans,
            servlet,
            runtime,
        },
        |state, visit| {
            state.beans.values().copied().for_each(&mut *visit);
            if let Some(security) = state
                .servlet
                .as_ref()
                .and_then(|(_, routes)| routes.security.as_ref())
            {
                security.roots().into_iter().for_each(visit);
            }
        },
    )?;
    Ok(reference)
}

fn launch_servlet(mut host: Box<dyn AppHost>, reference: Value) -> Result<(), String> {
    let state = host
        .heap()
        .native_mut::<JavaContext>(reference)
        .map_err(|e| format!("invalid Boot context: {e:?}"))?;
    let context = Arc::clone(&state.context);
    let (bound, routes) = state.servlet.take().ok_or("no prepared servlet")?;
    let runtime = state.runtime.take().ok_or("no prepared servlet runtime")?;
    let beans = state.beans.clone();
    let resolver = if routes.has_views() {
        Some(
            context
                .get_bean::<ultrafast_thymeleaf::spring::ThymeleafViewResolver>()
                .map_err(|error| error.to_string())?,
        )
    } else {
        None
    };
    let context_path = context
        .get_environment()
        .get_property_or("server.servlet.context-path", "")
        .map_err(|error| error.to_string())?;
    let actuator = context
        .get_beans_of_type::<ultrafast_actuator::Actuator>()
        .map_err(|error| error.to_string())?
        .into_iter()
        .next()
        .map(|(_, bean)| bean);
    let cache = assets::Assets::cache_control(host.metadata(), &context.get_environment())?;
    let dispatcher = assets::Assets::new(host.metadata())
        .mount(ultrafast_boot::web::mvc::Dispatcher::builder(), cache)?;
    let dispatcher = if let Some(actuator) = &actuator {
        actuator.mount_translated(dispatcher)
    } else {
        dispatcher
    };
    let messages = context
        .get_beans_of_type::<dyn ultrafast_boot::messages::MessageSource>()
        .map_err(|error| error.to_string())?
        .into_iter()
        .next()
        .map(|(_, bean)| bean);
    // The listener owns the context, including all translated singletons.
    host.heap()
        .set_static("ultrafast.boot.Servlet#context", reference);
    let dispatcher = routes.build(host, &beans, resolver, context_path, messages, dispatcher)?;
    if let Some(actuator) = actuator {
        actuator
            .translated_ready(&context, &dispatcher, runtime.threads())
            .map_err(|error| error.to_string())?;
    }
    bound
        .serve(&runtime, context, dispatcher)
        .map_err(|e| e.to_string())
}
