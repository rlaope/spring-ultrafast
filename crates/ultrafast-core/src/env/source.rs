//! Property sources. Spring: `org.springframework.core.env.PropertySource`,
//! `MapPropertySource`, `SystemEnvironmentPropertySource`, `SimpleCommandLinePropertySource`,
//! `CommandLineArgs`, `MutablePropertySources`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, RwLock};

use super::EnvError;

/// Spring: `org.springframework.core.env.PropertySource` (string-valued).
///
/// Sources that can list their keys return `Some` from [`property_names`](Self::property_names)
/// (Spring: `EnumerablePropertySource`).
pub trait PropertySource: Send + Sync {
    /// Spring: `getName`.
    fn name(&self) -> &str;
    /// Spring: `getProperty` (`None` = Spring's `null`).
    fn get_property(&self, key: &str) -> Option<String>;
    /// Spring: `containsProperty`.
    fn contains_property(&self, key: &str) -> bool {
        self.get_property(key).is_some()
    }
    /// Spring: `EnumerablePropertySource#getPropertyNames`; `None` if the source cannot list keys.
    fn property_names(&self) -> Option<Vec<String>> {
        None
    }
}

impl fmt::Debug for dyn PropertySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PropertySource {{name='{}'}}", self.name())
    }
}

#[derive(Default)]
struct MapInner {
    keys: Vec<String>,
    values: HashMap<String, String>,
}

/// Spring: `MapPropertySource` / `PropertiesPropertySource` / `MockPropertySource`.
///
/// Clones share the same map, so a source can be changed after it was added to an environment
/// (Spring resolves properties on every lookup; nothing is cached).
#[derive(Clone)]
pub struct MapPropertySource {
    name: String,
    inner: Arc<RwLock<MapInner>>,
}

impl fmt::Debug for MapPropertySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MapPropertySource {{name='{}'}}", self.name)
    }
}

impl MapPropertySource {
    /// Empty source. Spring: `new MapPropertySource(name, new HashMap<>())`.
    pub fn new(name: impl Into<String>) -> Self {
        MapPropertySource {
            name: name.into(),
            inner: Arc::default(),
        }
    }

    /// Source with initial entries (insertion order kept for [`PropertySource::property_names`]).
    pub fn from_pairs<K: Into<String>, V: Into<String>>(
        name: impl Into<String>,
        pairs: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        let s = Self::new(name);
        for (k, v) in pairs {
            s.set(k, v);
        }
        s
    }

    /// Spring: `MockPropertySource#withProperty` (builder style).
    pub fn with_property(self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.set(key, value);
        self
    }

    /// Spring: `MockPropertySource#setProperty` / `Map#put`.
    pub fn set(&self, key: impl Into<String>, value: impl Into<String>) {
        let mut g = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let key = key.into();
        if !g.values.contains_key(&key) {
            g.keys.push(key.clone());
        }
        g.values.insert(key, value.into());
    }

    /// `Map#remove`.
    pub fn remove(&self, key: &str) {
        let mut g = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if g.values.remove(key).is_some() {
            g.keys.retain(|k| k != key);
        }
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys
            .len()
    }

    /// True when the source has no entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl PropertySource for MapPropertySource {
    fn name(&self) -> &str {
        &self.name
    }
    fn get_property(&self, key: &str) -> Option<String> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values
            .get(key)
            .cloned()
    }
    fn property_names(&self) -> Option<Vec<String>> {
        Some(
            self.inner
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .keys
                .clone(),
        )
    }
}

enum EnvSource {
    Live,
    Map(HashMap<String, String>),
}

/// Spring: `SystemEnvironmentPropertySource`: OS environment variables with relaxed names, so
/// `server.port` also finds `server_port` and `SERVER_PORT`; `-` is treated like `.`.
pub struct SystemEnvironmentPropertySource {
    name: String,
    source: EnvSource,
}

impl fmt::Debug for SystemEnvironmentPropertySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SystemEnvironmentPropertySource {{name='{}'}}",
            self.name
        )
    }
}

impl SystemEnvironmentPropertySource {
    /// The live process environment (read on every lookup).
    pub fn system() -> Self {
        SystemEnvironmentPropertySource {
            name: super::SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME.to_string(),
            source: EnvSource::Live,
        }
    }

    /// A fixed map (Spring: `new SystemEnvironmentPropertySource(name, map)`).
    pub fn with_map(name: impl Into<String>, map: HashMap<String, String>) -> Self {
        SystemEnvironmentPropertySource {
            name: name.into(),
            source: EnvSource::Map(map),
        }
    }

    fn raw(&self, key: &str) -> Option<String> {
        match &self.source {
            EnvSource::Live => std::env::var(key).ok(),
            EnvSource::Map(m) => m.get(key).cloned(),
        }
    }

    fn check(&self, name: &str) -> Option<String> {
        if self.raw(name).is_some() {
            return Some(name.to_string());
        }
        let no_dot = name.replace('.', "_");
        if no_dot != name && self.raw(&no_dot).is_some() {
            return Some(no_dot);
        }
        let no_hyphen = name.replace('-', "_");
        if no_hyphen != name && self.raw(&no_hyphen).is_some() {
            return Some(no_hyphen);
        }
        let both = no_dot.replace('-', "_");
        if both != no_dot && self.raw(&both).is_some() {
            return Some(both);
        }
        None
    }

    /// Spring: `resolvePropertyName`: the environment variable name that `name` maps to.
    pub fn resolve_property_name(&self, name: &str) -> String {
        if let Some(n) = self.check(name) {
            return n;
        }
        let upper = name.to_uppercase();
        if upper != name {
            if let Some(n) = self.check(&upper) {
                return n;
            }
        }
        name.to_string()
    }
}

impl PropertySource for SystemEnvironmentPropertySource {
    fn name(&self) -> &str {
        &self.name
    }
    fn get_property(&self, key: &str) -> Option<String> {
        self.raw(&self.resolve_property_name(key))
    }
    fn property_names(&self) -> Option<Vec<String>> {
        Some(match &self.source {
            EnvSource::Live => std::env::vars_os()
                .filter_map(|(k, _)| k.into_string().ok())
                .collect(),
            EnvSource::Map(m) => m.keys().cloned().collect(),
        })
    }
}

/// Spring: `org.springframework.core.env.CommandLineArgs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandLineArgs {
    options: Vec<(String, Vec<String>)>,
    non_options: Vec<String>,
}

impl CommandLineArgs {
    /// Spring: `SimpleCommandLineArgsParser#parse`: `--name=value`, `--flag`, `--` ends options.
    pub fn parse<S: AsRef<str>>(args: &[S]) -> Result<CommandLineArgs, EnvError> {
        let mut out = CommandLineArgs::default();
        let mut end_of_options = false;
        for arg in args {
            let arg = arg.as_ref();
            match arg.strip_prefix("--") {
                Some(text) if !end_of_options => match text.find('=') {
                    Some(0) => {
                        return Err(EnvError::illegal_argument(format!(
                            "Invalid argument syntax: {arg}"
                        )));
                    }
                    Some(i) => out.add_option(&text[..i], Some(&text[i + 1..])),
                    None if !text.is_empty() => out.add_option(text, None),
                    None => end_of_options = true,
                },
                _ => out.non_options.push(arg.to_string()),
            }
        }
        Ok(out)
    }

    fn add_option(&mut self, name: &str, value: Option<&str>) {
        let i = match self.options.iter().position(|(n, _)| n == name) {
            Some(i) => i,
            None => {
                self.options.push((name.to_string(), Vec::new()));
                self.options.len() - 1
            }
        };
        if let Some(v) = value {
            self.options[i].1.push(v.to_string());
        }
    }

    /// Spring: `containsOption`.
    pub fn contains_option(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    /// Spring: `getOptionValues` (`None` if the option is absent, empty for `--flag`).
    pub fn option_values(&self, name: &str) -> Option<&[String]> {
        self.options
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_slice())
    }

    /// Spring: `getOptionNames` (in first-seen order).
    pub fn option_names(&self) -> Vec<String> {
        self.options.iter().map(|(n, _)| n.clone()).collect()
    }

    /// Spring: `getNonOptionArgs`.
    pub fn non_option_args(&self) -> &[String] {
        &self.non_options
    }
}

/// Spring: `SimpleCommandLinePropertySource` (name `commandLineArgs`). Repeated options are
/// joined with `,`; non-option arguments are exposed as `nonOptionArgs`.
#[derive(Debug, Clone)]
pub struct SimpleCommandLinePropertySource {
    name: String,
    args: CommandLineArgs,
    non_option_args_name: String,
}

impl SimpleCommandLinePropertySource {
    /// Spring: `new SimpleCommandLinePropertySource(String... args)`.
    pub fn new<S: AsRef<str>>(args: &[S]) -> Result<Self, EnvError> {
        Self::named(super::COMMAND_LINE_PROPERTY_SOURCE_NAME, args)
    }

    /// Spring: `new SimpleCommandLinePropertySource(name, args)`.
    pub fn named<S: AsRef<str>>(name: &str, args: &[S]) -> Result<Self, EnvError> {
        Ok(SimpleCommandLinePropertySource {
            name: name.to_string(),
            args: CommandLineArgs::parse(args)?,
            non_option_args_name: "nonOptionArgs".to_string(),
        })
    }

    /// Spring: `setNonOptionArgsPropertyName`.
    pub fn set_non_option_args_property_name(&mut self, name: &str) {
        self.non_option_args_name = name.to_string();
    }

    /// The parsed arguments.
    pub fn args(&self) -> &CommandLineArgs {
        &self.args
    }
}

impl PropertySource for SimpleCommandLinePropertySource {
    fn name(&self) -> &str {
        &self.name
    }
    fn get_property(&self, key: &str) -> Option<String> {
        if key == self.non_option_args_name {
            let n = self.args.non_option_args();
            return (!n.is_empty()).then(|| n.join(","));
        }
        self.args.option_values(key).map(|v| v.join(","))
    }
    fn contains_property(&self, key: &str) -> bool {
        if key == self.non_option_args_name {
            return !self.args.non_option_args().is_empty();
        }
        self.args.contains_option(key)
    }
    fn property_names(&self) -> Option<Vec<String>> {
        Some(self.args.option_names())
    }
}

type SourceList = Vec<Arc<dyn PropertySource>>;

/// Spring: `org.springframework.core.env.MutablePropertySources`: ordered sources, first wins.
#[derive(Default)]
pub struct MutablePropertySources {
    list: RwLock<SourceList>,
}

impl fmt::Debug for MutablePropertySources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self.iter().iter().map(|p| p.name().to_string()).collect();
        write!(f, "{names:?}")
    }
}

impl MutablePropertySources {
    /// Empty list.
    pub fn new() -> Self {
        Self::default()
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, SourceList> {
        self.list.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, SourceList> {
        self.list.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Snapshot of the sources in precedence order (Spring: `iterator()` / `stream()`).
    pub fn iter(&self) -> Vec<Arc<dyn PropertySource>> {
        self.read().clone()
    }

    /// Number of sources.
    pub fn len(&self) -> usize {
        self.read().len()
    }

    /// True when there are no sources.
    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Spring: `contains(name)`.
    pub fn contains(&self, name: &str) -> bool {
        self.read().iter().any(|p| p.name() == name)
    }

    /// Spring: `get(name)`.
    pub fn get(&self, name: &str) -> Option<Arc<dyn PropertySource>> {
        self.read().iter().find(|p| p.name() == name).cloned()
    }

    /// Spring: `precedenceOf` (`None` = Spring's `-1`).
    pub fn precedence_of(&self, name: &str) -> Option<usize> {
        self.read().iter().position(|p| p.name() == name)
    }

    /// Spring: `addFirst` (an existing source with the same name is removed first).
    pub fn add_first(&self, source: impl PropertySource + 'static) {
        self.add_first_arc(Arc::new(source));
    }

    /// [`add_first`](Self::add_first) for a shared source.
    pub fn add_first_arc(&self, source: Arc<dyn PropertySource>) {
        let mut l = self.write();
        l.retain(|p| p.name() != source.name());
        l.insert(0, source);
    }

    /// Spring: `addLast`.
    pub fn add_last(&self, source: impl PropertySource + 'static) {
        self.add_last_arc(Arc::new(source));
    }

    /// [`add_last`](Self::add_last) for a shared source.
    pub fn add_last_arc(&self, source: Arc<dyn PropertySource>) {
        let mut l = self.write();
        l.retain(|p| p.name() != source.name());
        l.push(source);
    }

    fn relative(
        &self,
        relative: &str,
        source: Arc<dyn PropertySource>,
        after: bool,
    ) -> Result<(), EnvError> {
        if source.name() == relative {
            return Err(EnvError::illegal_argument(format!(
                "PropertySource named '{relative}' cannot be added relative to itself"
            )));
        }
        let mut l = self.write();
        if !l.iter().any(|p| p.name() == relative) {
            return Err(EnvError::illegal_argument(format!(
                "PropertySource named '{relative}' does not exist"
            )));
        }
        l.retain(|p| p.name() != source.name());
        let i = l
            .iter()
            .position(|p| p.name() == relative)
            .expect("checked above");
        l.insert(if after { i + 1 } else { i }, source);
        Ok(())
    }

    /// Spring: `addBefore`.
    pub fn add_before(
        &self,
        relative: &str,
        source: impl PropertySource + 'static,
    ) -> Result<(), EnvError> {
        self.relative(relative, Arc::new(source), false)
    }

    /// Spring: `addAfter`.
    pub fn add_after(
        &self,
        relative: &str,
        source: impl PropertySource + 'static,
    ) -> Result<(), EnvError> {
        self.relative(relative, Arc::new(source), true)
    }

    /// Spring: `replace`.
    pub fn replace(
        &self,
        name: &str,
        source: impl PropertySource + 'static,
    ) -> Result<(), EnvError> {
        let mut l = self.write();
        let Some(i) = l.iter().position(|p| p.name() == name) else {
            return Err(EnvError::illegal_argument(format!(
                "PropertySource named '{name}' does not exist"
            )));
        };
        l[i] = Arc::new(source);
        Ok(())
    }

    /// Spring: `remove` (returns the removed source).
    pub fn remove(&self, name: &str) -> Option<Arc<dyn PropertySource>> {
        let mut l = self.write();
        let i = l.iter().position(|p| p.name() == name)?;
        Some(l.remove(i))
    }
}
