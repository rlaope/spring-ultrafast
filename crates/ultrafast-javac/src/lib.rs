//! Java source attribution and the build classpath.

pub mod classpath;
pub mod hir;

use std::{
    ffi::OsStr,
    fmt, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use hir::Program;
use serde::Deserialize;

const BRIDGE: &str = include_str!("../bridge/UltrafastFrontend.java");
const METADATA: &str = include_str!("../bridge/UltrafastMetadata.java.in");
const LOMBOK: &str = include_str!("../bridge/UltrafastLombok.java.in");
const MAPSTRUCT: &str = include_str!("../bridge/UltrafastMapStruct.java.in");
const ISSUE: &str =
    "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml";

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Protocol(serde_json::Error),
    Tool { tool: String, message: String },
    Diagnostics(Vec<Diagnostic>),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub what: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub release: u8,
}

fn url_encode(text: &str) -> String {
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

impl Diagnostic {
    pub fn issue_url(&self) -> String {
        let what = self.what.lines().next().unwrap_or("Java");
        let fqn = url_encode(what);
        let title = url_encode(&format!("{} {what}", self.code));
        let snippet = url_encode(&format!(
            "// Location: {}:{}:{}",
            self.file, self.line, self.column
        ));
        format!(
            "{ISSUE}&title={title}&fqn={fqn}&uf-code={}&library=Java%20{}&snippet={snippet}",
            self.code, self.release,
        )
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{} unsupported {} at {}:{}\n{}",
            self.code,
            self.what.replace('\n', " "),
            self.file,
            self.line,
            self.issue_url()
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(out, "Java front-end I/O: {error}"),
            Self::Protocol(error) => write!(out, "Invalid Java front-end response: {error}"),
            Self::Tool { tool, message } => write!(out, "{tool}: {message}"),
            Self::Diagnostics(diagnostics) => {
                for (i, diagnostic) in diagnostics.iter().enumerate() {
                    if i > 0 {
                        writeln!(out)?;
                    }
                    write!(out, "{diagnostic}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Protocol(error) => Some(error),
            _ => None,
        }
    }
}
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Protocol(error)
    }
}

/// Configuration for OpenJDK attribution. The JDK must support the selected release.
#[derive(Debug, Clone)]
pub struct Frontend {
    pub release: u8,
    pub java_home: Option<PathBuf>,
}

impl Frontend {
    pub fn new(release: u8) -> Self {
        Self {
            release,
            java_home: std::env::var_os("JAVA_HOME").map(PathBuf::from),
        }
    }

    pub(crate) fn java(&self) -> Command {
        self.java_home.as_ref().map_or_else(
            || Command::new("java"),
            |home| Command::new(home.join("bin/java")),
        )
    }

    /// Parse and attribute all supplied sources together. Relative input paths are
    /// resolved against the current directory; `source_root` controls HIR paths.
    /// A failed parse, attribution or name binding returns no partial program.
    pub fn analyze(
        &self,
        source_root: &Path,
        sources: &[PathBuf],
        classpath: &[PathBuf],
    ) -> Result<Program, Error> {
        if !(17..=25).contains(&self.release) {
            return Err(Error::Tool {
                tool: "javac".into(),
                message: format!("Java release {} is outside 17–25", self.release),
            });
        }
        if sources.is_empty() {
            return Ok(Program::default());
        }
        let source_root = source_root.canonicalize()?;
        let mut canonical_sources = sources
            .iter()
            .map(fs::canonicalize)
            .collect::<Result<Vec<_>, _>>()?;
        canonical_sources.sort_unstable();
        canonical_sources.dedup();
        for path in &canonical_sources {
            if !path.starts_with(&source_root) {
                return Err(Error::Tool {
                    tool: "javac".into(),
                    message: format!("{} is outside {}", path.display(), source_root.display()),
                });
            }
        }
        let directory = tempfile::tempdir()?;
        let bridge = directory.path().join("UltrafastFrontend.java");
        fs::write(
            &bridge,
            BRIDGE
                .replace("/* ULTRAFAST_METADATA */", METADATA)
                .replace("/* ULTRAFAST_LOMBOK */", LOMBOK)
                .replace("/* ULTRAFAST_MAPSTRUCT */", MAPSTRUCT),
        )?;
        let paths = directory.path().join("inputs");
        write_paths(&paths, canonical_sources.iter().map(PathBuf::as_path))?;
        let dependencies = directory.path().join("dependencies");
        let classpath = classpath
            .iter()
            .map(std::path::absolute)
            .collect::<Result<Vec<_>, _>>()?;
        write_paths(&dependencies, classpath.iter().map(PathBuf::as_path))?;
        let result = checked(
            self.java()
                .arg("--add-exports=jdk.compiler/com.sun.tools.javac.tree=ALL-UNNAMED")
                .arg("--add-exports=jdk.compiler/com.sun.tools.javac.code=ALL-UNNAMED")
                .arg(&bridge)
                .arg(self.release.to_string())
                .arg(source_root)
                .arg(paths)
                .arg(dependencies),
            "Java attribution",
        )?;
        #[derive(Deserialize)]
        struct Response {
            diagnostics: Option<Vec<Diagnostic>>,
            program: Option<Program>,
        }
        let mut deserializer = serde_json::Deserializer::from_slice(&result);
        deserializer.disable_recursion_limit();
        let response = Response::deserialize(&mut deserializer)?;
        match (response.diagnostics, response.program) {
            (Some(diagnostics), None) if !diagnostics.is_empty() => {
                Err(Error::Diagnostics(diagnostics))
            }
            (None, Some(program)) => Ok(program),
            _ => Err(Error::Tool {
                tool: "Java attribution".into(),
                message: "invalid response envelope".into(),
            }),
        }
    }

    pub fn analyze_project(&self, project: &Path, classpath: &[PathBuf]) -> Result<Program, Error> {
        let root = project.join("src/main/java");
        self.analyze(&root, &java_sources(&root)?, classpath)
    }
}

pub fn java_sources(root: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
            } else if path.extension() == Some(OsStr::new("java"))
                && (kind.is_file() || path.is_file())
            {
                files.push(path);
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

pub(crate) fn write_paths<'a>(
    path: &Path,
    entries: impl Iterator<Item = &'a Path>,
) -> Result<(), Error> {
    let mut data = Vec::new();
    for entry in entries {
        let text = entry.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Java requires UTF-8 file paths",
            )
        })?;
        data.extend_from_slice(text.as_bytes());
        data.push(0);
    }
    fs::write(path, data)?;
    Ok(())
}

pub(crate) fn checked(command: &mut Command, tool: &str) -> Result<Vec<u8>, Error> {
    let result = command.output().map_err(|error| Error::Tool {
        tool: tool.into(),
        message: format!("could not run {:?}: {error}", command.get_program()),
    })?;
    if !result.status.success() {
        return Err(Error::Tool {
            tool: tool.into(),
            message: format!(
                "{}\n{}{}",
                result.status,
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            ),
        });
    }
    Ok(result.stdout)
}
