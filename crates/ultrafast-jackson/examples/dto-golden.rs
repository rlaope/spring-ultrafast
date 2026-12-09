//! Lower an unchanged DTO source set without invoking unrelated Boot application hooks.
use std::{env, error::Error, fs, io, path::Path};
use ultrafast_javac::{Frontend, classpath::Classpath};
use ultrafast_translate::{Key, Kind, Registry, generate};

fn scoped_registry(registry: &mut Registry, directory: &Path) -> Result<(), Box<dyn Error>> {
    let mut paths = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    paths.sort_by_key(|entry| entry.file_name());
    for entry in paths {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            scoped_registry(registry, &path)?;
        } else if path.extension().is_some_and(|ext| ext == "toml") {
            let source = fs::read_to_string(path)?;
            // The JVM oracle calls Jackson, not Bean Validation. Keep the
            // validator annotations and their attributed metadata on the DTOs,
            // but do not initialize the unrelated validator during heap setup.
            let entries = source
                .split("[[mapping]]")
                .map(|entry| {
                    if entry.contains("kind = \"annotation\"")
                        && entry.contains("symbol = \"jakarta.validation.")
                    {
                        entry
                            .lines()
                            .filter(|line| !line.trim_start().starts_with("preflight ="))
                            .collect::<Vec<_>>()
                            .join("\n")
                            .replace("retention = \"RUNTIME\"", "retention = \"CLASS\"")
                            + "\n"
                    } else {
                        entry.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("[[mapping]]");
            registry.extend_toml(&entries)?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [sources, cp, out, main] = &args[..] else {
        return Err("usage: dto-golden SOURCES CLASSPATH OUT MAIN".into());
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cp = Classpath::read_file(Path::new(cp))?;
    let frontend = Frontend::new(25);
    let program = frontend.analyze_project(Path::new(sources), cp.entries())?;
    let mut registry = Registry::standard();
    scoped_registry(&mut registry, &repo.join("mappings"))?;
    // No validator is mounted by this driver. Preserve the real classpath
    // declaration even when its production validation mapping is not linked.
    let email = Key {
        kind: Kind::Annotation,
        symbol: "jakarta.validation.constraints.Email".into(),
        descriptor: None,
    };
    if registry.get(&email).is_none() {
        registry.extend_toml(
            r#"
version = 1
[[mapping]]
kind = "annotation"
symbol = "jakarta.validation.constraints.Email"
retention = "CLASS"
crate = "ultrafast-jackson"
rust = "ultrafast_jackson::annotation"
"#,
        )?;
    }
    registry.bind_checkout_adapters(&repo.join("crates"), &registry.adapter_packages())?;
    let workspace = generate(&program, &registry).map_err(|errors| {
        io::Error::other(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    })?;
    let out = Path::new(out);
    workspace.write(out, Some(main.to_str().ok_or("invalid main class name")?))?;
    // A dependency of a DTO can be a JPA entity with a Boot preflight hook.
    // This executable is not a Boot app. Run Jackson's hook explicitly and
    // leave the generated Java runner and all attributed metadata unchanged.
    fs::write(
        out.join("src/bin/jackson-preflight.rs"),
        r#"
fn main() -> std::process::ExitCode {
    match ultrafast_jackson::preflight(&ultrafast_generated::APP_METADATA) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}
"#,
    )?;
    Ok(())
}
