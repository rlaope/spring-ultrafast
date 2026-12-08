use std::{
    fmt,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

mod java;
mod render;
mod repository;
mod spring;

/// Arguments to `ultrafast migrate` for a Spring Java source tree.
#[derive(Debug, clap::Args)]
pub struct Args {
    /// A Java source directory, Maven/Gradle project root, or its src/main directory.
    pub java_src_dir: PathBuf,
    /// New or empty destination directory for the standalone Rust package.
    #[arg(long)]
    pub out: PathBuf,
    /// Local path to the ultrafast facade crate, instead of the pinned Git dependency.
    #[arg(long)]
    pub ultrafast_path: Option<PathBuf>,
}

/// Failure to read, parse, or write a Spring Java migration.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A migration file or directory could not be accessed.
    #[error("{path}: {source}")]
    Io {
        /// Path at which the operation failed.
        path: PathBuf,
        /// Underlying filesystem error.
        source: io::Error,
    },
    /// The supplied paths are not usable for migration.
    #[error("{0}")]
    Input(String),
    /// The Java grammar could not start.
    #[error("could not load the Java grammar: {0}")]
    Language(#[from] tree_sitter::LanguageError),
}

/// Counts written by a Spring Java migration.
#[derive(Debug)]
pub struct Summary {
    /// Number of Java files parsed, including package declarations.
    pub java_files: usize,
    /// Number of Spring configuration files copied.
    pub configuration_files: usize,
    /// Number of review items in `MIGRATION_TODO.md`.
    pub remaining: usize,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Migrated {} Java files; copied {} configuration files. Remaining items: {} (MIGRATION_TODO.md)",
            self.java_files, self.configuration_files, self.remaining
        )
    }
}

fn io_at<T>(path: &Path, result: io::Result<T>) -> Result<T, Error> {
    result.map_err(|source| Error::Io {
        path: path.into(),
        source,
    })
}

fn files(dir: &Path, output: &mut Vec<PathBuf>) -> Result<(), Error> {
    for entry in io_at(dir, fs::read_dir(dir))? {
        let entry = io_at(dir, entry)?;
        let path = entry.path();
        let kind = io_at(&path, entry.file_type())?;
        if kind.is_dir() {
            files(&path, output)?;
        } else if kind.is_file() {
            output.push(path);
        }
    }
    Ok(())
}

fn configuration(path: &Path) -> bool {
    let name = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    (name == "application" || name.starts_with("application-"))
        && matches!(
            path.extension().and_then(|value| value.to_str()),
            Some("properties" | "yml" | "yaml")
        )
}

fn output_root(path: &Path) -> Result<PathBuf, Error> {
    if path.exists() {
        let existing = io_at(path, path.canonicalize())?;
        if !existing.is_dir() || io_at(path, fs::read_dir(path))?.next().is_some() {
            return Err(Error::Input(format!(
                "destination is not an empty directory: {}",
                path.display()
            )));
        }
        return Ok(existing);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Some(name) = path.file_name() else {
        return Err(Error::Input(format!(
            "invalid destination: {}",
            path.display()
        )));
    };
    Ok(output_root_parent(parent)?.join(name))
}

fn output_root_parent(path: &Path) -> Result<PathBuf, Error> {
    match path.canonicalize() {
        Ok(p) => Ok(p),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let name = path.file_name().ok_or_else(|| {
                Error::Input(format!("invalid destination parent: {}", path.display()))
            })?;
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            Ok(output_root_parent(parent)?.join(name))
        }
        result => io_at(path, result),
    }
}

fn write_new(path: &Path, contents: &[u8]) -> Result<(), Error> {
    use std::io::Write as _;
    let mut file = io_at(path, fs::File::create_new(path))?;
    io_at(path, file.write_all(contents))
}

/// Convert Spring Java source and configuration files; write a separate Rust package and review ledger.
pub fn run(args: Args) -> Result<Summary, Error> {
    let input = io_at(&args.java_src_dir, args.java_src_dir.canonicalize())?;
    let out = output_root(&args.out)?;
    let facade = args
        .ultrafast_path
        .as_deref()
        .map(|path| {
            let path = io_at(path, path.canonicalize())?;
            if !path.join("Cargo.toml").is_file() {
                return Err(Error::Input(format!(
                    "expected the facade crate's Cargo.toml at {}",
                    path.display()
                )));
            }
            path.to_str()
                .map(str::to_owned)
                .ok_or_else(|| Error::Input("facade path must be UTF-8".into()))
        })
        .transpose()?;
    let root = if input.join("src/main/java").is_dir() {
        input.join("src/main")
    } else {
        input.clone()
    };
    let (scan, java_root) = if root.join("java").is_dir() {
        (root.clone(), root.join("java"))
    } else if root.file_name().is_some_and(|name| name == "java")
        && root.with_file_name("resources").is_dir()
    {
        (root.parent().unwrap_or(&root).to_path_buf(), root)
    } else {
        (root.clone(), root)
    };
    if out.starts_with(&scan) || scan.starts_with(&out) {
        return Err(Error::Input(
            "source and destination must not overlap".into(),
        ));
    }
    let mut paths = Vec::new();
    files(&scan, &mut paths)?;
    paths.sort();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_java::LANGUAGE.into())?;
    let mut sources = Vec::new();
    let mut configs = Vec::new();
    for path in paths {
        let relative = path.strip_prefix(&scan).unwrap_or(&path);
        if path.starts_with(&java_root) && path.extension().is_some_and(|ext| ext == "java") {
            let text = io_at(&path, fs::read_to_string(&path))?;
            let tree = parser
                .parse(&text, None)
                .ok_or_else(|| Error::Input(format!("could not parse {}", path.display())))?;
            sources.push(java::Source {
                path: relative.to_string_lossy().into_owned(),
                text,
                tree,
            });
        } else if configuration(&path) {
            configs.push((relative.to_path_buf(), io_at(&path, fs::read(&path))?));
        }
    }
    if sources.is_empty() {
        return Err(Error::Input(format!(
            "no Java sources under {}",
            java_root.display()
        )));
    }
    let mut report = Report::default();
    let program = java::Program::new(&sources, &mut report);
    let generated = render::project(&program, &mut report);
    let src = out.join("src");
    io_at(&src, fs::create_dir_all(&src))?;
    write_new(
        &out.join("Cargo.toml"),
        render::manifest(facade.as_deref()).as_bytes(),
    )?;
    write_new(&src.join("lib.rs"), generated.as_bytes())?;
    write_new(&out.join("MIGRATION_TODO.md"), report.markdown().as_bytes())?;
    for (path, contents) in &configs {
        let target = out.join("config").join(path);
        if let Some(parent) = target.parent() {
            io_at(parent, fs::create_dir_all(parent))?;
        }
        write_new(&target, contents)?;
    }
    Ok(Summary {
        java_files: sources.len(),
        configuration_files: configs.len(),
        remaining: report.items.len(),
    })
}

#[derive(Default)]
struct Report {
    items: std::collections::BTreeSet<Item>,
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Item {
    path: String,
    line: usize,
    offset: usize,
    reason: String,
    snippet: String,
}

impl Report {
    fn add(
        &mut self,
        source: &java::Source,
        node: tree_sitter::Node<'_>,
        reason: impl Into<String>,
    ) {
        self.items.insert(Item {
            path: source.path.clone(),
            line: node.start_position().row + 1,
            offset: node.start_byte(),
            reason: reason.into(),
            snippet: source.text(node).into(),
        });
    }

    fn markdown(&self) -> String {
        let mut out = format!(
            "# Migration TODO\n\nRemaining items: {}\n\nThis is a migration starter, not a behavior-equivalent application. A stub reports its Java source location. Review the listed gaps before running in production. Deployment, Java build files, tests outside the input, and non-configuration resources are not migrated.\n",
            self.items.len()
        );
        for item in &self.items {
            let _ = writeln!(out, "\n## {}:{}\n\n{}\n", item.path, item.line, item.reason);
            for line in item.snippet.lines() {
                let _ = writeln!(out, "    {line}");
            }
        }
        out
    }
}
