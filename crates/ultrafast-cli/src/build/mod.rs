//! `ultrafast build`: attribute, check and lower a trusted Java project.
use clap::Parser;
use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use ultrafast_javac::{Frontend, classpath::Classpath};
use ultrafast_translate::{Resource, generate};

mod registry;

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
    /// Compile classpath file from the invoking build plugin; otherwise use its wrapper.
    /// Also supplies runtime inputs unless --runtime-classpath is present.
    #[arg(long, value_name = "FILE")]
    classpath: Option<PathBuf>,
    /// Runtime classpath file for Boot conditions and classpath resources.
    #[arg(long, value_name = "FILE")]
    runtime_classpath: Option<PathBuf>,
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

pub fn run(args: Args) -> Result<String, Box<dyn Error>> {
    let root = args.java.canonicalize()?;
    let maven = root.join("pom.xml").is_file();
    let gradle = root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file();
    let cp = match &args.classpath {
        Some(file) => Classpath::read_file(file)?,
        None => match (maven, gradle) {
            // The pinned PetClinic ships both build files; Maven is the
            // default in a dual-tool project. --classpath remains explicit.
            (true, _) => Classpath::maven(&root)?,
            (false, true) => Classpath::gradle(&root, ":")?,
            (false, false) => Classpath::default(),
        },
    };
    let frontend = Frontend::new(args.java_release);
    let mut links = report::IssueLinks {
        root: &root,
        release: args.java_release,
        declarations: &[],
        classes: None,
        resources: &[],
    };
    let program = match frontend.analyze_project(&root, cp.entries()) {
        Ok(program) => program,
        Err(error) => {
            if let Some(path) = &args.report {
                report::attribution_failure(path, &links, &error)?;
            }
            if matches!(error, ultrafast_javac::Error::Diagnostics(_)) {
                return Err(io::Error::other(links.rewrite(&error.to_string())).into());
            }
            return Err(error.into());
        }
    };
    links.declarations = &program.declarations;
    let registry = registry::load(&args)?;
    let lowered = generate(&program, &registry);
    if let Some(path) = &args.report {
        report::write(
            path,
            &links,
            program.stats(),
            lowered.as_ref().err().map_or(&[][..], Vec::as_slice),
        )?;
    }
    let generated = lowered.map_err(|diagnostics| {
        let mut message = String::new();
        for (index, diagnostic) in diagnostics.iter().enumerate() {
            if index != 0 {
                message.push('\n');
            }
            let display = diagnostic.to_string();
            if let Some((header, _)) = display.rsplit_once('\n') {
                message.push_str(header);
                message.push('\n');
                let link = report::translation_url(&links, diagnostic);
                message.push_str(link.as_deref().unwrap_or(report::NO_LINK));
            } else {
                message.push_str(&display);
            }
        }
        io::Error::other(message)
    })?;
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
    let runtime_cp = match (
        &args.runtime_classpath,
        args.classpath.is_some(),
        maven,
        gradle,
    ) {
        (Some(file), _, _, _) => Classpath::read_file(file)?,
        (None, false, true, _) => Classpath::maven_runtime(&root)?,
        (None, false, false, true) => Classpath::gradle_runtime(&root, ":")?,
        _ => cp,
    };
    let inputs = runtime_cp.application_inputs(&frontend)?;
    let mut resources = std::collections::BTreeMap::new();
    let resource_root = root.join("src/main/resources");
    if resource_root.symlink_metadata().is_ok() {
        read_resources(&resource_root, &root, &resource_root, &mut resources)?;
    }
    for item in inputs.resources {
        resources.entry(item.path.clone()).or_insert(Resource {
            path: item.path,
            origin: item.origin,
            bytes: item.bytes,
        });
    }
    let resources: Vec<_> = resources.into_values().collect();
    generated.write_runtime_application(&destination, Some(entry), &resources, &inputs.classes)?;
    links.classes = Some(&inputs.classes);
    links.resources = &resources;
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for (enabled, label, bin) in [
        (
            generated.needs_preflight(),
            "preflight",
            "ultrafast-preflight",
        ),
        (generated.needs_aot(), "AOT", "ultrafast-aot"),
    ] {
        if !enabled {
            continue;
        }
        let result = Command::new(&cargo)
            .current_dir(&destination)
            .args(["run", "--release", "--quiet", "--bin", bin, "--target-dir"])
            .arg(&target)
            .output()?;
        if !result.status.success() {
            let diagnostic = links.rewrite(&String::from_utf8_lossy(&result.stderr));
            return Err(io::Error::other(format!(
                "Application {label} failed ({}):\n{diagnostic}",
                result.status
            ))
            .into());
        }
    }
    let result = Command::new(cargo)
        .current_dir(&destination)
        .args([
            "build",
            "--release",
            "--bin",
            "ultrafast-generated",
            "--target-dir",
        ])
        .arg(&target)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "generated Cargo build failed ({}):\n{}",
            result.status,
            links.rewrite(&String::from_utf8_lossy(&result.stderr))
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

fn read_resources(
    source: &Path,
    root: &Path,
    resource_root: &Path,
    output: &mut std::collections::BTreeMap<String, Resource>,
) -> io::Result<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    if kind.is_dir() {
        for child in fs::read_dir(source)? {
            read_resources(&child?.path(), root, resource_root, output)?;
        }
        Ok(())
    } else if kind.is_file() {
        let relative = |base| -> io::Result<String> {
            let path = source.strip_prefix(base).map_err(io::Error::other)?;
            path.to_str()
                .map(|text| text.replace(std::path::MAIN_SEPARATOR, "/"))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("invalid UTF-8 resource name {}", source.display()),
                    )
                })
        };
        let path = relative(resource_root)?;
        output.insert(
            path.clone(),
            Resource {
                path,
                origin: relative(root)?,
                bytes: fs::read(source)?,
            },
        );
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a regular resource: {}", source.display()),
        ))
    }
}
