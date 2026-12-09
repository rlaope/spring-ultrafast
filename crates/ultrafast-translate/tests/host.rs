use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use ultrafast_javac::Frontend;
use ultrafast_translate::{Registry, generate};

fn checked(cmd: &mut Command) -> Output {
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn java(tool: &str) -> Command {
    env::var_os("JAVA_HOME").map_or_else(
        || Command::new(tool),
        |p| Command::new(PathBuf::from(p).join("bin").join(tool)),
    )
}

#[test]
fn owned_host_matches_jvm_execution() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/host");
    let source = fixture.join("HostProbe.java");
    let scratch = tempfile::tempdir().unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-d"])
            .arg(scratch.path())
            .arg(&source),
    );
    let jvm = checked(java("java").arg("-cp").arg(scratch.path()).arg("HostProbe"));
    assert!(!jvm.stdout.is_empty());
    let program = Frontend::new(17).analyze(&fixture, &[source], &[]).unwrap();
    let generated = generate(&program, &Registry::standard()).unwrap();
    let workspace = scratch.path().join("gen");
    generated.write(&workspace, Some("HostProbe")).unwrap();
    // Keep the generated library name. Give this test its own binary target.
    let bin = workspace.join("src/bin");
    fs::create_dir(&bin).unwrap();
    fs::copy(fixture.join("driver.rs"), bin.join("host-probe.rs")).unwrap();
    let native = checked(
        Command::new(env!("CARGO"))
            .current_dir(workspace)
            .args([
                "run",
                "--offline",
                "--quiet",
                "--bin",
                "host-probe",
                "--target-dir",
            ])
            .arg(root.join("../../target/ultrafast-gen"))
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "3"),
    );
    assert_eq!(native.stdout, jvm.stdout);
}
