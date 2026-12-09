//! `ultrafast build`: attribute, check and lower a trusted Java project.
use clap::Parser;
use std::{
    env,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use ultrafast_javac::{Frontend, classpath::Classpath};
use ultrafast_translate::{Diagnostic, Registry, generate};

mod report;
#[cfg(test)]
mod tests;

#[derive(Debug, Parser)]
pub struct Args {
    /// Project root containing src/main/java.
    #[arg(long, value_name = "ROOT")]
    java: PathBuf,
    /// New output workspace (default: target/ultrafast/gen under the Java root).
    #[arg(long, value_name = "DIRECTORY")]
    out: Option<PathBuf>,
    /// Attribute and validate all lowering without writing output or compiling Rust.
    #[arg(long, conflicts_with = "out")]
    check_only: bool,
    /// Write the machine-readable classification of unsupported Java features.
    #[arg(long, value_name = "FILE", requires = "check_only")]
    report: Option<PathBuf>,
    /// Java source release supported by the build-time JDK.
    #[arg(long, default_value_t = 17, value_parser = clap::value_parser!(u8).range(17..=25))]
    java_release: u8,
    /// Classpath file from the invoking build plugin; otherwise use its wrapper.
    #[arg(long, value_name = "FILE")]
    classpath: Option<PathBuf>,
    /// Trusted version-1 mapping directory (repeatable).
    #[arg(long, value_name = "DIRECTORY")]
    mappings: Vec<PathBuf>,
    /// Trusted adapter package source, supplied as NAME=DIR (repeatable).
    #[arg(long, value_name = "NAME=DIR")]
    adapter_crate: Vec<String>,
    /// Fully qualified Java main class, required if the project has multiple.
    #[arg(long, value_name = "CLASS")]
    main_class: Option<String>,
}

#[derive(Debug)]
struct Diagnostics(Vec<Diagnostic>);
impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, item) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{item}")?;
        }
        Ok(())
    }
}
impl Error for Diagnostics {}

pub fn run(args: Args) -> Result<String, Box<dyn Error>> {
    let root = args.java.canonicalize()?;
    let cp = match args.classpath {
        Some(file) => Classpath::read_file(&file)?,
        None => match (
            root.join("pom.xml").is_file(),
            root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file(),
        ) {
            // The pinned PetClinic ships both build files; Maven is the
            // default in a dual-tool project. --classpath remains explicit.
            (true, _) => Classpath::maven(&root)?,
            (false, true) => Classpath::gradle(&root, ":")?,
            (false, false) => Classpath::default(),
        },
    };
    let program = match Frontend::new(args.java_release).analyze_project(&root, cp.entries()) {
        Ok(program) => program,
        Err(error) => {
            if let Some(path) = &args.report {
                report::attribution_failure(path, args.java_release, &error)?;
            }
            return Err(error.into());
        }
    };
    let mut registry = Registry::standard();
    for dir in &args.mappings {
        registry.extend_directory(dir)?;
    }
    for dependency in &args.adapter_crate {
        let (name, path) = dependency
            .split_once('=')
            .filter(|(name, path)| !name.is_empty() && !path.is_empty())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--adapter-crate requires NAME=DIR",
                )
            })?;
        registry.bind_package(name, Path::new(path))?;
    }
    let lowered = generate(&program, &registry);
    if let Some(path) = &args.report {
        report::write(
            path,
            args.java_release,
            program.stats(),
            lowered.as_ref().err().map_or(&[][..], Vec::as_slice),
        )?;
    }
    let generated = lowered.map_err(Diagnostics)?;
    let mains: Vec<_> = generated.entries().collect();
    if args.check_only && args.main_class.is_none() {
        return Ok(format!(
            "Lowering validated for {} Java source files; no Rust build was run",
            program.units.len()
        ));
    }
    let entry = match (args.main_class.as_deref(), mains.as_slice()) {
        (Some(name), candidates) if candidates.contains(&name) => name,
        (None, [only]) => only,
        (Some(name), _) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Java main class not found: {name}"),
            )
            .into());
        }
        (None, []) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no public static void main(String[]) found",
            )
            .into());
        }
        (None, _) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "multiple Java main classes, choose --main-class: {}",
                    mains.join(", ")
                ),
            )
            .into());
        }
    };
    if args.check_only {
        return Ok(format!(
            "Lowering validated for {entry}; no Rust build was run"
        ));
    }
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map_or_else(
            || Ok(root.join("target/ultrafast/cargo")),
            std::path::absolute,
        )?;
    let destination = args.out.map_or_else(
        || Ok(root.join("target/ultrafast/gen")),
        std::path::absolute,
    )?;
    generated.write(&destination, Some(entry))?;
    let resources = root.join("src/main/resources");
    if resources.symlink_metadata().is_ok() {
        copy_resources(&resources, &destination.join("resources"))?;
    }
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let result = Command::new(cargo)
        .current_dir(&destination)
        .args(["build", "--release", "--offline", "--target-dir"])
        .arg(&target)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "generated Cargo build failed ({}):\n{}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ))
        .into());
    }
    let native = target
        .join("release")
        .join(format!("ultrafast-generated{}", env::consts::EXE_SUFFIX));
    if !native.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("native output missing: {}", native.display()),
        )
        .into());
    }
    Ok(format!("{}", native.display()))
}

fn copy_resources(source: &Path, destination: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    if kind.is_dir() {
        fs::create_dir(destination)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_resources(&child.path(), &destination.join(child.file_name()))?;
        }
        Ok(())
    } else if kind.is_file() {
        fs::copy(source, destination).map(|_| ())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a regular resource: {}", source.display()),
        ))
    }
}
