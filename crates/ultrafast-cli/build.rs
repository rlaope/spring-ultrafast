use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

fn collect(root: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect(&path, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "toml") {
            files.push(path);
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"));
    let bundled = manifest.join("registry");
    // Cargo turns the checkout's symlink into a real directory in the archive.
    let packaged = fs::symlink_metadata(&bundled).is_ok_and(|metadata| metadata.is_dir());
    let root = if packaged {
        bundled
    } else {
        manifest.join("../../mappings")
    };
    let root = root.canonicalize()?;
    println!("cargo:rerun-if-changed={}", root.display());
    println!("cargo:rerun-if-env-changed=ULTRAFAST_RELEASE_REGISTRY");
    let release_override = match env::var("ULTRAFAST_RELEASE_REGISTRY").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => false,
        Ok("1") => true,
        _ => {
            return Err(io::Error::other(
                "ULTRAFAST_RELEASE_REGISTRY must be 0 or 1",
            ));
        }
    };
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err(io::Error::other("the shipped Java mapping tree is empty"));
    }
    let release = packaged || release_override;
    let mut output =
        format!("const RELEASE: bool = {release};\nconst SHIPPED: &[(&str, &str)] = &[\n");
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = path.strip_prefix(&root).expect("mapping in its root");
        let name = name
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF-8 mapping path"))?;
        let path = path
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF-8 mapping path"))?;
        use std::fmt::Write as _;
        writeln!(output, "({name:?}, include_str!({path:?})),").expect("write to String");
    }
    output.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"))
            .join("java_registry.rs"),
        output,
    )
}
