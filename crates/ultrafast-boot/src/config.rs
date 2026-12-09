use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

use ultrafast_context::core::env::{SimpleCommandLinePropertySource, parse_properties, parse_yaml};
use ultrafast_context::{MapPropertySource, PropertySource, StandardEnvironment};
use yaml_rust2::{YamlEmitter, YamlLoader};

use crate::BootError;

type Pairs = Vec<(String, String)>;

/// Boot 4 property-source order, low to high. Service-provided values such as JNDI
/// must be supplied by the integration layer; `ConfigData` is loaded separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Defaults,
    Annotation,
    ConfigData,
    Random,
    SystemEnvironment,
    SystemProperties,
    Jndi,
    ServletContext,
    ServletConfig,
    ApplicationJson,
    CommandLine,
    TestProperties,
    DynamicTestProperties,
    TestPropertySource,
    Devtools,
}

/// Inputs to the ConfigData environment, including packaged resources and external roots.
#[derive(Clone, Default)]
pub struct BootEnvironment {
    embedded: HashMap<PathBuf, String>,
    external: Vec<PathBuf>,
    sources: BTreeMap<Source, Pairs>,
    args: Vec<String>,
    ignore_system_environment: bool,
}

struct RelaxedSource {
    exact: MapPropertySource,
    canonical: HashMap<String, String>,
}

fn uniform(key: &str) -> String {
    let mut indexed = false;
    key.chars()
        .filter_map(|ch| {
            match ch {
                '[' => indexed = true,
                ']' => indexed = false,
                '-' | '_' if !indexed => return None,
                _ => {}
            }
            Some(if indexed { ch } else { ch.to_ascii_lowercase() })
        })
        .collect()
}

impl PropertySource for RelaxedSource {
    fn name(&self) -> &str {
        self.exact.name()
    }
    fn property_names(&self) -> Option<Vec<String>> {
        self.exact.property_names()
    }
    fn get_property(&self, key: &str) -> Option<String> {
        self.exact
            .get_property(key)
            .or_else(|| self.canonical.get(&uniform(key)).cloned())
    }
}

fn add(env: &StandardEnvironment, name: impl Into<String>, pairs: Pairs) {
    let canonical = pairs.iter().map(|(k, v)| (uniform(k), v.clone())).collect();
    env.property_sources().add_first(RelaxedSource {
        exact: MapPropertySource::from_pairs(name, pairs),
        canonical,
    });
}

fn add_system_environment(env: &StandardEnvironment, variables: Pairs) {
    let mut pairs = Vec::with_capacity(variables.len() * 2);
    for (name, value) in variables {
        let mut canonical = String::new();
        for part in name.split('_').filter(|part| !part.is_empty()) {
            if part.bytes().all(|ch| ch.is_ascii_digit()) {
                canonical.push('[');
                canonical.push_str(part);
                canonical.push(']');
            } else {
                if !canonical.is_empty() {
                    canonical.push('.');
                }
                canonical.push_str(&part.to_ascii_lowercase());
            }
        }
        if canonical != name {
            pairs.push((canonical, value.clone()));
        }
        pairs.push((name, value));
    }
    add(env, "bootSystemEnvironment", pairs);
}

fn csv(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|s| !s.is_empty())
}

fn list(env: &StandardEnvironment, key: &str) -> Result<Vec<String>, BootError> {
    if let Some(value) = env.get_property(key)? {
        return Ok(csv(&value).map(str::to_owned).collect());
    }
    let mut values = Vec::new();
    for i in 0.. {
        match env.get_property(&format!("{key}[{i}]"))? {
            Some(v) => values.push(v),
            None => break,
        }
    }
    Ok(values)
}

fn expand(env: &StandardEnvironment, name: String, out: &mut Vec<String>) -> Result<(), BootError> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '@'))
        || !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name.ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return Err(BootError::Config(format!("invalid profile name {name:?}")));
    }
    if out.contains(&name) {
        return Ok(());
    }
    let children = list(env, &format!("spring.profiles.group.{name}"))?;
    out.push(name);
    for child in children {
        expand(env, child, out)?;
    }
    Ok(())
}

impl BootEnvironment {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn without_system_environment(mut self) -> Self {
        self.ignore_system_environment = true;
        self
    }

    pub fn embedded(mut self, name: impl Into<PathBuf>, content: impl Into<String>) -> Self {
        self.embedded.insert(name.into(), content.into());
        self
    }

    pub fn external(mut self, root: impl Into<PathBuf>) -> Self {
        self.external.push(root.into());
        self
    }

    pub fn source<K: Into<String>, V: Into<String>>(
        mut self,
        source: Source,
        values: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        self.sources
            .entry(source)
            .or_default()
            .extend(values.into_iter().map(|(k, v)| (k.into(), v.into())));
        self
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Load refresh-time property sources and expose the effective profiles.
    pub fn build(self) -> Result<StandardEnvironment, BootError> {
        self.load(true)
    }

    pub(crate) fn load(&self, refresh: bool) -> Result<StandardEnvironment, BootError> {
        let initial = self.base(&[], false)?;
        let mut locations = if let Some(value) = initial.get_property("spring.config.location")? {
            parse_locations(&value)?
        } else {
            let packaged = vec![
                Location::directory(Resource::Packaged(PathBuf::new())),
                Location::directory(Resource::Packaged(PathBuf::from("config"))),
            ];
            let external = self
                .external
                .iter()
                .cloned()
                .map(Resource::External)
                .map(Location::directory)
                .collect();
            vec![packaged, external]
        };
        if let Some(value) = initial.get_property("spring.config.additional-location")? {
            locations.extend(parse_locations(&value)?);
        }
        let names = initial.get_property_or("spring.config.name", "application")?;
        let names = csv(&names).map(str::to_owned).collect::<Vec<_>>();
        if names.is_empty()
            || names.iter().any(|name| {
                !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            })
        {
            return Err(BootError::Config(
                "spring.config.name must name config basenames".into(),
            ));
        }
        let base_docs = self.documents(&locations, &names, &[])?;
        let preliminary = self.base(&base_docs, false)?;
        let mut active = Vec::new();
        for name in list(&preliminary, "spring.profiles.include")?
            .into_iter()
            .chain(list(&preliminary, "spring.profiles.active")?)
        {
            expand(&preliminary, name, &mut active)?;
        }
        let mut defaults = Vec::new();
        if active.is_empty() {
            let values = list(&preliminary, "spring.profiles.default")?;
            if values.is_empty() {
                defaults.push("default".into());
            }
            for name in values {
                expand(&preliminary, name, &mut defaults)?;
            }
        }
        let docs = self.documents(
            &locations,
            &names,
            if active.is_empty() {
                &defaults
            } else {
                &active
            },
        )?;
        let env = self.base(&docs, refresh)?;
        env.set_active_profiles(&active)?;
        if !defaults.is_empty() {
            env.set_default_profiles(&defaults)?;
        }
        Ok(env)
    }

    fn base(
        &self,
        docs: &[(String, Pairs)],
        refresh: bool,
    ) -> Result<StandardEnvironment, BootError> {
        let env = StandardEnvironment::empty();
        let args = SimpleCommandLinePropertySource::new(&self.args)?;
        for rank in [
            Source::Defaults,
            Source::Annotation,
            Source::ConfigData,
            Source::Random,
            Source::SystemEnvironment,
            Source::SystemProperties,
            Source::Jndi,
            Source::ServletContext,
            Source::ServletConfig,
            Source::ApplicationJson,
            Source::CommandLine,
            Source::TestProperties,
            Source::DynamicTestProperties,
            Source::TestPropertySource,
            Source::Devtools,
        ] {
            match rank {
                Source::Annotation if !refresh => continue,
                Source::ConfigData => {
                    for (name, pairs) in docs {
                        add(&env, name, pairs.clone());
                    }
                }
                Source::Random => env
                    .property_sources()
                    .add_first(crate::random::RandomValues),
                Source::SystemEnvironment => {
                    let mut pairs = if self.ignore_system_environment {
                        Vec::new()
                    } else {
                        std::env::vars_os()
                            .filter_map(|(key, value)| {
                                Some((key.into_string().ok()?, value.into_string().ok()?))
                            })
                            .collect()
                    };
                    pairs.extend(self.sources.get(&rank).into_iter().flatten().cloned());
                    add_system_environment(&env, pairs);
                    continue;
                }
                Source::ApplicationJson => {
                    let json = args
                        .get_property("spring.application.json")
                        .or_else(|| env.get_raw_property("spring.application.json"));
                    if let Some(json) = json {
                        let json: serde_json::Value = serde_json::from_str(&json).map_err(|e| {
                            BootError::Config(format!("invalid SPRING_APPLICATION_JSON: {e}"))
                        })?;
                        let mut values = Vec::new();
                        flatten_json("", &json, &mut values);
                        add(&env, "spring.application.json", values);
                    }
                }
                Source::CommandLine => {
                    let pairs = args
                        .property_names()
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|name| args.get_property(&name).map(|v| (name, v)))
                        .collect();
                    add(&env, "commandLineArgs", pairs);
                }
                _ => {}
            }
            if let Some(pairs) = self.sources.get(&rank) {
                add(&env, format!("{rank:?}"), pairs.clone());
            }
        }
        Ok(env)
    }

    fn documents(
        &self,
        locations: &[Vec<Location>],
        names: &[String],
        profiles: &[String],
    ) -> Result<Vec<(String, Pairs)>, BootError> {
        let mut loader = Loader {
            env: self,
            profiles,
            docs: Vec::new(),
            loaded: HashSet::new(),
        };
        for group in locations {
            for profile in std::iter::once(None).chain(profiles.iter().map(Some)) {
                for location in group {
                    let root = &location.resource;
                    if !location.directory {
                        match profile {
                            None => loader.visit(root.clone(), location.optional, false, false)?,
                            Some(profile) => {
                                if let Some(resource) = root.profile(profile) {
                                    loader.visit(resource, true, true, false)?;
                                }
                            }
                        }
                        continue;
                    }
                    if profile.is_none() && !location.optional {
                        let exists = match root {
                            Resource::Packaged(path) => {
                                self.embedded.keys().any(|p| p.starts_with(path))
                            }
                            Resource::External(path) => path.is_dir(),
                        };
                        if !exists {
                            return Err(BootError::Config(format!(
                                "required config location is missing: {}",
                                root.label()
                            )));
                        }
                    }
                    for name in names {
                        for ext in ["yaml", "yml", "properties"] {
                            let stem =
                                profile.map_or_else(|| name.clone(), |p| format!("{name}-{p}"));
                            let resource = root.map_path(root.path().join(format!("{stem}.{ext}")));
                            loader.visit(resource, true, profile.is_some(), false)?;
                        }
                    }
                }
            }
        }
        Ok(loader.docs)
    }
}

struct Location {
    resource: Resource,
    directory: bool,
    optional: bool,
}

impl Location {
    fn directory(resource: Resource) -> Self {
        Self {
            resource,
            directory: true,
            optional: true,
        }
    }
}

fn parse_locations(value: &str) -> Result<Vec<Vec<Location>>, BootError> {
    csv(value)
        .map(|group| {
            group
                .split(';')
                .map(|entry| {
                    let entry = entry.trim();
                    let (location, optional) = entry
                        .strip_prefix("optional:")
                        .map_or((entry, false), |loc| (loc, true));
                    if location.is_empty() || location.contains(['*', '?']) {
                        return Err(BootError::Config(format!(
                            "unsupported config location {location:?}"
                        )));
                    }
                    let resource = if let Some(path) = location.strip_prefix("classpath:") {
                        Resource::Packaged(clean(Path::new(path.trim_start_matches('/')))?)
                    } else if let Some(path) = location.strip_prefix("file:") {
                        Resource::External(PathBuf::from(path))
                    } else if !location.contains(':') {
                        Resource::External(PathBuf::from(location))
                    } else {
                        return Err(BootError::Config(format!(
                            "unsupported config location {location:?}"
                        )));
                    };
                    Ok(Location {
                        resource,
                        directory: location.ends_with('/'),
                        optional,
                    })
                })
                .collect()
        })
        .collect()
}

fn flatten_json(path: &str, value: &serde_json::Value, out: &mut Pairs) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                flatten_json(&path, value, out);
            }
        }
        Value::Array(seq) => {
            for (i, v) in seq.iter().enumerate() {
                flatten_json(&format!("{path}[{i}]"), v, out);
            }
        }
        Value::Null => {}
        Value::String(s) => out.push((path.into(), s.clone())),
        v => out.push((path.into(), v.to_string())),
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Resource {
    Packaged(PathBuf),
    External(PathBuf),
}

impl Resource {
    fn map_path(&self, path: PathBuf) -> Self {
        match self {
            Self::Packaged(_) => Self::Packaged(path),
            Self::External(_) => Self::External(path),
        }
    }

    fn profile(&self, profile: &str) -> Option<Self> {
        let path = self.path();
        let stem = path.file_stem()?.to_str()?;
        let extension = path.extension()?.to_str()?;
        Some(self.map_path(path.with_file_name(format!("{stem}-{profile}.{extension}"))))
    }

    fn path(&self) -> &Path {
        match self {
            Self::Packaged(p) | Self::External(p) => p,
        }
    }
    fn label(&self) -> String {
        match self {
            Self::Packaged(p) => format!("classpath:{}", p.display()),
            Self::External(p) => format!("file:{}", p.display()),
        }
    }
    fn import(&self, location: &str) -> Result<Self, BootError> {
        if let Some(path) = location.strip_prefix("classpath:") {
            return Ok(Self::Packaged(clean(Path::new(
                path.trim_start_matches('/'),
            ))?));
        }
        if let Some(path) = location.strip_prefix("file:") {
            return Ok(Self::External(PathBuf::from(path)));
        }
        let path = Path::new(location);
        if path.is_absolute() {
            return Ok(Self::External(path.into()));
        }
        if location.contains(':') {
            return Err(BootError::Config(format!(
                "unsupported config-data location {location:?}"
            )));
        }
        let path = self
            .path()
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(path);
        match self {
            Self::Packaged(_) => Ok(Self::Packaged(clean(&path)?)),
            Self::External(_) => Ok(Self::External(path)),
        }
    }
}

fn clean(path: &Path) -> Result<PathBuf, BootError> {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir if clean.pop() => {}
            _ => {
                return Err(BootError::Config(format!(
                    "invalid packaged config path {}",
                    path.display()
                )));
            }
        }
    }
    Ok(clean)
}

struct Loader<'a> {
    env: &'a BootEnvironment,
    profiles: &'a [String],
    docs: Vec<(String, Pairs)>,
    loaded: HashSet<Resource>,
}

impl Loader<'_> {
    fn visit(
        &mut self,
        mut resource: Resource,
        optional: bool,
        profile_specific: bool,
        import: bool,
    ) -> Result<(), BootError> {
        let content = match &mut resource {
            Resource::Packaged(p) => self.env.embedded.get(p).cloned(),
            Resource::External(p) => match fs::canonicalize(&*p) {
                Ok(resolved) => {
                    let content = fs::read_to_string(&resolved)
                        .map_err(|e| BootError::Config(format!("{}: {e}", resolved.display())))?;
                    *p = resolved;
                    Some(content)
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(BootError::Config(format!("{}: {e}", p.display()))),
            },
        };
        let name = resource.label();
        let Some(content) = content else {
            if optional {
                return Ok(());
            }
            return Err(BootError::Config(format!(
                "required config data is missing: {name}"
            )));
        };
        if !self.loaded.insert(resource.clone()) {
            return Ok(());
        }
        let ext = resource
            .path()
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let parsed = parse_documents(ext, &content)
            .map_err(|e| BootError::Config(format!("{name}: {e}")))?;
        let active = StandardEnvironment::empty();
        active.set_active_profiles(self.profiles)?;
        for (i, pairs) in parsed.into_iter().enumerate() {
            let get = |key: &str| {
                pairs
                    .iter()
                    .rev()
                    .find(|(k, _)| uniform(k) == uniform(key))
                    .map(|(_, v)| v.as_str())
            };
            let activation = get("spring.config.activate.on-profile");
            if get("spring.config.activate.on-cloud-platform").is_some() {
                return Err(BootError::Config(format!(
                    "{name}: unsupported config activation on cloud platform"
                )));
            }
            if profile_specific || activation.is_some() {
                for (key, _) in &pairs {
                    if [
                        "spring.profiles.active",
                        "spring.profiles.default",
                        "spring.profiles.include",
                        "spring.profiles.group",
                    ]
                    .iter()
                    .any(|prefix| {
                        let key = uniform(key);
                        key == *prefix
                            || key
                                .strip_prefix(prefix)
                                .is_some_and(|rest| rest.starts_with(['.', '[']))
                    }) {
                        return Err(BootError::Config(format!(
                            "{name}: {key} is not allowed in profile-specific config data"
                        )));
                    }
                }
            }
            if let Some(expr) = activation
                && (self.profiles.is_empty()
                    || !active.matches_profiles(&csv(expr).collect::<Vec<_>>())?)
            {
                continue;
            }
            let imports = get("spring.config.import").map(str::to_owned);
            let conditional = activation.is_some();
            self.docs.push((format!("{name}#{}", i + 1), pairs));
            if let Some(imports) = imports {
                for entry in csv(&imports) {
                    let (location, optional) = entry
                        .strip_prefix("optional:")
                        .map_or((entry, false), |s| (s, true));
                    self.visit(
                        resource.import(location)?,
                        optional,
                        profile_specific || conditional,
                        true,
                    )?;
                }
            }
        }
        if import && !profile_specific {
            let path = resource.path();
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                for profile in self.profiles {
                    let path = path.with_file_name(format!("{stem}-{profile}.{ext}"));
                    let variant = match resource {
                        Resource::Packaged(_) => Resource::Packaged(path),
                        Resource::External(_) => Resource::External(path),
                    };
                    self.visit(variant, true, true, false)?;
                }
            }
        }
        Ok(())
    }
}

fn parse_documents(ext: &str, content: &str) -> Result<Vec<Pairs>, String> {
    match ext {
        "properties" => {
            let mut out = vec![String::new()];
            let mut continued = false;
            for line in content.lines() {
                if !continued && matches!(line, "#---" | "!---") {
                    out.push(String::new());
                    continue;
                }
                if let Some(doc) = out.last_mut() {
                    doc.push_str(line);
                    doc.push('\n');
                }
                continued = line.bytes().rev().take_while(|c| *c == b'\\').count() % 2 == 1;
            }
            Ok(out.iter().map(|s| parse_properties(s)).collect())
        }
        "yaml" | "yml" => YamlLoader::load_from_str(content)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|doc| {
                let mut rendered = String::new();
                YamlEmitter::new(&mut rendered)
                    .dump(&doc)
                    .map_err(|e| e.to_string())?;
                parse_yaml(&rendered)
            })
            .collect(),
        _ => Err(format!("unsupported config-data extension {ext:?}")),
    }
}
