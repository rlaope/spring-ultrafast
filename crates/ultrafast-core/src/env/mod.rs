//! The environment abstraction. Spring: `org.springframework.core.env` (`Environment`,
//! `ConfigurableEnvironment`, `StandardEnvironment`, `PropertySourcesPropertyResolver`,
//! `Profiles`) plus the Spring Boot pieces the spec needs: `application.yml` /
//! `application.properties` / `application-{profile}.*` loading and typed binding.
//!
//! Property sources, highest precedence first, for an environment built with
//! [`StandardEnvironment::builder`]:
//!
//! 1. `commandLineArgs` (`--key=value`)
//! 2. `systemEnvironment` (relaxed names: `SERVER_PORT` answers `server.port`)
//! 3. `application-{profile}.yml|yaml|properties` (later active profiles win)
//! 4. `application.yml|yaml|properties`
//! 5. `defaultProperties`
//!
//! Active profiles come from `ultrafast.profiles.active` (env var `ULTRAFAST_PROFILES_ACTIVE`,
//! `--ultrafast.profiles.active=..`) or Spring's `spring.profiles.active` alias.

mod bind;
mod config;
mod profiles;
mod source;

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

pub use bind::{BindError, PropertyTree};
pub use config::{parse_properties, parse_yaml};
pub use profiles::Profiles;
pub use source::{
    CommandLineArgs, MapPropertySource, MutablePropertySources, PropertySource,
    SimpleCommandLinePropertySource, SystemEnvironmentPropertySource,
};

use crate::convert::{ConversionError, DefaultConversionService};
use crate::placeholder::{PlaceholderParser, PlaceholderResolutionError};

/// Spring: `StandardEnvironment.SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME`.
pub const SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME: &str = "systemEnvironment";
/// Spring: `CommandLinePropertySource.COMMAND_LINE_PROPERTY_SOURCE_NAME`.
pub const COMMAND_LINE_PROPERTY_SOURCE_NAME: &str = "commandLineArgs";
/// Spring Boot: `DefaultPropertiesPropertySource.NAME`.
pub const DEFAULT_PROPERTIES_PROPERTY_SOURCE_NAME: &str = "defaultProperties";
/// Spring: `AbstractEnvironment.ACTIVE_PROFILES_PROPERTY_NAME`.
pub const ACTIVE_PROFILES_PROPERTY_NAME: &str = "spring.profiles.active";
/// spring-ultrafast's own name for the active profiles (checked before the Spring alias).
pub const ULTRAFAST_ACTIVE_PROFILES_PROPERTY_NAME: &str = "ultrafast.profiles.active";
/// Spring: `AbstractEnvironment.DEFAULT_PROFILES_PROPERTY_NAME`.
pub const DEFAULT_PROFILES_PROPERTY_NAME: &str = "spring.profiles.default";
/// spring-ultrafast's own name for the default profiles.
pub const ULTRAFAST_DEFAULT_PROFILES_PROPERTY_NAME: &str = "ultrafast.profiles.default";
/// Spring: `AbstractEnvironment.RESERVED_DEFAULT_PROFILE_NAME`.
pub const RESERVED_DEFAULT_PROFILE_NAME: &str = "default";

/// Environment errors. `Display` starts with the Spring exception name.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EnvError {
    /// Spring: `IllegalArgumentException`.
    #[error("IllegalArgumentException: {0}")]
    IllegalArgument(String),
    /// Spring: `PlaceholderResolutionException` (an `IllegalArgumentException`).
    #[error("IllegalArgumentException: {0}")]
    Placeholder(#[from] PlaceholderResolutionError),
    /// Spring: `IllegalStateException` (e.g. a required key is missing).
    #[error("IllegalStateException: {0}")]
    IllegalState(String),
    /// Spring: `MissingRequiredPropertiesException`.
    #[error(
        "MissingRequiredPropertiesException: The following properties were declared as required but could not be resolved: [{}]",
        .0.join(", ")
    )]
    MissingRequiredProperties(Vec<String>),
    /// Spring: `ConverterNotFoundException` / `ConversionFailedException`.
    #[error(transparent)]
    Conversion(#[from] ConversionError),
    /// Spring Boot: `org.springframework.boot.context.properties.bind.BindException`.
    #[error(transparent)]
    Bind(#[from] BindError),
}

impl EnvError {
    /// An `IllegalArgumentException`.
    pub fn illegal_argument(msg: impl Into<String>) -> EnvError {
        EnvError::IllegalArgument(msg.into())
    }
}

type ProfileValidator = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Spring: `org.springframework.core.env.StandardEnvironment` (with the
/// `ConfigurableEnvironment` and `ConfigurablePropertyResolver` methods).
///
/// Thread-safe and shared as `Arc<Environment>`; beans inject it like any other dependency.
pub struct StandardEnvironment {
    sources: MutablePropertySources,
    active: RwLock<Vec<String>>,
    defaults: RwLock<Vec<String>>,
    conversion: RwLock<Arc<DefaultConversionService>>,
    ignore_unresolvable_nested: AtomicBool,
    required: RwLock<Vec<String>>,
    validator: RwLock<Option<ProfileValidator>>,
}

/// Spring: `org.springframework.core.env.Environment`.
pub type Environment = StandardEnvironment;

impl std::fmt::Debug for StandardEnvironment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StandardEnvironment")
            .field("activeProfiles", &*read(&self.active))
            .field("defaultProfiles", &*read(&self.defaults))
            .field("propertySources", &self.sources)
            .finish()
    }
}

impl Default for StandardEnvironment {
    fn default() -> Self {
        Self::new()
    }
}

fn read<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

fn write<T>(l: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(|e| e.into_inner())
}

fn comma_list(s: &str) -> Vec<String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    s.split(',')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

impl StandardEnvironment {
    /// Spring: `new StandardEnvironment()`: one `systemEnvironment` source (Rust has no JVM
    /// system properties).
    pub fn new() -> Self {
        let env = Self::empty();
        env.sources
            .add_last(SystemEnvironmentPropertySource::system());
        env
    }

    /// An environment with no property sources (Spring: `new AbstractEnvironment() {}`).
    pub fn empty() -> Self {
        StandardEnvironment {
            sources: MutablePropertySources::new(),
            active: RwLock::new(Vec::new()),
            defaults: RwLock::new(vec![RESERVED_DEFAULT_PROFILE_NAME.to_string()]),
            conversion: RwLock::new(Arc::new(DefaultConversionService::new())),
            ignore_unresolvable_nested: AtomicBool::new(false),
            required: RwLock::new(Vec::new()),
            validator: RwLock::new(None),
        }
    }

    /// Builder that loads command-line args, environment variables, `application*.yml|properties`
    /// and default properties (Spring Boot's `SpringApplication#prepareEnvironment`).
    pub fn builder() -> EnvironmentBuilder {
        EnvironmentBuilder::default()
    }

    /// Spring: `getPropertySources`.
    pub fn property_sources(&self) -> &MutablePropertySources {
        &self.sources
    }

    // ------------------------------------------------------------------ profiles

    /// Replaces the profile name validation (Spring: overriding
    /// `AbstractEnvironment#validateProfile` in a subclass). The built-in checks run first.
    pub fn set_profile_validator(
        &self,
        f: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static,
    ) {
        *write(&self.validator) = Some(Arc::new(f));
    }

    fn validate_profile(&self, profile: &str) -> Result<(), EnvError> {
        if profile.trim().is_empty() {
            return Err(EnvError::illegal_argument(format!(
                "Invalid profile [{profile}]: must contain text"
            )));
        }
        if profile.starts_with('!') {
            return Err(EnvError::illegal_argument(format!(
                "Invalid profile [{profile}]: must not begin with ! operator"
            )));
        }
        if let Some(v) = read(&self.validator).clone() {
            v(profile).map_err(EnvError::IllegalArgument)?;
        }
        Ok(())
    }

    fn profiles_property(&self, ours: &str, spring: &str) -> Result<Option<String>, EnvError> {
        match self.get_property(ours)? {
            Some(v) => Ok(Some(v)),
            None => self.get_property(spring),
        }
    }

    /// Spring: `getActiveProfiles`: explicitly set profiles, else the `ultrafast.profiles.active`
    /// / `spring.profiles.active` property.
    pub fn get_active_profiles(&self) -> Result<Vec<String>, EnvError> {
        if read(&self.active).is_empty() {
            if let Some(p) = self.profiles_property(
                ULTRAFAST_ACTIVE_PROFILES_PROPERTY_NAME,
                ACTIVE_PROFILES_PROPERTY_NAME,
            )? {
                if !p.trim().is_empty() {
                    self.set_active_profiles(&comma_list(&p))?;
                }
            }
        }
        Ok(read(&self.active).clone())
    }

    /// Spring: `setActiveProfiles`.
    pub fn set_active_profiles<S: AsRef<str>>(&self, profiles: &[S]) -> Result<(), EnvError> {
        for p in profiles {
            self.validate_profile(p.as_ref())?;
        }
        let mut a = write(&self.active);
        a.clear();
        for p in profiles {
            if !a.iter().any(|x| x == p.as_ref()) {
                a.push(p.as_ref().to_string());
            }
        }
        Ok(())
    }

    /// Spring: `addActiveProfile`.
    pub fn add_active_profile(&self, profile: &str) -> Result<(), EnvError> {
        self.validate_profile(profile)?;
        self.get_active_profiles()?;
        let mut a = write(&self.active);
        if !a.iter().any(|x| x == profile) {
            a.push(profile.to_string());
        }
        Ok(())
    }

    /// Spring: `getDefaultProfiles`: `["default"]` unless set or given by
    /// `ultrafast.profiles.default` / `spring.profiles.default`.
    pub fn get_default_profiles(&self) -> Result<Vec<String>, EnvError> {
        let reserved = *read(&self.defaults) == [RESERVED_DEFAULT_PROFILE_NAME];
        if reserved {
            if let Some(p) = self.profiles_property(
                ULTRAFAST_DEFAULT_PROFILES_PROPERTY_NAME,
                DEFAULT_PROFILES_PROPERTY_NAME,
            )? {
                if !p.trim().is_empty() {
                    self.set_default_profiles(&comma_list(&p))?;
                }
            }
        }
        Ok(read(&self.defaults).clone())
    }

    /// Spring: `setDefaultProfiles`.
    pub fn set_default_profiles<S: AsRef<str>>(&self, profiles: &[S]) -> Result<(), EnvError> {
        for p in profiles {
            self.validate_profile(p.as_ref())?;
        }
        let mut d = write(&self.defaults);
        d.clear();
        for p in profiles {
            if !d.iter().any(|x| x == p.as_ref()) {
                d.push(p.as_ref().to_string());
            }
        }
        Ok(())
    }

    /// Spring: `isProfileActive`: active, or a default profile while no profile is active.
    pub fn is_profile_active(&self, profile: &str) -> Result<bool, EnvError> {
        self.validate_profile(profile)?;
        let active = self.get_active_profiles()?;
        Ok(active.iter().any(|p| p == profile)
            || (active.is_empty() && self.get_default_profiles()?.iter().any(|p| p == profile)))
    }

    /// Spring: `acceptsProfiles(Profiles)`.
    pub fn accepts_profiles(&self, profiles: &Profiles) -> Result<bool, EnvError> {
        let err = std::cell::RefCell::new(None);
        let r = profiles.matches(&|p| match self.is_profile_active(p) {
            Ok(b) => b,
            Err(e) => {
                err.borrow_mut().get_or_insert(e);
                false
            }
        });
        match err.into_inner() {
            Some(e) => Err(e),
            None => Ok(r),
        }
    }

    /// Spring: `matchesProfiles(String...)`: profile expressions such as `"dev"`, `"!prod"`,
    /// `"a & (b | c)"`.
    pub fn matches_profiles<S: AsRef<str>>(&self, expressions: &[S]) -> Result<bool, EnvError> {
        self.accepts_profiles(&Profiles::of(expressions)?)
    }

    /// Spring: `ConfigurableEnvironment#merge(parent)`: parent sources are appended unless one
    /// with the same name exists; parent active and default profiles are added.
    pub fn merge(&self, parent: &StandardEnvironment) -> Result<(), EnvError> {
        for ps in parent.sources.iter() {
            if !self.sources.contains(ps.name()) {
                self.sources.add_last_arc(ps);
            }
        }
        let pa = parent.get_active_profiles()?;
        if !pa.is_empty() {
            let mut a = write(&self.active);
            for p in pa {
                if !a.contains(&p) {
                    a.push(p);
                }
            }
        }
        let pd = parent.get_default_profiles()?;
        if !pd.is_empty() {
            let mut d = write(&self.defaults);
            d.retain(|p| p != RESERVED_DEFAULT_PROFILE_NAME);
            for p in pd {
                if !d.contains(&p) {
                    d.push(p);
                }
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- properties

    /// Raw lookup without placeholder resolution (first source wins).
    pub fn get_raw_property(&self, key: &str) -> Option<String> {
        self.sources
            .iter()
            .iter()
            .find_map(|ps| ps.get_property(key))
    }

    /// Spring: `containsProperty`.
    pub fn contains_property(&self, key: &str) -> bool {
        self.sources
            .iter()
            .iter()
            .any(|ps| ps.contains_property(key))
    }

    /// Spring: `getProperty(key)`: nested placeholders in the value are resolved.
    pub fn get_property(&self, key: &str) -> Result<Option<String>, EnvError> {
        match self.get_raw_property(key) {
            Some(v) => self.resolve_nested(&v).map(Some),
            None => Ok(None),
        }
    }

    /// Spring: `getProperty(key, defaultValue)`.
    pub fn get_property_or(&self, key: &str, default: &str) -> Result<String, EnvError> {
        Ok(self
            .get_property(key)?
            .unwrap_or_else(|| default.to_string()))
    }

    /// Spring: `getProperty(key, Class<T>)`: converted with the conversion service
    /// (`Ok(None)` when absent or converted to Spring's `null`, e.g. `""` to a number).
    pub fn get_property_as<T: Any>(&self, key: &str) -> Result<Option<T>, EnvError> {
        match self.get_property(key)? {
            Some(v) => Ok(read(&self.conversion).convert_str::<T>(&v)?),
            None => Ok(None),
        }
    }

    /// Spring: `getProperty(key, Class<T>, defaultValue)`.
    pub fn get_property_as_or<T: Any>(&self, key: &str, default: T) -> Result<T, EnvError> {
        Ok(self.get_property_as::<T>(key)?.unwrap_or(default))
    }

    /// Spring: `getProperty(key, String[].class)` / `List.class`: comma-delimited and converted.
    pub fn get_property_vec<T: Any>(&self, key: &str) -> Result<Option<Vec<T>>, EnvError> {
        match self.get_property(key)? {
            Some(v) => Ok(Some(read(&self.conversion).convert_str_to_vec::<T>(&v)?)),
            None => Ok(None),
        }
    }

    /// Spring: `getRequiredProperty(key)`.
    pub fn get_required_property(&self, key: &str) -> Result<String, EnvError> {
        self.get_property(key)?
            .ok_or_else(|| EnvError::IllegalState(format!("Required key '{key}' not found")))
    }

    /// Spring: `getRequiredProperty(key, Class<T>)`.
    pub fn get_required_property_as<T: Any>(&self, key: &str) -> Result<T, EnvError> {
        self.get_property_as::<T>(key)?
            .ok_or_else(|| EnvError::IllegalState(format!("Required key '{key}' not found")))
    }

    /// Spring: `getRequiredProperty(key, String[].class)`.
    pub fn get_required_property_vec<T: Any>(&self, key: &str) -> Result<Vec<T>, EnvError> {
        self.get_property_vec::<T>(key)?
            .ok_or_else(|| EnvError::IllegalState(format!("Required key '{key}' not found")))
    }

    fn resolve_with(&self, text: &str, ignore: bool) -> Result<String, EnvError> {
        let parser = PlaceholderParser::standard(ignore);
        Ok(parser.replace_placeholders(text, &|k| self.get_raw_property(k))?)
    }

    fn resolve_nested(&self, value: &str) -> Result<String, EnvError> {
        let ignore = self.ignore_unresolvable_nested.load(Ordering::Relaxed);
        self.resolve_with(value, ignore)
    }

    /// Spring: `resolvePlaceholders`: unresolvable placeholders without a default are left as is.
    pub fn resolve_placeholders(&self, text: &str) -> Result<String, EnvError> {
        self.resolve_with(text, true)
    }

    /// Spring: `resolveRequiredPlaceholders`: an unresolvable placeholder is an error
    /// (`IllegalArgumentException: Could not resolve placeholder 'x' in value "${x}"`).
    pub fn resolve_required_placeholders(&self, text: &str) -> Result<String, EnvError> {
        self.resolve_with(text, false)
    }

    /// Spring: `setIgnoreUnresolvableNestedPlaceholders`.
    pub fn set_ignore_unresolvable_nested_placeholders(&self, ignore: bool) {
        self.ignore_unresolvable_nested
            .store(ignore, Ordering::Relaxed);
    }

    /// Spring: `setRequiredProperties`.
    pub fn set_required_properties<S: AsRef<str>>(&self, keys: &[S]) {
        let mut r = write(&self.required);
        for k in keys {
            r.push(k.as_ref().to_string());
        }
    }

    /// Spring: `validateRequiredProperties`.
    pub fn validate_required_properties(&self) -> Result<(), EnvError> {
        let missing: Vec<String> = read(&self.required)
            .iter()
            .filter(|k| self.get_raw_property(k).is_none())
            .cloned()
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(EnvError::MissingRequiredProperties(missing))
        }
    }

    /// Spring: `getConversionService`.
    pub fn conversion_service(&self) -> Arc<DefaultConversionService> {
        read(&self.conversion).clone()
    }

    /// Spring: `setConversionService`.
    pub fn set_conversion_service(&self, cs: Arc<DefaultConversionService>) {
        *write(&self.conversion) = cs;
    }

    /// Every property name visible in enumerable sources (environment variable names are
    /// also offered in relaxed form: `APP_NAME` -> `app.name`).
    pub fn property_names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for ps in self.sources.iter() {
            let Some(names) = ps.property_names() else {
                continue;
            };
            let relaxed = ps.name() == SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME;
            for n in names {
                let n = if relaxed {
                    n.to_lowercase().replace('_', ".")
                } else {
                    n
                };
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        out
    }

    /// Spring Boot: `Binder.get(env).bind(prefix, T.class)` (`@ConfigurationProperties`):
    /// deserializes every property under `prefix.` into `T` with serde. Values are strings
    /// converted on demand; kebab-case keys match snake_case fields; `a[0]` and comma-separated
    /// values bind to sequences.
    pub fn bind<T: serde::de::DeserializeOwned>(&self, prefix: &str) -> Result<T, EnvError> {
        let mut tree = PropertyTree::default();
        let dotted = if prefix.is_empty() {
            String::new()
        } else {
            format!("{prefix}.")
        };
        for name in self.property_names() {
            let Some(rest) = name.strip_prefix(&dotted) else {
                continue;
            };
            if rest.is_empty() {
                continue;
            }
            if let Some(v) = self.get_property(&name)? {
                tree.insert(rest, v);
            }
        }
        T::deserialize(tree).map_err(|e| {
            EnvError::Bind(BindError {
                prefix: prefix.to_string(),
                target: std::any::type_name::<T>(),
                reason: e.to_string(),
            })
        })
    }
}

/// Builder for a fully loaded [`StandardEnvironment`]. Spring Boot: `SpringApplication`'s
/// environment preparation + `ConfigDataEnvironment`.
#[derive(Default)]
pub struct EnvironmentBuilder {
    args: Option<Vec<String>>,
    skip_system_environment: bool,
    embedded: Vec<(String, String)>,
    dirs: Vec<std::path::PathBuf>,
    defaults: Vec<(String, String)>,
    profiles: Vec<String>,
}

impl EnvironmentBuilder {
    /// Command-line arguments (without the program name), e.g. `std::env::args().skip(1)`.
    pub fn args<I: IntoIterator<Item = S>, S: Into<String>>(mut self, args: I) -> Self {
        self.args = Some(args.into_iter().map(Into::into).collect());
        self
    }

    /// Leaves out the `systemEnvironment` source (Spring: `spring.getenv.ignore`).
    pub fn ignore_system_environment(mut self) -> Self {
        self.skip_system_environment = true;
        self
    }

    /// A config file embedded in the binary (Spring Boot: `classpath:application.yml`). `name`
    /// is the file name (`application.yml`, `application-dev.properties`, ...).
    pub fn embedded_config(mut self, name: &str, content: &str) -> Self {
        self.embedded.push((name.to_string(), content.to_string()));
        self
    }

    /// A directory searched for `application*.yml|yaml|properties` (Spring Boot: `file:./config/`).
    /// Files there override embedded ones.
    pub fn config_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.dirs.push(dir.into());
        self
    }

    /// Spring Boot: `SpringApplication#setDefaultProperties`.
    pub fn default_property(mut self, key: &str, value: &str) -> Self {
        self.defaults.push((key.to_string(), value.to_string()));
        self
    }

    /// Profiles activated in code (Spring Boot: `SpringApplication#setAdditionalProfiles`).
    pub fn active_profiles<S: AsRef<str>>(mut self, profiles: &[S]) -> Self {
        self.profiles
            .extend(profiles.iter().map(|p| p.as_ref().to_string()));
        self
    }

    fn load_named(&self, base: &str) -> Result<Vec<MapPropertySource>, EnvError> {
        // Lowest precedence first: embedded, then directories in order.
        let mut out = Vec::new();
        for ext in ["yaml", "yml", "properties"] {
            let file = format!("{base}.{ext}");
            if let Some((_, content)) = self.embedded.iter().rev().find(|(n, _)| *n == file) {
                out.push(config::load(
                    &format!("Config resource 'classpath:{file}'"),
                    &file,
                    content,
                )?);
            }
        }
        for dir in &self.dirs {
            for ext in ["yaml", "yml", "properties"] {
                let path = dir.join(format!("{base}.{ext}"));
                if path.is_file() {
                    let content = std::fs::read_to_string(&path).map_err(|e| {
                        EnvError::IllegalState(format!(
                            "Failed to read config file '{}': {e}",
                            path.display()
                        ))
                    })?;
                    out.push(config::load(
                        &format!("Config resource 'file:{}'", path.display()),
                        &path.to_string_lossy(),
                        &content,
                    )?);
                }
            }
        }
        Ok(out)
    }

    /// Loads every source and resolves the active profiles.
    pub fn build(self) -> Result<StandardEnvironment, EnvError> {
        let env = StandardEnvironment::empty();
        if let Some(args) = &self.args {
            env.sources
                .add_last(SimpleCommandLinePropertySource::new(args)?);
        }
        if !self.skip_system_environment {
            env.sources
                .add_last(SystemEnvironmentPropertySource::system());
        }
        // Base config, highest precedence first.
        let base = self.load_named("application")?;
        let base_names: Vec<String> = base.iter().map(|s| s.name().to_string()).collect();
        for s in base.into_iter().rev() {
            env.sources.add_last(s);
        }
        if !self.defaults.is_empty() {
            env.sources.add_last(MapPropertySource::from_pairs(
                DEFAULT_PROPERTIES_PROPERTY_SOURCE_NAME,
                self.defaults.clone(),
            ));
        }
        // Profiles: from code, then from properties (args, env, application.yml).
        let mut active = env.get_active_profiles()?;
        for p in &self.profiles {
            if !active.contains(p) {
                active.push(p.clone());
            }
        }
        env.set_active_profiles(&active)?;
        let effective = if active.is_empty() {
            env.get_default_profiles()?
        } else {
            active
        };
        // Profile-specific files go above the base config; later profiles win. Collect them
        // lowest precedence first, then insert highest first in front of the anchor.
        let mut profiled = Vec::new();
        for p in &effective {
            profiled.extend(self.load_named(&format!("application-{p}"))?);
        }
        let anchor = base_names.last().cloned().or_else(|| {
            env.sources
                .contains(DEFAULT_PROPERTIES_PROPERTY_SOURCE_NAME)
                .then(|| DEFAULT_PROPERTIES_PROPERTY_SOURCE_NAME.to_string())
        });
        for s in profiled.into_iter().rev() {
            match &anchor {
                Some(a) => env.sources.add_before(a, s)?,
                None => env.sources.add_last(s),
            }
        }
        Ok(env)
    }
}
