use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    path::{Path, PathBuf},
};
use ultrafast_javac::hir::{Node, Program, Symbol};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Type,
    Method,
    Constructor,
    Field,
    Annotation,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub kind: Kind,
    pub symbol: String,
    pub descriptor: Option<String>,
}

impl Key {
    pub fn from_node(node: &Node, symbol: &Symbol) -> Option<Self> {
        if matches!(symbol.name.as_str(), "this" | "super") {
            return None;
        }
        let kind = match (node.kind.as_str(), symbol.kind.as_str()) {
            ("ANNOTATION" | "TYPE_ANNOTATION", _) => Kind::Annotation,
            (_, "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE") => Kind::Type,
            (_, "METHOD") => Kind::Method,
            (_, "CONSTRUCTOR") => Kind::Constructor,
            (_, "FIELD" | "ENUM_CONSTANT" | "RECORD_COMPONENT") => Kind::Field,
            _ => return None,
        };
        if kind == Kind::Field && symbol.name == "class" && node.kind == "MEMBER_SELECT" {
            return None;
        }
        if kind == Kind::Field
            && symbol.name == "length"
            && node
                .child("Expression")
                .and_then(|n| n.erased_type.as_deref())
                .is_some_and(|s| s.ends_with("[]"))
        {
            return None;
        }
        let descriptor = if matches!(kind, Kind::Field | Kind::Method | Kind::Constructor) {
            symbol.descriptor.clone()
        } else {
            None
        };
        Some(Self {
            kind,
            symbol: symbol.id.clone(),
            descriptor,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub kind: Kind,
    pub symbol: String,
    pub descriptor: Option<String>,
    pub rust: String,
    #[serde(rename = "crate")]
    pub package: Option<String>,
    pub feature: Option<String>,
    #[serde(default, rename = "static")]
    pub is_static: bool,
    pub write: Option<String>,
    pub retention: Option<String>,
    #[serde(default)]
    pub intercept: bool,
    pub preflight: Option<String>,
    pub aot: Option<String>,
    pub sam: Option<Sam>,
    #[serde(default)]
    pub constant_arguments: Vec<ConstantArgument>,
    #[serde(default)]
    pub typed_arguments: Vec<TypedArgument>,
}

/// A supported attributed expression type at a direct call site.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedArgument {
    pub index: usize,
    pub exact_type: String,
}

/// An allowed set of compile-time values at a zero-based argument index.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstantArgument {
    pub index: usize,
    pub one_of: Vec<String>,
}

fn constant_kind(parameter_type: &str) -> Option<&'static str> {
    Some(match parameter_type {
        "java.lang.String" => "STRING",
        "boolean" => "BOOLEAN",
        "byte" => "BYTE",
        "short" => "SHORT",
        "char" => "CHAR",
        "int" => "INT",
        "long" => "LONG",
        "float" => "FLOAT",
        "double" => "DOUBLE",
        _ => return None,
    })
}

impl Mapping {
    fn parameter_types(&self) -> Option<&str> {
        self.symbol.split_once('(')?.1.strip_suffix(')')
    }

    fn typed_constraints_valid(&self) -> bool {
        if self.typed_arguments.is_empty() {
            return true;
        }
        if !(self.kind == Kind::Constructor || self.kind == Kind::Method && self.is_static) {
            return false;
        }
        let Some(parameters) = self.parameter_types() else {
            return false;
        };
        let mut indices = BTreeSet::new();
        self.typed_arguments.iter().all(|arg| {
            indices.insert(arg.index)
                && !arg.exact_type.is_empty()
                && parameters
                    .split(',')
                    .nth(arg.index)
                    .is_some_and(|p| !p.is_empty())
        })
    }

    fn constant_constraints_valid(&self) -> bool {
        if self.constant_arguments.is_empty() {
            return true;
        }
        // A virtual override can be reached without a static call site naming
        // its symbol. Restrict subsets to direct invocations to prevent bypass.
        if !(self.kind == Kind::Constructor || self.kind == Kind::Method && self.is_static) {
            return false;
        }
        let Some(parameters) = self.parameter_types() else {
            return false;
        };
        let mut indices = BTreeSet::new();
        self.constant_arguments.iter().all(|arg| {
            indices.insert(arg.index)
                && !arg.one_of.is_empty()
                && parameters
                    .split(',')
                    .nth(arg.index)
                    .and_then(constant_kind)
                    .is_some()
        })
    }
}

/// Attributed erasure and specialization contract for an external Java SAM.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sam {
    pub method: String,
    pub parameters: Vec<String>,
    pub result: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    #[serde(default)]
    mapping: Vec<Mapping>,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: BTreeMap<Key, Mapping>,
    packages: BTreeMap<String, CargoSource>,
    runtime_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CargoSource {
    Checkout(PathBuf),
    Version(String),
}

#[derive(Debug)]
pub enum RegistryError {
    Io(io::Error),
    Invalid(String),
}
impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "mapping registry: {e}"),
            Self::Invalid(e) => write!(f, "mapping registry: {e}"),
        }
    }
}
impl std::error::Error for RegistryError {}
impl From<io::Error> for RegistryError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl Registry {
    /// Language/runtime intrinsics. Extend with the application's mapping roots.
    pub fn standard() -> Self {
        crate::intrinsics::standard()
    }

    pub(crate) fn intrinsic(
        &mut self,
        kind: Kind,
        symbol: &str,
        descriptor: Option<&str>,
        handler: &str,
    ) {
        let key = Key {
            kind,
            symbol: symbol.into(),
            descriptor: descriptor.map(str::to_owned),
        };
        self.entries.insert(
            key.clone(),
            Mapping {
                kind: key.kind,
                symbol: key.symbol,
                descriptor: key.descriptor,
                rust: format!("intrinsic::{handler}"),
                package: None,
                feature: None,
                is_static: false,
                write: None,
                retention: None,
                intercept: false,
                preflight: None,
                aot: None,
                sam: None,
                constant_arguments: Vec::new(),
                typed_arguments: Vec::new(),
            },
        );
    }

    pub fn parse(source: &str) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        registry.extend_toml(source)?;
        Ok(registry)
    }

    pub fn extend_toml(&mut self, source: &str) -> Result<(), RegistryError> {
        let file: File =
            toml::from_str(source).map_err(|e| RegistryError::Invalid(e.to_string()))?;
        if file.version != 1 {
            return Err(RegistryError::Invalid(format!(
                "unsupported version {}",
                file.version
            )));
        }
        let mut entries = BTreeMap::new();
        for entry in file.mapping {
            let key = Key {
                kind: entry.kind.clone(),
                symbol: entry.symbol.clone(),
                descriptor: entry.descriptor.clone(),
            };
            let member = matches!(key.kind, Kind::Method | Kind::Constructor | Kind::Field);
            if key.symbol.trim().is_empty()
                || entry.rust.trim().is_empty()
                || entry.feature.is_some() && entry.package.is_none()
                || matches!(entry.package.as_deref(), Some(""))
                || matches!(entry.feature.as_deref(), Some(""))
                || !rust_path(&entry.rust)
                || entry
                    .write
                    .as_deref()
                    .is_some_and(|path| key.kind != Kind::Field || !rust_path(path))
                || entry.retention.as_deref().is_some_and(|retention| {
                    key.kind != Kind::Annotation
                        || !matches!(retention, "SOURCE" | "CLASS" | "RUNTIME")
                })
                || entry.sam.as_ref().is_some_and(|sam| {
                    key.kind != Kind::Type
                        || sam.result.is_empty()
                        || sam
                            .method
                            .split_once('(')
                            .and_then(|(_, args)| args.strip_suffix(')'))
                            .is_none_or(|args| {
                                let arity = if args.is_empty() {
                                    0
                                } else {
                                    args.split(',').count()
                                };
                                arity != sam.parameters.len()
                            })
                })
                || entry.intercept
                    && (key.kind != Kind::Annotation
                        || entry.retention.as_deref() != Some("RUNTIME"))
                || entry.aot.is_some()
                    && (key.kind != Kind::Annotation
                        || entry.retention.as_deref() != Some("RUNTIME"))
                || [entry.preflight.as_deref(), entry.aot.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|hook| {
                        !rust_path(hook)
                            || entry.package.as_deref().is_none_or(|package| {
                                !hook.starts_with(&format!("{}::", package.replace('-', "_")))
                            })
                    })
                || entry.is_static && !matches!(key.kind, Kind::Method | Kind::Field)
                || !entry.constant_constraints_valid()
                || !entry.typed_constraints_valid()
                || entry.rust.starts_with("intrinsic::")
                || entry.package.as_deref().is_some_and(|package| {
                    !package
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                        || !entry
                            .rust
                            .starts_with(&format!("{}::", package.replace('-', "_")))
                        || entry.write.as_ref().is_some_and(|path| {
                            !path.starts_with(&format!("{}::", package.replace('-', "_")))
                        })
                })
                || member != key.descriptor.is_some()
                || key.descriptor.as_deref() == Some("")
            {
                return Err(RegistryError::Invalid(format!("invalid entry {key:?}")));
            }
            if self.entries.contains_key(&key) || entries.insert(key.clone(), entry).is_some() {
                return Err(RegistryError::Invalid(format!("duplicate entry {key:?}")));
            }
        }
        self.entries.append(&mut entries);
        Ok(())
    }

    pub fn extend_directory(&mut self, root: &Path) -> Result<(), RegistryError> {
        fn paths(root: &Path, output: &mut Vec<std::path::PathBuf>) -> io::Result<()> {
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let path = entry.path();
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    paths(&path, output)?;
                } else if kind.is_file() && path.extension().is_some_and(|e| e == "toml") {
                    output.push(path);
                }
            }
            Ok(())
        }
        let mut files = Vec::new();
        paths(root, &mut files)?;
        files.sort();
        let mut merged = self.clone();
        for path in files {
            let source = fs::read_to_string(&path)?;
            merged
                .extend_toml(&source)
                .map_err(|error| RegistryError::Invalid(format!("{}: {error}", path.display())))?;
        }
        *self = merged;
        Ok(())
    }

    /// Add another trusted registry without rejecting byte-equivalent entries
    /// already supplied by the shipped registry. Conflicts still fail closed.
    pub fn extend_directory_additions(&mut self, root: &Path) -> Result<(), RegistryError> {
        let mut additions = Self::default();
        additions.extend_directory(root)?;
        for (key, mapping) in &additions.entries {
            if self
                .entries
                .get(key)
                .is_some_and(|existing| existing != mapping)
            {
                return Err(RegistryError::Invalid(format!(
                    "{}: conflicting entry {key:?}",
                    root.display()
                )));
            }
        }
        self.entries.append(&mut additions.entries);
        Ok(())
    }

    pub fn adapter_packages(&self) -> BTreeSet<String> {
        self.adapters()
            .filter_map(|(_, mapping)| mapping.package.clone())
            .collect()
    }

    /// Bind every required adapter from the repository's trusted crate tree.
    /// A manual source that was bound first takes precedence.
    pub fn bind_checkout_adapters(
        &mut self,
        crates: &Path,
        required: &BTreeSet<String>,
    ) -> Result<(), RegistryError> {
        let mut nested = BTreeSet::new();
        for name in required
            .iter()
            .filter(|name| !self.packages.contains_key(*name))
        {
            if !crates.join(name).join("Cargo.toml").is_file() {
                nested.insert(name.clone());
            }
        }
        let mut discovered = BTreeMap::new();
        if !nested.is_empty() {
            find_adapter_manifests(crates, &nested, &mut discovered)?;
        }
        for name in required {
            if self.packages.contains_key(name) {
                continue;
            }
            let dir = if nested.contains(name) {
                discovered.remove(name).ok_or_else(|| {
                    RegistryError::Invalid(format!(
                        "shipped adapter package {name} not found under {}",
                        crates.display()
                    ))
                })?
            } else {
                crates.join(name)
            };
            self.bind_package(name, &dir)?;
        }
        Ok(())
    }

    /// Use the same published version for the generated heap ABI and SpEL runtime.
    pub fn use_registry_runtime(&mut self, version: &str) -> Result<(), RegistryError> {
        validate_version(version)?;
        self.runtime_version = Some(version.to_owned());
        Ok(())
    }

    /// Fill an unbound shipped adapter from the release's Cargo registry.
    pub fn bind_shipped_version(&mut self, name: &str, version: &str) -> Result<(), RegistryError> {
        validate_version(version)?;
        self.packages
            .entry(name.into())
            .or_insert_with(|| CargoSource::Version(version.into()));
        Ok(())
    }

    pub(crate) fn runtime_version(&self) -> Option<&str> {
        self.runtime_version.as_deref()
    }

    /// Bind a Cargo package to an explicitly trusted source directory. Registry
    /// files and Java sources cannot choose dependency locations.
    pub fn bind_package(&mut self, package: &str, path: &Path) -> Result<(), RegistryError> {
        let path = path.canonicalize()?;
        let manifest = toml::from_str::<toml::Table>(&fs::read_to_string(path.join("Cargo.toml"))?)
            .map_err(|e| RegistryError::Invalid(format!("{}: {e}", path.display())))?;
        if manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
            != Some(package)
        {
            return Err(RegistryError::Invalid(format!(
                "{} is not a manifest for {package}",
                path.display()
            )));
        }
        if self.packages.get(package).is_some_and(
            |existing| !matches!(existing, CargoSource::Checkout(existing) if existing == &path),
        ) {
            return Err(RegistryError::Invalid(format!(
                "duplicate source for {package}"
            )));
        }
        self.packages
            .insert(package.into(), CargoSource::Checkout(path));
        Ok(())
    }

    pub(crate) fn package(&self, name: &str) -> Option<&CargoSource> {
        self.packages.get(name)
    }

    pub(crate) fn adapters(&self) -> impl Iterator<Item = (&Key, &Mapping)> {
        self.entries
            .iter()
            .filter(|(_, m)| !m.rust.starts_with("intrinsic::"))
    }

    pub(crate) fn adapter(&self, n: &Node, symbol: &Symbol) -> Option<&Mapping> {
        self.get(&Key::from_node(n, symbol)?)
            .filter(|m| !m.rust.starts_with("intrinsic::"))
    }

    pub fn get(&self, key: &Key) -> Option<&Mapping> {
        self.entries.get(key)
    }
}

fn validate_version(version: &str) -> Result<(), RegistryError> {
    // Reject Cargo ranges or arbitrary TOML here. Cargo itself validates semver.
    if version.is_empty()
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
    {
        return Err(RegistryError::Invalid(format!(
            "invalid adapter release version {version:?}"
        )));
    }
    Ok(())
}

fn find_adapter_manifests(
    directory: &Path,
    wanted: &BTreeSet<String>,
    found: &mut BTreeMap<String, PathBuf>,
) -> Result<(), RegistryError> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir()
            && !matches!(entry.file_name().to_str(), Some("target" | ".git"))
        {
            find_adapter_manifests(&path, wanted, found)?;
        } else if entry.file_type()?.is_file() && entry.file_name() == "Cargo.toml" {
            let source = fs::read_to_string(&path)?;
            let manifest = toml::from_str::<toml::Table>(&source)
                .map_err(|error| RegistryError::Invalid(format!("{}: {error}", path.display())))?;
            if let Some(name) = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                && wanted.contains(name)
                && found.insert(name.into(), directory.into()).is_some()
            {
                return Err(RegistryError::Invalid(format!(
                    "multiple shipped manifests for {name}"
                )));
            }
        }
    }
    Ok(())
}

fn rust_path(path: &str) -> bool {
    path.contains("::")
        && path.split("::").all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub what: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub kind: Option<Kind>,
    pub descriptor: Option<String>,
}

impl Diagnostic {
    pub(crate) fn at(node: &Node, file: &str, what: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            file: file.into(),
            line: node.span.line,
            column: node.span.column,
            kind: None,
            descriptor: None,
        }
    }

    pub(crate) fn external(n: &Node, file: &str, kind: Kind, what: impl Into<String>) -> Self {
        let mut diagnostic = Self::at(n, file, what);
        diagnostic.kind = Some(kind);
        diagnostic
    }

    pub(crate) fn configuration(what: String) -> Self {
        Self {
            what,
            file: "<runtime>".into(),
            line: 1,
            column: 1,
            kind: None,
            descriptor: None,
        }
    }

    pub fn code(&self) -> &'static str {
        if self.kind.is_some() {
            "UF0001"
        } else {
            "UF0002"
        }
    }

    /// Issue identity for callers that have the application sources and classpath.
    /// The CLI adds the source excerpt and dependency coordinates before printing it.
    pub fn issue_url(&self) -> String {
        fn encoded(text: &str) -> String {
            use std::fmt::Write as _;
            let mut out = String::new();
            for byte in text.bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    out.push(char::from(byte));
                } else {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
            out
        }
        let code = self.code();
        let title = encoded(&format!("{code} {}", self.what));
        let fqn = encoded(&self.what);
        format!(
            "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title={title}&fqn={fqn}&uf-code={code}"
        )
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} unsupported {}{} at {}:{}\n{}",
            self.code(),
            if self.kind.is_some() {
                ""
            } else {
                "construct "
            },
            self.what.replace('\n', " "),
            self.file,
            self.line,
            self.issue_url()
        )
    }
}
impl std::error::Error for Diagnostic {}

/// Check each direct call site, not just the first occurrence of a linked key.
pub(crate) fn constant_diagnostics(program: &Program, registry: &Registry) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    for unit in &program.units {
        for node in unit.tree.walk().filter(|node| {
            matches!(
                node.kind.as_str(),
                "METHOD_INVOCATION" | "NEW_CLASS" | "MEMBER_REFERENCE"
            )
        }) {
            let Some(key) = node
                .symbol
                .as_ref()
                .and_then(|symbol| Key::from_node(node, symbol))
            else {
                continue;
            };
            let Some(mapping) = registry.get(&key) else {
                continue;
            };
            if mapping.constant_arguments.is_empty() && mapping.typed_arguments.is_empty() {
                continue;
            }
            let arguments = node
                .children
                .iter()
                .filter(|edge| edge.role == "Arguments")
                .map(|edge| &edge.node)
                .collect::<Vec<_>>();
            for requirement in &mapping.typed_arguments {
                let argument = arguments.get(requirement.index).copied();
                if argument.and_then(|arg| arg.ty.as_deref())
                    == Some(requirement.exact_type.as_str())
                {
                    continue;
                }
                let mut diagnostic = Diagnostic::external(
                    argument.unwrap_or(node),
                    &unit.path,
                    key.kind.clone(),
                    format!(
                        "{} (argument {} requires attributed type {})",
                        key.symbol, requirement.index, requirement.exact_type
                    ),
                );
                diagnostic.descriptor.clone_from(&key.descriptor);
                errors.push(diagnostic);
            }
            for requirement in &mapping.constant_arguments {
                let expected = mapping
                    .parameter_types()
                    .and_then(|p| p.split(',').nth(requirement.index))
                    .and_then(constant_kind);
                let argument = arguments.get(requirement.index).copied();
                let constant = argument.and_then(|arg| arg.constant.as_ref());
                if constant.is_some_and(|value| {
                    expected == Some(value.kind.as_str())
                        && value.utf16.is_none()
                        && requirement.one_of.contains(&value.value)
                }) {
                    continue;
                }
                let mut diagnostic = Diagnostic::external(
                    argument.unwrap_or(node),
                    &unit.path,
                    key.kind.clone(),
                    format!(
                        "{} (argument {} requires a compile-time constant from {:?})",
                        key.symbol, requirement.index, requirement.one_of
                    ),
                );
                diagnostic.descriptor.clone_from(&key.descriptor);
                errors.push(diagnostic);
            }
        }
    }
    errors
}

/// One entry per distinct missing symbol (kind, attributed ID, and descriptor).
/// Import-only references are not linkage requirements.
pub fn missing_symbols(program: &Program, registry: &Registry) -> Vec<Diagnostic> {
    external_symbols(program)
        .into_iter()
        .filter(|(key, _)| registry.get(key).is_none())
        .map(|(_, diagnostic)| diagnostic)
        .collect()
}

pub(crate) fn external_symbols(program: &Program) -> BTreeMap<Key, Diagnostic> {
    let mut types = BTreeSet::new();
    let mut declarations = BTreeSet::new();
    for node in program
        .units
        .iter()
        .flat_map(|u| u.tree.walk())
        .filter(|n| !n.reference)
    {
        let Some(symbol) = &node.symbol else {
            continue;
        };
        let Some(key) = Key::from_node(node, symbol) else {
            continue;
        };
        if matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE"
        ) {
            types.insert(&symbol.id);
        }
        if matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE" | "VARIABLE" | "METHOD"
        ) {
            declarations.insert(key);
        }
    }
    let mut output = BTreeMap::new();
    for unit in &program.units {
        let mut pending = vec![(&unit.tree, false)];
        while let Some((node, in_annotation)) = pending.pop() {
            let in_annotation =
                in_annotation || matches!(node.kind.as_str(), "ANNOTATION" | "TYPE_ANNOTATION");
            if node.kind == "IMPORT" {
                continue;
            }
            pending.extend(
                node.children
                    .iter()
                    .rev()
                    .filter(|e| {
                        e.role != "AnnotationType"
                            && !(in_annotation && node.kind == "ASSIGNMENT" && e.role == "Variable")
                    })
                    .map(|e| (&e.node, in_annotation)),
            );
            if node.kind == "CLASS"
                && let Some(parent) = node.child("ExtendsClause")
            {
                let class = parent.erased_type.as_deref().unwrap_or_default();
                let constructors = node
                    .children
                    .iter()
                    .filter(|edge| {
                        edge.role == "Members"
                            && edge
                                .node
                                .symbol
                                .as_ref()
                                .is_some_and(|m| m.kind == "CONSTRUCTOR")
                    })
                    .map(|edge| &edge.node)
                    .collect::<Vec<_>>();
                let implicit = constructors.is_empty()
                    || constructors.iter().any(|m| {
                        !m.child("Body")
                            .and_then(|b| b.child("Statements"))
                            .and_then(|s| s.child("Expression"))
                            .and_then(|e| e.child("MethodSelect"))
                            .and_then(|select| select.name.as_deref())
                            .is_some_and(|name| matches!(name, "super" | "this"))
                    });
                if implicit && !class.is_empty() && !types.iter().any(|name| name.as_str() == class)
                {
                    record_external(
                        &mut output,
                        Key {
                            kind: Kind::Constructor,
                            symbol: format!("{class}#<init>()"),
                            descriptor: Some("()V".into()),
                        },
                        parent,
                        &unit.path,
                    );
                }
            }
            if node.kind == "NEW_CLASS"
                && node
                    .child("ClassBody")
                    .is_some_and(|body| body.kind == "CLASS")
                && let Some(base) = node.child("Identifier")
                && let Some(class) = base
                    .symbol
                    .as_ref()
                    .or_else(|| base.child("Type").and_then(|t| t.symbol.as_ref()))
                && class.kind == "CLASS"
                && !types.contains(&class.id)
                && let Some(ctor) = node.symbol.as_ref()
                && let Some((_, suffix)) = ctor.id.split_once('#')
            {
                record_external(
                    &mut output,
                    Key {
                        kind: Kind::Constructor,
                        symbol: format!("{}#{suffix}", class.id),
                        descriptor: ctor.descriptor.clone(),
                    },
                    base,
                    &unit.path,
                );
            }
            if matches!(node.kind.as_str(), "LAMBDA_EXPRESSION" | "MEMBER_REFERENCE")
                && let Some(target) = node.erased_type.as_deref()
                && !types.iter().any(|name| name.as_str() == target)
            {
                record_external(
                    &mut output,
                    Key {
                        kind: Kind::Type,
                        symbol: target.into(),
                        descriptor: None,
                    },
                    node,
                    &unit.path,
                );
            }
            if !node.reference {
                continue;
            }
            for symbol in node.symbol.iter().chain(&node.alternatives) {
                let Some(key) = Key::from_node(node, symbol) else {
                    continue;
                };
                if declarations.contains(&key)
                    || types.contains(&symbol.id)
                    || symbol
                        .owner
                        .as_ref()
                        .is_some_and(|owner| types.contains(owner))
                {
                    continue;
                }
                record_external(&mut output, key, node, &unit.path);
            }
        }
    }
    output
}

fn record_external(output: &mut BTreeMap<Key, Diagnostic>, key: Key, node: &Node, file: &str) {
    let mut diagnostic = Diagnostic::at(node, file, &key.symbol);
    diagnostic.kind = Some(key.kind.clone());
    diagnostic.descriptor.clone_from(&key.descriptor);
    output.entry(key).or_insert(diagnostic);
}
