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
    let archive = scratch.path().join("metadata library.jar");
    checked(
        java("javac")
            .args(["--release", "17", "-parameters", "-d"])
            .arg(scratch.path())
            .arg(fixture.join("Library.java")),
    );
    checked(
        java("jar")
            .args(["--create", "--file"])
            .arg(&archive)
            .arg("-C")
            .arg(scratch.path())
            .arg("oracle"),
    );
    fs::remove_dir_all(scratch.path().join("oracle")).unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-parameters", "-cp"])
            .arg(&archive)
            .arg("-d")
            .arg(scratch.path())
            .arg(&source)
            .arg(fixture.join("HostOracle.java")),
    );
    let classpath = env::join_paths([scratch.path(), &archive]).unwrap();
    let jvm = checked(java("java").arg("-cp").arg(classpath).arg("HostOracle"));
    assert!(!jvm.stdout.is_empty());
    let program = Frontend::new(17)
        .analyze(&fixture, &[source], std::slice::from_ref(&archive))
        .unwrap();
    let mut registry = Registry::standard();
    registry
        .extend_toml(
            r#"version = 1
[[mapping]]
kind = "annotation"
symbol = "Tx"
rust = "fixture::tx"
retention = "RUNTIME"
intercept = true

[[mapping]]
kind = "annotation"
symbol = "RepoTx"
rust = "fixture::repo_tx"
retention = "RUNTIME"
intercept = true
"#,
        )
        .unwrap();
    let generated = generate(&program, &registry).unwrap();
    let workspace = scratch.path().join("gen");
    generated
        .write_application(
            &workspace,
            Some("HostProbe"),
            &[ultrafast_translate::Resource {
                path: "templates/view.html".into(),
                origin: "src/main/resources/templates/view.html".into(),
                bytes: b"<p>unchanged</p>\r\n".to_vec(),
            }],
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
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
            .env("METADATA_JAR", &archive)
            .env("CARGO_BUILD_JOBS", "3"),
    );
    assert_eq!(native.stdout, jvm.stdout);
}
