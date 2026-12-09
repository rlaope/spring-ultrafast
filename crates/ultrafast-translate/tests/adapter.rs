use std::{
    env,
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
fn registry_adapters_match_the_jvm() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/adapter");
    let source = fixture.join("AdapterProbe.java");
    let scratch = tempfile::tempdir().unwrap();
    checked(
        java("javac")
            .args(["--release", "17", "-d"])
            .arg(scratch.path())
            .arg(&source),
    );
    let jvm = checked(
        java("java")
            .arg("-cp")
            .arg(scratch.path())
            .arg("AdapterProbe"),
    );
    assert!(!jvm.stdout.is_empty());
    let program = Frontend::new(17).analyze(&fixture, &[source], &[]).unwrap();
    let mut registry = Registry::standard();
    registry
        .extend_directory(&fixture.join("mappings"))
        .unwrap();
    let Err(unbound) = generate(&program, &registry) else {
        panic!("adapter linked without a bound crate");
    };
    assert!(
        unbound
            .iter()
            .any(|d| d.what.contains("java.lang.Math#abs(int)")),
        "{unbound:#?}"
    );
    registry
        .bind_package("adapter-fixture", &fixture.join("runtime"))
        .unwrap();
    let generated = generate(&program, &registry).unwrap();
    let workspace = scratch.path().join("gen");
    generated.write(&workspace, Some("AdapterProbe")).unwrap();
    assert_eq!(
        std::fs::read(workspace.join("Cargo.lock")).unwrap(),
        std::fs::read(root.join("../../Cargo.lock")).unwrap(),
        "generated adapter builds must start from workspace-pinned versions"
    );
    let target = root.join("../../target/ultrafast-gen");
    let native = checked(
        Command::new(env!("CARGO"))
            .current_dir(workspace)
            .args(["run", "--offline", "--quiet", "--target-dir"])
            .arg(target)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_BUILD_JOBS", "3"),
    );
    assert_eq!(native.stdout, jvm.stdout);
}

#[test]
fn constant_subset_rejects_each_unsupported_call_site() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = root.join("tests/fixtures/adapter");
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("Subset.java");
    std::fs::write(
        &source,
        concat!(
            "class Subset {\n",
            "  static void call(String[] args) throws java.security.NoSuchAlgorithmException {\n",
            "    javax.crypto.Mac.getInstance(\"HmacSHA256\");\n",
            "    javax.crypto.Mac.getInstance(args[0]);\n",
            "    javax.crypto.Mac.getInstance(\"HmacSHA512\");\n",
            "    javax.crypto.Mac.getInstance(null);\n",
            "  }\n",
            "}\n",
        ),
    )
    .unwrap();
    let program = Frontend::new(17)
        .analyze(scratch.path(), &[source], &[])
        .unwrap();
    let mut registry = Registry::standard();
    registry
        .extend_directory(&fixture.join("mappings"))
        .unwrap();
    registry
        .bind_package("adapter-fixture", &fixture.join("runtime"))
        .unwrap();
    let Err(diagnostics) = generate(&program, &registry) else {
        panic!("accepted an unsupported algorithm");
    };
    assert_eq!(
        diagnostics.iter().map(|d| d.line).collect::<Vec<_>>(),
        [4, 5, 6],
        "{diagnostics:#?}"
    );
    for diagnostic in diagnostics {
        assert_eq!(diagnostic.code(), "UF0001");
        assert_eq!(diagnostic.file, "Subset.java");
        assert!(
            diagnostic
                .what
                .contains("javax.crypto.Mac#getInstance(java.lang.String)")
        );
        assert!(
            diagnostic
                .what
                .contains("argument 0 requires a compile-time constant")
        );
        assert!(diagnostic.issue_url().contains("uf-code=UF0001"));
    }
}
