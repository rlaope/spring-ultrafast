//! Same-heap Spring Boot startup for a primary configuration class.
//!
//! The executable golden opts in to these bindings. The shipped registry does
//! not select this launcher until build preflight can verify every call site
//! and the generated servlet/bean integrations are available.
#![forbid(unsafe_code)]

pub mod validation;

use std::sync::Arc;
use ultrafast_boot::{
    AutoConfiguration, BootEnvironment, Condition, Plan, SpringApplication, unsupported,
};
use ultrafast_context::{ApplicationContext, BeanDefinition, DefaultListableBeanFactory};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, Origin,
    PackedResource, Retention, Value,
};

const BOOT_APP: &str = "org.springframework.boot.autoconfigure.SpringBootApplication";
const APPLICATION: &str = "org.springframework.boot.SpringApplication";
const CONTEXT: &str = "org.springframework.context.ConfigurableApplicationContext";
const CONCRETE_CONTEXT: &str =
    "org.springframework.context.annotation.AnnotationConfigApplicationContext";
const BANNER_MODE: &str = "spring.main.banner-mode";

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
    unsupported("UF0100", what, site.file, site.line)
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

struct Inputs {
    primary: &'static ClassMetadata,
    annotation: &'static AnnotationSite,
    bean_name: String,
    banner_origin: Option<(&'static PackedResource, usize)>,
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
    if let Some(site) = metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
        .flat_map(|class| {
            class
                .annotations
                .iter()
                .chain(class.methods.iter().flat_map(|method| method.annotations))
                .chain(class.fields.iter().flat_map(|field| field.annotations))
        })
        .find(|site| {
            site.retention == Retention::Runtime
                && site.name != BOOT_APP
                && (site.name.starts_with("org.springframework.")
                    || site.name.starts_with("jakarta."))
        })
    {
        return Err(unsupported_site(
            site,
            &format!("translated bean integration for {}", site.name),
        ));
    }
    if let Some(web) = metadata.classpath.iter().find(|class| {
        matches!(
            class.binary_name,
            "jakarta.servlet.Servlet" | "org.springframework.web.reactive.DispatcherHandler"
        )
    }) {
        return Err(unsupported_site(
            annotation,
            &format!("translated web startup with {}", web.binary_name),
        ));
    }
    let simple = primary.name.rsplit('.').next().unwrap_or(primary.name);
    let mut letters = simple.chars();
    let first = letters
        .next()
        .ok_or_else(|| unsupported_site(annotation, "empty primary class name"))?;
    let bean_name =
        if first.is_uppercase() && letters.clone().next().is_some_and(char::is_uppercase) {
            simple.to_owned()
        } else {
            first.to_lowercase().chain(letters).collect()
        };
    let mut environment = BootEnvironment::new();
    let mut banner_origin = None;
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
        if resource.path == "application.properties" {
            banner_origin = content
                .lines()
                .enumerate()
                .filter(|(_, line)| line.trim_start().starts_with(BANNER_MODE))
                .map(|(line, _)| (resource, line + 1))
                .last();
        }
        environment = environment.embedded(resource.path, content);
    }
    let (file, line) = banner_origin
        .map_or((annotation.file, annotation.line), |(resource, line)| {
            (resource.origin, line)
        });
    let plan = Plan::new()
        .classpath(
            metadata
                .classpath
                .iter()
                .map(|class| class.binary_name)
                .chain([primary.binary_name]),
        )
        .resources(metadata.resources.iter().map(|resource| resource.path))
        .configuration(
            AutoConfiguration::new("native.boot.Banner", Vec::new)
                .when(Condition::Classes(vec![primary.binary_name.to_owned()]))
                .validate_at_build(|env| {
                    SpringApplication::new(Plan::new()).write_banner(env, std::io::sink())
                })
                .origin(file, line),
        );
    Ok(Inputs {
        primary,
        annotation,
        bean_name,
        banner_origin,
        environment,
        plan,
    })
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
    let source_error = |error: &dyn std::fmt::Display| {
        let what = error.to_string();
        if what.starts_with("UF0100 unsupported ") {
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
    let factory = DefaultListableBeanFactory::new();
    factory
        .register_bean_definition(
            BeanDefinition::builder::<Value>(&inputs.bean_name)
                .stereotype(BOOT_APP)
                .build(),
        )
        .map_err(|error| source_error(&error))?;
    inputs
        .plan
        .evaluate_build(&env, &factory)
        .map_err(|error| source_error(&error))?;
    let mode = env
        .get_property_or(BANNER_MODE, "console")
        .map_err(|error| source_error(&error))?;
    if !mode.trim().eq_ignore_ascii_case("off") {
        let (file, line) = inputs.banner_origin.map_or(
            (inputs.annotation.file, inputs.annotation.line),
            |(resource, line)| (resource.origin, line),
        );
        return Err(unsupported(
            "UF0100",
            "translated Boot banner; only 'off' is implemented",
            file,
            line,
        ));
    }
    Ok(())
}

struct JavaContext(ApplicationContext);

impl Drop for JavaContext {
    fn drop(&mut self) {
        self.0.close();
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
    let active = environment
        .clone()
        .build()
        .and_then(|env| Ok(env.get_property_or(BANNER_MODE, "console")?))
        .map_err(|error| {
            heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
        })?;
    if !active.trim().eq_ignore_ascii_case("off") {
        return Err(heap.throw_with_message(
            "java.lang.IllegalStateException",
            "translated Boot banner mode must be off",
        ));
    }
    let source = Arc::new(heap.app_construct(inputs.primary.name, "()V", &[])?);
    let definition = BeanDefinition::builder::<Value>(inputs.bean_name)
        .stereotype(BOOT_APP)
        .supplier(move || Arc::clone(&source))
        .build();
    let context = SpringApplication::new(inputs.plan)
        .environment(environment)
        .configure(move |builder| Ok(builder.register_definition(definition)))
        .run_blocking()
        .map_err(|error| {
            heap.throw_with_message("java.lang.IllegalStateException", &error.to_string())
        })?;
    let reference = heap.object(CONCRETE_CONTEXT, &[]);
    heap.set_native(reference, JavaContext(context))?;
    Ok(reference)
}
