use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use ultrafast_javac::Frontend;
use ultrafast_translate::{Registry, generate};

fn checked(command: &mut Command) -> Output {
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        output.status.success(),
        "{command:?}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn java(tool: &str) -> Command {
    std::env::var_os("JAVA_HOME").map_or_else(
        || Command::new(tool),
        |home| Command::new(PathBuf::from(home).join("bin").join(tool)),
    )
}

#[test]
fn real_jvm_and_native_stdout_match() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/java");
    let mut sources = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "java"))
        .collect::<Vec<_>>();
    sources.sort();
    assert!(
        sources.len() >= 150,
        "the standalone JVM/native corpus shrank"
    );
    compare(&root, &sources, 17);
}

#[cfg(feature = "upstream-tests")]
#[test]
fn guarded_pattern_switch_matches_jvm() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    compare(&root, &[root.join("PatternSwitches.java")], 25);
}

fn compare(root: &Path, sources: &[PathBuf], release: u8) {
    let scratch = tempfile::tempdir().unwrap();
    let java_out = scratch.path().join("classes");
    fs::create_dir(&java_out).unwrap();
    checked(
        java("javac")
            .arg("--release")
            .arg(release.to_string())
            .args(["-encoding", "UTF-8", "-d"])
            .arg(&java_out)
            .args(sources),
    );
    let program = Frontend::new(release).analyze(root, sources, &[]).unwrap();
    let generated = generate(&program, &Registry::standard()).unwrap();
    let workspace = scratch.path().join("gen");
    generated.write(&workspace, None).unwrap();
    // Link once, then launch each translated Java entry point in a fresh native process.
    let native = scratch.path().join("native");
    checked(
        Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args([
                "--edition=2024",
                "--crate-type=rlib",
                "--crate-name=ultrafast_generated",
            ])
            .arg(workspace.join("src/lib.rs"))
            .arg("-o")
            .arg(scratch.path().join("libultrafast_generated.rlib")),
    );
    let driver = scratch.path().join("driver.rs");
    fs::write(&driver, "fn main() { let class = std::env::args().nth(1).unwrap(); ultrafast_generated::run(&class, &[]).unwrap(); }\n").unwrap();
    checked(
        Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--edition=2024")
            .arg(&driver)
            .arg("--extern")
            .arg(format!(
                "ultrafast_generated={}",
                scratch.path().join("libultrafast_generated.rlib").display()
            ))
            .arg("-o")
            .arg(&native),
    );
    assert_eq!(
        sources.len(),
        generated.entries().count(),
        "one entry point required per probe"
    );
    for class in generated.entries() {
        let jvm = checked(java("java").arg("-cp").arg(&java_out).arg(class));
        let rust = checked(Command::new(&native).arg(class));
        assert_eq!(rust.stdout, jvm.stdout, "stdout differs for {class}");
    }
    println!(
        "JVM/native stdout matches: {}/{}",
        sources.len(),
        sources.len()
    );
}
