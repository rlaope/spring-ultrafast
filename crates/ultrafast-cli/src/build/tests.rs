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
    assert!(result.contains("template=unsupported-api.yml&uf-code=UF0001"));
    assert!(!dir.path().join("target").exists());
}

#[test]
fn check_only_prefills_issue_for_deeply_indented_native_method() {
    let dir = project(&format!(
        "class Launch {{ // before\n{}static native int 漢字(); // + & %\n}} // after\n",
        " ".repeat(2_000),
    ));
    let report = dir.path().join("report.json");
    let args = Args::parse_from([
        "build",
        "--java",
        dir.path().to_str().unwrap(),
        "--check-only",
        "--report",
        report.to_str().unwrap(),
    ]);
    let failure = run(args).unwrap_err().to_string();
    assert!(
        failure.contains("UF0002 unsupported construct native method at Launch.java:2"),
        "{failure}"
    );
    let result: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    let diagnostic = &result["unsupported_constructs"][0];
    assert_eq!(diagnostic["file"], "Launch.java");
    assert_eq!(diagnostic["line"], 2);
    let url = diagnostic["issue_url"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a prefilled issue URL, got {failure}"));
    assert!(failure.lines().any(|line| line == url), "{failure}");
    assert!(url.len() <= 2_000, "{url}");
    assert!(
        url.ends_with("&snippet=static%20native%20int%20%E6%BC%A2%E5%AD%97%28%29%3B%20%2F%2F%20%2B%20%26%20%25"),
        "{url}"
    );
    for field in [
        "uf-code=UF0002",
        "library=application",
        "fqn=native%20method",
    ] {
        assert!(url.split('&').any(|pair| pair == field), "{url}");
    }
    assert!(!url.contains("Launch.java"), "{url}");
}

#[test]
fn check_only_keeps_construct_and_external_symbol_failures_separate() {
    let dir = project(
        "class Launch { static native int foreign();\n public static void main(String[] a) { System.gc(); } }",
    );
    let report = dir.path().join("report.json");
    let args = Args::parse_from([
        "build",
        "--java",
        dir.path().to_str().unwrap(),
        "--check-only",
        "--report",
        report.to_str().unwrap(),
    ]);
    let failure = run(args).unwrap_err().to_string();
    assert!(
        failure.contains("UF0002 unsupported construct native method at Launch.java:1"),
        "{failure}"
    );
    assert!(
        failure.contains("UF0001 unsupported java.lang.System#gc() at Launch.java:2"),
        "{failure}"
    );
    let result: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(result["unsupported_constructs"][0]["code"], "UF0002");
    assert_eq!(result["unsupported_constructs"][0]["line"], 1);
    assert_eq!(result["unsupported_symbols"]["jdk"][0]["code"], "UF0001");
    assert_eq!(
        result["unsupported_symbols"]["jdk"][0]["symbol"],
        "java.lang.System#gc()"
    );
    assert_eq!(result["unsupported_symbols"]["jdk"][0]["owner"], "jdk");
    for (item, fqn, library, code, snippet) in [
        (
            &result["unsupported_constructs"][0],
            "native%20method",
            "application",
            "UF0002",
            "class%20Launch%20%7B%20static%20native%20int%20foreign%28%29%3B",
        ),
        (
            &result["unsupported_symbols"]["jdk"][0],
            "java.lang.System%23gc%28%29",
            "Java%2017",
            "UF0001",
            "%20public%20static%20void%20main%28String%5B%5D%20a%29%20%7B%20System.gc%28%29%3B%20%7D%20%7D",
        ),
    ] {
        let url = item["issue_url"].as_str().unwrap();
        assert!(failure.lines().any(|line| line == url), "{failure}");
        for (name, value) in [
            ("fqn", fqn),
            ("library", library),
            ("uf-code", code),
            ("snippet", snippet),
        ] {
            assert!(
                url.split('&')
                    .any(|query| query == format!("{name}={value}")),
                "{url}"
            );
        }
    }
    assert!(!dir.path().join("target").exists());
}

#[test]
fn shipped_java_registry_selects_one_cargo_source_mode() {
    let dir = project(
        "public class Launch { public static void main(String[] args) { System.out.println(Math.max(1, args.length)); } }",
    );
    let root = dir.path();
    let registry = registry::load(&args(root)).unwrap();
    assert!(
        registry
            .adapter_packages()
            .contains("ultrafast-spring-adapters")
    );
    let program = Frontend::new(17).analyze_project(root, &[]).unwrap();
    let out = root.join("gen");
    generate(&program, &registry)
        .unwrap()
        .write(&out, Some("Launch"))
        .unwrap();
    let manifest = fs::read_to_string(out.join("Cargo.toml")).unwrap();
    let release = option_env!("ULTRAFAST_RELEASE_REGISTRY") == Some("1");
    let binding = if release {
        format!("version = \"={}\"", env!("CARGO_PKG_VERSION"))
    } else {
        "path = \"".into()
    };
    for name in [
        "ultrafast-expression",
        "ultrafast-translate",
        "ultrafast-jdk",
    ] {
        assert!(
            manifest.contains(&format!("{name:?} = {{ {binding}")),
            "{manifest}"
        );
    }
}

#[test]
fn builds_an_executable_and_preserves_resources() {
    let dir = project(include_str!("fixtures/Launch.java"));
    let root = dir.path();
    let sources = root.join("src/main/java");
    for (file, source) in [
        ("Payload.java", include_str!("fixtures/Payload.java")),
        ("Status.java", include_str!("fixtures/Status.java")),
        ("Transform.java", include_str!("fixtures/Transform.java")),
    ] {
        fs::write(sources.join(file), source).unwrap();
    }
    let java = |tool: &str| {
        env::var_os("JAVA_HOME").map_or_else(
            || Command::new(tool),
            |home| Command::new(PathBuf::from(home).join("bin").join(tool)),
        )
    };
    let classes = root.join("classes");
    fs::create_dir(&classes).unwrap();
    let compiled = java("javac")
        .args(["--release", "17", "-d"])
        .arg(&classes)
        .args(
            [
                "Launch.java",
                "Payload.java",
                "Status.java",
                "Transform.java",
            ]
            .map(|p| sources.join(p)),
        )
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let jvm = java("java")
        .arg("-cp")
        .arg(&classes)
        .args(["Launch", "launch argument"])
        .output()
        .unwrap();
    assert!(
        jvm.status.success(),
        "{}",
        String::from_utf8_lossy(&jvm.stderr)
    );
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
    assert!(!jvm.stdout.is_empty());
    assert_eq!(output.stdout, jvm.stdout);
}
