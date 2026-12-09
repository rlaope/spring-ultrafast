//! Build-time metadata and native bootstrap for Spring Boot applications.
#![forbid(unsafe_code)]

#[cfg(feature = "cache")]
pub mod cache;
mod condition;
pub mod condition_report;
mod config;
#[cfg(feature = "webmvc")]
pub mod jackson;
#[cfg(feature = "jdbc")]
pub mod jdbc;
pub mod logging;
pub mod messages;
mod random;
#[cfg(feature = "webmvc")]
pub mod runtime_threads;
#[cfg(feature = "validation")]
pub mod validation;
#[cfg(feature = "webmvc")]
pub mod web;

use condition::{Configure, apply_plan};
use std::{io::Write, sync::Arc};
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, ContextError, EnvError,
    StandardEnvironment,
};

pub use condition::{AutoConfiguration, BeanSelector, Condition, Plan, WebApplication};
pub use config::{BootEnvironment, Source};
pub use ultrafast_boot_macros::{ConfigurationProperties, auto_configuration};

#[derive(Debug, thiserror::Error)]
pub enum BootError {
    #[error("{0}")]
    Config(String),
    #[error(transparent)]
    Environment(#[from] EnvError),
    #[error(transparent)]
    Context(#[from] ContextError),
    #[error(transparent)]
    Beans(#[from] ultrafast_context::BeansError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// A property type registered by `EnableConfigurationProperties` metadata.
/// The generated Java constraint adapter implements `validate` when needed.
pub trait ConfigurationProperties: serde::de::DeserializeOwned + Send + Sync + 'static {
    const PREFIX: &'static str;
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

pub fn bind<T: ConfigurationProperties>(env: &StandardEnvironment) -> Result<T, BootError> {
    let value: T = env.bind(T::PREFIX)?;
    value.validate().map_err(|error| {
        BootError::Config(format!(
            "invalid configuration properties {}: {error}",
            T::PREFIX
        ))
    })?;
    Ok(value)
}

/// Compile-time configuration-props registration. The definition resolves and validates on refresh.
pub fn configuration_properties<T: ConfigurationProperties>(
    name: impl Into<String>,
) -> BeanDefinition {
    BeanDefinition::builder::<T>(name)
        .factory(|bf| {
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            bind::<T>(&env)
                .map(Arc::new)
                .map_err(|e| ultrafast_context::BeansError::User(Box::new(e)))
        })
        .build()
}

/// Native equivalent of `SpringApplication`: register user definitions before
/// applying auto-configuration and refresh on the context's blocking executor.
pub struct SpringApplication {
    plan: Plan,
    environment: BootEnvironment,
    configure: Vec<Configure>,
    banner: String,
    observe_logging: bool,
}

impl SpringApplication {
    pub fn new(plan: Plan) -> Self {
        Self {
            plan,
            environment: BootEnvironment::new(),
            configure: Vec::new(),
            banner: ":: Spring Ultrafast ::\n".into(),
            observe_logging: false,
        }
    }

    pub fn environment(mut self, environment: BootEnvironment) -> Self {
        self.environment = environment;
        self
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.environment = self.environment.args(args);
        self
    }

    pub fn configure(
        mut self,
        customize: impl FnOnce(
            ApplicationContextBuilder,
        ) -> Result<ApplicationContextBuilder, BootError>
        + Send
        + 'static,
    ) -> Self {
        self.configure.push(Box::new(customize));
        self
    }

    /// Generated launchers use this for the application class and its scan configuration.
    pub fn application<A: ultrafast_context::Application>(self) -> Self {
        self.configure(|builder| Ok(builder.application::<A>()))
    }

    pub fn observe_logging(mut self, observe: bool) -> Self {
        self.observe_logging = observe;
        self
    }

    pub fn banner(mut self, text: impl Into<String>) -> Self {
        self.banner = text.into();
        self
    }

    pub fn write_banner(
        &self,
        early: &StandardEnvironment,
        mut writer: impl Write,
    ) -> Result<(), BootError> {
        let mode = early.get_property_or("spring.main.banner-mode", "console")?;
        match mode.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(()),
            "console" => {
                let text = early.resolve_placeholders(&self.banner)?;
                writer.write_all(text.as_bytes())?;
                Ok(())
            }
            "log" => {
                log::info!(target: "org.springframework.boot.SpringApplication", "{}", early.resolve_placeholders(&self.banner)?);
                Ok(())
            }
            _ => Err(BootError::Config(
                "spring.main.banner-mode must be off, console or log".into(),
            )),
        }
    }

    pub async fn run(self) -> Result<ApplicationContext, BootError> {
        Ok(self.prepare()?.refresh_async().await?)
    }

    /// Start a non-servlet context on the caller's thread, for synchronous launchers.
    pub fn run_blocking(self) -> Result<ApplicationContext, BootError> {
        Ok(self.prepare()?.refresh()?)
    }

    fn prepare(self) -> Result<ApplicationContextBuilder, BootError> {
        let early = self.environment.load(false)?;
        logging::LoggingLevels::from_environment(&early)?.initialize(self.observe_logging)?;
        let env = Arc::new(self.environment.build()?);
        let mut builder = ApplicationContextBuilder::new().shared_environment(Arc::clone(&env));
        for configure in self.configure {
            builder = configure(builder)?;
        }
        let builder = apply_plan(self.plan, env, builder);
        let mode = early.get_property_or("spring.main.banner-mode", "console")?;
        print_banner(&self.banner, &early, &mode, std::io::stdout().lock())?;
        Ok(builder)
    }
}

fn print_banner(
    text: &str,
    env: &StandardEnvironment,
    mode: &str,
    mut writer: impl Write,
) -> Result<(), BootError> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "off" => Ok(()),
        "console" => {
            writer.write_all(env.resolve_placeholders(text)?.as_bytes())?;
            Ok(())
        }
        "log" => {
            log::info!(target: "org.springframework.boot.SpringApplication", "{}", env.resolve_placeholders(text)?);
            Ok(())
        }
        _ => Err(BootError::Config(
            "spring.main.banner-mode must be off, console or log".into(),
        )),
    }
}

/// Diagnostic for a translator or build-time planner that cannot preserve behavior.
pub fn unsupported(code: &str, what: &str, file: &str, line: usize) -> String {
    unsupported_api(code, what, what, file, line)
}

/// Give the CLI the declaring API separately from the rejection explanation.
pub fn unsupported_api(code: &str, fqn: &str, what: &str, file: &str, line: usize) -> String {
    fn encode(text: &str) -> String {
        let mut out = String::new();
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                out.push(char::from(byte));
            } else {
                use std::fmt::Write as _;
                let _ = write!(out, "%{byte:02X}");
            }
        }
        out
    }
    format!(
        "{code} unsupported {what} at {file}:{line}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title={}&fqn={}&uf-code={}",
        encode(&format!("{code} unsupported {what}")),
        encode(fqn),
        encode(code)
    )
}
