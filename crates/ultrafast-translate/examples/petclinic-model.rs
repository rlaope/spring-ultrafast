//! Strict compile-only gate for the pinned, unmodified PetClinic domain classes.
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use ultrafast_javac::{Frontend, classpath::Classpath};
use ultrafast_translate::{Registry, generate};

const MODEL_SOURCES: &[&str] = &[
    "model/BaseEntity.java",
    "model/NamedEntity.java",
    "model/Person.java",
    "owner/Owner.java",
    "owner/Pet.java",
    "owner/PetType.java",
    "owner/Visit.java",
    "vet/Specialty.java",
    "vet/Vet.java",
    "vet/Vets.java",
];

fn run(
    root: &Path,
    target: &Path,
    mappings: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cp = Classpath::maven(root)?;
    let source_root = root.join("src/main/java");
    let package = source_root.join("org/springframework/samples/petclinic");
    let sources: Vec<_> = MODEL_SOURCES.iter().map(|p| package.join(p)).collect();
    let program = Frontend::new(17).analyze(&source_root, &sources, cp.entries())?;
    if program.units.len() != MODEL_SOURCES.len() || program.stats().unresolved != 0 {
        return Err("the selected PetClinic source set was not fully attributed".into());
    }
    let mut registry = Registry::standard();
    if let Some(root) = mappings {
        registry.extend_directory(root)?;
    }
    let generated = match generate(&program, &registry) {
        Ok(generated) => generated,
        Err(unsupported) => {
            eprintln!(
                "PetClinic native model: {} untouched Java files, {} blocking diagnostics",
                program.units.len(),
                unsupported.len()
            );
            for error in unsupported {
                eprintln!("{error}");
            }
            return Err("PetClinic model lowering failed; no Rust workspace was emitted".into());
        }
    };
    let scratch = tempfile::tempdir()?;
    let out = scratch.path().join("gen");
    generated.write(&out, None)?;
    let status = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&out)
        .args(["build", "--offline", "--target-dir"])
        .arg(target)
        .status()?;
    if !status.success() {
        return Err(format!("PetClinic model Cargo build: {status}").into());
    }
    println!(
        "PetClinic native model: {} untouched Java files compiled",
        sources.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let (root, target, mappings) = match args.as_slice() {
        [root, target] => (root, target, None),
        [root, target, mappings] => (root, target, Some(mappings.as_path())),
        _ => {
            eprintln!(
                "usage: petclinic-model <pinned PetClinic root> <shared target directory> [mappings root]"
            );
            return ExitCode::FAILURE;
        }
    };
    match run(root, target, mappings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
