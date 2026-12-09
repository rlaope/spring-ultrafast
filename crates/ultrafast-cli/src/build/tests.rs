use super::*;

fn project(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("src/main/java");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("Launch.java"), body).unwrap();
    dir
}

fn args(root: &Path) -> Args {
    Args::parse_from(["build", "--java", root.to_str().unwrap(), "--check-only"])
}

#[test]
fn check_only_reports_unmapped_symbols_without_creating_output() {
    let dir = project("class Launch { public static void main(String[] a) { System.gc(); } }");
    let result = run(args(dir.path())).unwrap_err().to_string();
    assert!(result.contains("UF0001 unsupported java.lang.System#gc() at Launch.java:1"));
    assert!(result.contains("template=unsupported-api.yml&title="));
    assert!(!dir.path().join("target").exists());
}

#[test]
fn builds_an_executable_and_preserves_resources() {
    let dir = project(
        "class Launch { public static void main(String[] a) { System.out.println(a[0]); } }",
    );
    let root = dir.path();
    let resources = root.join("src/main/resources/templates");
    fs::create_dir_all(&resources).unwrap();
    let bytes = b"<p>unchanged</p>\r\n";
    fs::write(resources.join("index.html"), bytes).unwrap();
    let check = run(args(root)).unwrap();
    assert!(check.contains("no Rust build was run"));
    let out = root.join("custom-output");
    let build = Args::parse_from([
        "build",
        "--java",
        root.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    let artifact = run(build).unwrap();
    assert_eq!(
        fs::read(out.join("resources/templates/index.html")).unwrap(),
        bytes
    );
    let output = Command::new(artifact)
        .arg("launch argument")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        if cfg!(windows) {
            b"launch argument\r\n".as_slice()
        } else {
            b"launch argument\n".as_slice()
        }
    );
}
