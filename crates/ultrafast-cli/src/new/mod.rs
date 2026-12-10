//! Starter generation for `ultrafast new`, the Spring Initializr-style CLI command.

use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

const GIT: &str = "https://github.com/rlaope/spring-ultrafast.git";
// This Git baseline predates the facade package rename.
const REV: &str = "f9699aa8d0ecef28df8bd94d6a453d042be84d8f";
const STARTER_FEATURES: [&str; 2] = ["context", "webmvc"];
const FACADE_FEATURES: [&str; 21] = [
    "aop",
    "aspects",
    "beans",
    "context",
    "context-support",
    "core",
    "core-test",
    "expression",
    "full",
    "jdbc",
    "jms",
    "messaging",
    "orm",
    "oxm",
    "r2dbc",
    "test",
    "tx",
    "web",
    "webflux",
    "webmvc",
    "websocket",
];

/// Spring Initializr-style arguments for a new application.
#[derive(Debug, clap::Args)]
pub(super) struct Args {
    /// Package name and new directory under the working directory.
    #[arg(value_parser = parse_name)]
    name: String,
    /// Comma-separated facade features to add to the built-in context and webmvc.
    #[arg(long, value_name = "FEATURES", value_delimiter = ',',
          value_parser = clap::builder::PossibleValuesParser::new(FACADE_FEATURES))]
    deps: Vec<String>,
    /// Local facade crate directory (crates/ultrafast), instead of the pinned Git revision.
    #[arg(long, value_name = "PATH")]
    ultrafast_path: Option<PathBuf>,
}

/// Failure to write a Spring Initializr-style starter.
#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("destination already exists: {}", .0.display())]
    DestinationExists(PathBuf),
    #[error("expected the facade crate's Cargo.toml at {}", .0.display())]
    MissingFacadeManifest(PathBuf),
    #[error("facade path must be UTF-8: {}", .0.display())]
    NonUtf8Facade(PathBuf),
    #[error("{}: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },
}

fn parse_name(name: &str) -> Result<String, &'static str> {
    let valid = name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !valid {
        return Err(
            "use 1–64 ASCII characters: start with a lowercase letter, then use lowercase letters, digits, '-' or '_'",
        );
    }
    // Rust keywords, Cargo's output directories, dependencies used by the templates/macros,
    // and non-portable Windows device names cannot serve as starter package names.
    let identifier = name.replace('-', "_");
    let reserved = matches!(
        identifier.as_str(),
        "abstract"
            | "alloc"
            | "as"
            | "async"
            | "await"
            | "become"
            | "box"
            | "break"
            | "build"
            | "const"
            | "continue"
            | "core"
            | "crate"
            | "deps"
            | "do"
            | "dyn"
            | "else"
            | "enum"
            | "examples"
            | "extern"
            | "false"
            | "final"
            | "fn"
            | "for"
            | "gen"
            | "if"
            | "impl"
            | "in"
            | "incremental"
            | "let"
            | "loop"
            | "macro"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "override"
            | "priv"
            | "proc_macro"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "static"
            | "std"
            | "struct"
            | "super"
            | "tokio"
            | "trait"
            | "true"
            | "try"
            | "type"
            | "typeof"
            | "ultrafast"
            | "ultrafast_context"
            | "ultrafast_webmvc"
            | "unsafe"
            | "unsized"
            | "use"
            | "virtual"
            | "where"
            | "while"
            | "yield"
            | "aux"
            | "con"
            | "nul"
            | "prn"
    ) || name
        .strip_prefix("com")
        .or_else(|| name.strip_prefix("lpt"))
        .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit());
    if reserved {
        return Err("name is reserved; choose a different project name");
    }
    Ok(name.to_owned())
}

fn io_at<T>(path: &Path, result: io::Result<T>) -> Result<T, Error> {
    result.map_err(|source| Error::Io {
        path: path.into(),
        source,
    })
}

fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0000}'..='\u{001f}' | '\u{007f}' => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn facade_source(path: Option<&Path>, directory: &Path) -> Result<String, Error> {
    let Some(path) = path else {
        return Ok(format!(
            r#"package = "ultrafast", git = {GIT:?}, rev = {REV:?}"#
        ));
    };
    let path = directory.join(path);
    let path = io_at(&path, path.canonicalize())?;
    let manifest = path.join("Cargo.toml");
    if !manifest.is_file() {
        return Err(Error::MissingFacadeManifest(manifest));
    }
    let path = path
        .to_str()
        .ok_or_else(|| Error::NonUtf8Facade(path.clone()))?;
    Ok(format!(
        r#"package = "spring-ultrafast", path = {}"#,
        toml_string(path)
    ))
}

/// Create an independent starter beneath `directory`, like Spring Initializr.
pub(super) fn run(args: Args, directory: &Path) -> Result<String, Error> {
    let source = facade_source(args.ultrafast_path.as_deref(), directory)?;
    let features = STARTER_FEATURES
        .into_iter()
        .chain(args.deps.iter().map(String::as_str))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|feature| format!("{feature:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = include_str!("../../templates/starter/Cargo.toml.in")
        .replace("@PACKAGE_NAME@", &args.name)
        .replace("@FACADE_FEATURES@", &features)
        .replace("@FACADE_SOURCE@", &source);

    let project = directory.join(&args.name);
    // Claim a fresh directory atomically; never follow or populate an existing destination.
    match fs::create_dir(&project) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(Error::DestinationExists(project));
        }
        result => io_at(&project, result)?,
    }
    for folder in ["resources", "src"] {
        let path = project.join(folder);
        io_at(&path, fs::create_dir(&path))?;
    }
    for (name, contents) in [
        ("Cargo.toml", manifest.as_str()),
        (
            ".gitignore",
            include_str!("../../templates/starter/gitignore"),
        ),
        (
            "resources/application.yml",
            include_str!("../../templates/starter/resources/application.yml"),
        ),
        (
            "src/main.rs",
            include_str!("../../templates/starter/src/main.rs"),
        ),
        (
            "src/hello.rs",
            include_str!("../../templates/starter/src/hello.rs"),
        ),
        (
            "src/tests.rs",
            include_str!("../../templates/starter/src/tests.rs"),
        ),
    ] {
        let path = project.join(name);
        let mut file = io_at(&path, fs::File::create_new(&path))?;
        io_at(&path, file.write_all(contents.as_bytes()))?;
    }
    Ok(format!(
        "Created {}. Run `cd {} && cargo run` to start it.",
        project.display(),
        args.name
    ))
}
