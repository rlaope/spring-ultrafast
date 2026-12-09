//! Acquire a real compile classpath and inspect its classes without loading them.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

use crate::{Error, Frontend, checked, write_paths};

const GRADLE: &str = include_str!("../bridge/classpath.gradle");
const READER: &str = include_str!("../bridge/UltrafastClassfile.java");

/// Ordered entries: the first definition of a class wins, like javac.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Classpath(Vec<PathBuf>);

impl Classpath {
    pub fn new(entries: Vec<PathBuf>) -> Self {
        Self(entries)
    }

    pub fn entries(&self) -> &[PathBuf] {
        &self.0
    }

    pub fn read_file(path: &Path) -> Result<Self, Error> {
        let entries = fs::read_to_string(path)?;
        let entries = entries.trim_end_matches(['\r', '\n']);
        Ok(Self(
            std::env::split_paths(entries)
                .filter(|path| !path.as_os_str().is_empty())
                .collect(),
        ))
    }

    /// Run the project's Maven wrapper to ask Maven for the compile classpath.
    /// This executes the user's build logic; only run against a trusted project.
    pub fn maven(project: &Path) -> Result<Self, Error> {
        Self::maven_scope(project, "compile")
    }

    /// Resolve the runtime classpath separately, including runtime-scoped drivers and WebJars.
    pub fn maven_runtime(project: &Path) -> Result<Self, Error> {
        Self::maven_scope(project, "runtime")
    }

    fn maven_scope(project: &Path, scope: &str) -> Result<Self, Error> {
        let root = project.canonicalize()?;
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("classpath.txt");
        checked(
            Command::new(root.join("mvnw"))
                .current_dir(&root)
                .args(["-B", "-q", "dependency:build-classpath"])
                .arg(format!("-DincludeScope={scope}"))
                .arg(format!("-Dmdep.outputFile={}", file.display())),
            &format!("Maven {scope} classpath"),
        )?;
        Self::read_file(&file)
    }

    /// Run a Gradle init-script task in a trusted build; use `":"` for the root
    /// project or an absolute Gradle project path such as `":service:app"`.
    pub fn gradle(project: &Path, gradle_project: &str) -> Result<Self, Error> {
        Self::gradle_scope(project, gradle_project, "Compile")
    }

    /// Resolve runtime dependencies without changing javac's compile classpath.
    pub fn gradle_runtime(project: &Path, gradle_project: &str) -> Result<Self, Error> {
        Self::gradle_scope(project, gradle_project, "Runtime")
    }

    fn gradle_scope(project: &Path, gradle_project: &str, scope: &str) -> Result<Self, Error> {
        let root = project.canonicalize()?;
        let directory = tempfile::tempdir()?;
        let init = directory.path().join("ultrafast.gradle");
        let file = directory.path().join("classpath.txt");
        fs::write(&init, GRADLE)?;
        let requested = gradle_project.strip_prefix(':').ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Gradle project must start with ':'",
            )
        })?;
        let task = if requested.is_empty() {
            format!(":ultrafastPrint{scope}Classpath")
        } else {
            format!(":{requested}:ultrafastPrint{scope}Classpath")
        };
        checked(
            Command::new(root.join("gradlew"))
                .current_dir(&root)
                .args([
                    "--no-daemon",
                    "--no-configuration-cache",
                    "-q",
                    "--init-script",
                ])
                .arg(init)
                .arg(format!(
                    "-Pultrafast{scope}ClasspathFile={}",
                    file.display()
                ))
                .arg(task),
            &format!("Gradle {} classpath", scope.to_ascii_lowercase()),
        )?;
        Self::read_file(&file)
    }

    /// Read a binary name such as `org.example.Outer$Inner` directly from a JAR
    /// or classes directory. Multi-release JARs select the configured release.
    pub fn read_class(
        &self,
        frontend: &Frontend,
        binary_name: &str,
    ) -> Result<Option<Class>, Error> {
        if binary_name
            .split('.')
            .any(|part| part.is_empty() || part.contains(['/', '\\', ';', '[', '\0']))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a Java binary class name",
            )
            .into());
        }
        self.inspect(frontend, binary_name)
    }

    /// Index classpath class names and copy WebJar assets without defining Java classes.
    pub fn application_inputs(&self, frontend: &Frontend) -> Result<ApplicationInputs, Error> {
        if self.0.is_empty() {
            return Ok(ApplicationInputs::default());
        }
        self.inspect(frontend, "--application-inputs")
    }

    fn inspect<T: serde::de::DeserializeOwned>(
        &self,
        frontend: &Frontend,
        selector: &str,
    ) -> Result<T, Error> {
        let directory = tempfile::tempdir()?;
        let reader = directory.path().join("UltrafastClassfile.java");
        fs::write(&reader, READER)?;
        let inputs = directory.path().join("inputs");
        let paths = self
            .0
            .iter()
            .map(std::path::absolute)
            .collect::<Result<Vec<_>, _>>()?;
        write_paths(&inputs, paths.iter().map(PathBuf::as_path))?;
        let response = checked(
            frontend
                .java()
                .arg(reader)
                .arg(inputs)
                .arg(selector)
                .arg(frontend.release.to_string()),
            "Java classfile reader",
        )?;
        Ok(serde_json::from_slice(&response)?)
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ApplicationInputs {
    pub classes: BTreeMap<String, String>,
    pub resources: Vec<ClasspathResource>,
}

#[derive(Debug, Deserialize)]
pub struct ClasspathResource {
    pub path: String,
    pub origin: String,
    #[serde(rename = "hex", deserialize_with = "resource_bytes")]
    pub bytes: Vec<u8>,
}

fn resource_bytes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    use serde::de::Error as _;
    let hex = String::deserialize(deserializer)?;
    if !hex.is_ascii() || !hex.len().is_multiple_of(2) {
        return Err(D::Error::custom("invalid classpath resource hex length"));
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(D::Error::custom))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Class {
    pub origin: String,
    pub binary_name: String,
    pub major_version: u16,
    pub minor_version: u16,
    pub flags: u16,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
    pub metadata: Metadata,
    /// Only set for annotation declarations. Defaults to `CLASS` per JLS 9.6.4.2.
    pub retention: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Member {
    pub flags: u16,
    pub name: String,
    pub descriptor: String,
    pub metadata: Metadata,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Metadata {
    /// JVMS 4.7.9.1 generic signature, with its original compile-time bounds.
    pub signature: Option<String>,
    pub annotation_default: Option<serde_json::Value>,
    pub constant_value: Option<serde_json::Value>,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    #[serde(default)]
    pub exceptions: Vec<String>,
    #[serde(default)]
    pub permitted_subclasses: Vec<String>,
    #[serde(default)]
    pub record_components: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Annotation {
    pub descriptor: String,
    pub runtime_visible: bool,
    pub parameter: Option<u8>,
    pub target: Option<TypeAnnotationTarget>,
    /// JVMS element values: `tag` and scalar `value`, enum `type` and
    /// `value`, nested `annotation`, or array `values`. Numeric values use text.
    pub values: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TypeAnnotationTarget {
    pub kind: u8,
    /// Raw target_info bytes, excluding target_type and type_path (JVMS 4.7.20.1).
    pub info: Vec<u8>,
    pub path: Vec<[u8; 2]>,
}
