//! Environment integration for the container: `@Value` resolution, `@Profile` conditions,
//! `@ConfigurationProperties` binding. Spring: `AbstractApplicationContext#getEnvironment`,
//! `PropertySourcesPlaceholderConfigurer`, `ProfileCondition`, Spring Boot's
//! `ConfigurationPropertiesBindingPostProcessor`.

use std::any::Any;
use std::sync::Arc;

use ultrafast_beans::{BeanDefinition, BeansError, DefaultListableBeanFactory};
use ultrafast_core::env::EnvironmentBuilder;
use ultrafast_core::{EnvError, Profiles, StandardEnvironment};

/// A `#[profile("..")]` condition on a bean definition (stored as a definition extension).
/// Spring: `@Profile` / `ProfileCondition`: the bean is registered only when the expressions
/// match the active profiles (`"dev"`, `"!prod"`, `"a & (b | c)"`).
#[derive(Clone, Debug)]
pub struct ProfileCondition(pub Vec<&'static str>);

impl ProfileCondition {
    /// Attaches the condition to a definition.
    pub fn attach(self, def: &mut BeanDefinition) {
        def.set_extension(self);
    }

    /// Whether `def` should be registered in `env`. Definitions without a condition always are.
    pub fn accepts(def: &BeanDefinition, env: &StandardEnvironment) -> Result<bool, EnvError> {
        match def.extension::<ProfileCondition>() {
            Some(c) => env.accepts_profiles(&Profiles::of(&c.0)?),
            None => Ok(true),
        }
    }
}

fn env_of(bf: &DefaultListableBeanFactory) -> Result<Arc<StandardEnvironment>, BeansError> {
    bf.inject::<StandardEnvironment>(None, None)
}

fn user(e: EnvError) -> BeansError {
    BeansError::User(Box::new(e))
}

/// Resolves a `#[value("${key:default}")]` field of type `T` (generated code).
/// Spring: `@Value` via `AutowiredAnnotationBeanPostProcessor` + the embedded value resolver.
/// An unresolvable placeholder fails bean creation with
/// `IllegalArgumentException: Could not resolve placeholder 'key' in value "${key}"`.
pub fn resolve_value<T: Any>(bf: &DefaultListableBeanFactory, expr: &str) -> Result<T, BeansError> {
    let env = env_of(bf)?;
    let s = env.resolve_required_placeholders(expr).map_err(user)?;
    match env
        .conversion_service()
        .convert_str::<T>(&s)
        .map_err(|e| user(e.into()))?
    {
        Some(v) => Ok(v),
        None => Err(BeansError::User(
            format!(
                "IllegalArgumentException: value '{s}' of {expr} converts to null for type {}",
                std::any::type_name::<T>()
            )
            .into(),
        )),
    }
}

/// `Option<T>` field: `None` when the resolved value is empty (Spring: `@Value` into
/// `Optional<T>`). Unresolvable placeholders still fail.
pub fn resolve_value_opt<T: Any>(
    bf: &DefaultListableBeanFactory,
    expr: &str,
) -> Result<Option<T>, BeansError> {
    let env = env_of(bf)?;
    let s = env.resolve_required_placeholders(expr).map_err(user)?;
    env.conversion_service()
        .convert_str::<T>(&s)
        .map_err(|e| user(e.into()))
}

/// `Vec<T>` field: comma-separated elements, each converted (Spring: `@Value` into a `List<T>`
/// or array).
pub fn resolve_value_vec<T: Any>(
    bf: &DefaultListableBeanFactory,
    expr: &str,
) -> Result<Vec<T>, BeansError> {
    let env = env_of(bf)?;
    let s = env.resolve_required_placeholders(expr).map_err(user)?;
    env.conversion_service()
        .convert_str_to_vec::<T>(&s)
        .map_err(|e| user(e.into()))
}

/// Binds a `#[configuration_properties(prefix = "..")]` type (generated code).
pub fn bind_properties<T: serde::de::DeserializeOwned + Send + Sync + 'static>(
    bf: &DefaultListableBeanFactory,
    prefix: &str,
) -> Result<Arc<T>, BeansError> {
    env_of(bf)?.bind::<T>(prefix).map(Arc::new).map_err(user)
}

/// The environment Spring Boot would prepare for application `A`: command-line `args`,
/// environment variables, `application*.yml|yaml|properties` embedded from the crate's
/// `resources/` directory by `#[application]`, then files in `./` and `./config/` (which
/// override the embedded ones). Call `.build()` on the result.
pub fn environment_for<A: crate::Application, I, S>(args: I) -> EnvironmentBuilder
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut b = StandardEnvironment::builder().args(args);
    for (name, content) in A::EMBEDDED_CONFIG {
        b = b.embedded_config(name, content);
    }
    b.config_dir(".").config_dir("config")
}
