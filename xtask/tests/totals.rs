use std::fs;
use std::path::Path;
use std::process::Command;

fn upstream_test(root: &Path, project: &str, module: &str, file: &str) {
    let dir = root.join(project).join(module).join("src/test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(file),
        "@Test void test() {}\n@ParameterizedTest(name = \"param\")\n@TestFactory\n@RepeatedTest(2)\n@TestInstance(X)\n// @Test\n",
    )
    .unwrap();
}

#[test]
fn totals_accepts_multiple_project_roots_and_preserves_unspecified_projects() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compat-totals");
    let root = tmp.join("output");
    let compat = root.join("compat");
    fs::create_dir_all(&compat).unwrap();
    fs::write(compat.join("totals.json"), "{\"spring-web\": 9}\n").unwrap();

    let projects: &[(&str, &[&str])] = &[
        (
            "spring-boot",
            &[
                "core/spring-boot",
                "core/spring-boot-autoconfigure",
                "module/spring-boot-actuator",
            ],
        ),
        ("spring-security", &["core", "web", "config"]),
        ("spring-data-jpa", &["spring-data-jpa"]),
        ("spring-data-commons", &[""]),
        (
            "thymeleaf",
            &[
                "tests/thymeleaf-tests-core",
                "tests/thymeleaf-tests-spring5",
                "tests/thymeleaf-tests-spring6",
                "tests/thymeleaf-tests-springsecurity5",
                "tests/thymeleaf-tests-springsecurity6",
            ],
        ),
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    command.args(["compat", "totals", "--root"]).arg(&root);
    for &(project, modules) in projects {
        for module in modules {
            upstream_test(&tmp, project, module, "Test.java");
        }
        command
            .arg("--project")
            .arg(format!("{project}={}", tmp.join(project).display()));
    }
    upstream_test(
        &tmp,
        "spring-boot",
        "module/spring-boot-jdbc",
        "Ignored.java",
    );
    upstream_test(
        &tmp,
        "spring-data-jpa",
        "spring-data-envers",
        "Ignored.java",
    );
    upstream_test(
        &tmp,
        "thymeleaf",
        "examples/thymeleaf-examples",
        "Ignored.java",
    );
    upstream_test(&tmp, "spring-boot", "core/spring-boot", "Test.kt");
    upstream_test(&tmp, "spring-boot", "core/spring-boot", "Ignored.txt");

    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = compat.join("totals.json");
    let before = fs::read_to_string(&path).unwrap();
    let totals: serde_json::Value = serde_json::from_str(&before).unwrap();
    assert_eq!(
        totals,
        serde_json::json!({
            "spring-web": 9,
            "spring-boot": 6,
            "spring-boot-actuator": 3,
            "spring-boot-autoconfigure": 3,
            "spring-security-core": 3,
            "spring-security-config": 3,
            "spring-security-web": 3,
            "spring-data-jpa": 3,
            "spring-data-commons": 3,
            "thymeleaf": 15,
        })
    );

    for (project, error) in [
        ("invalid", "expected <name>=<path>"),
        ("unknown=/tmp", "unknown upstream"),
        ("spring-data-jpa=/missing", "read_dir"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["compat", "totals", "--project", project, "--root"])
            .arg(&root)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains(error));
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    upstream_test(&tmp, "framework", "spring-web", "Test.java");
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["compat", "totals", "--root"])
        .arg(&root)
        .arg("--spring-src")
        .arg(tmp.join("framework"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut expected = totals;
    expected["spring-web"] = 4.into();
    let refreshed: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(refreshed, expected);
}

#[test]
fn compat_check_tolerates_missing_and_empty_ledgers() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compat-empty-project-ledgers");
    let compat = root.join("compat");
    fs::create_dir_all(compat.join("mapping")).unwrap();
    fs::write(
        compat.join("totals.json"),
        "{\"spring-boot\": 11, \"thymeleaf\": 7}\n",
    )
    .unwrap();
    fs::write(compat.join("mapping/spring-boot.toml"), "test = []\n").unwrap();
    fs::write(
        compat.join("mapping/spring-security-core.toml"),
        "# Not started\n",
    )
    .unwrap();
    assert!(xtask::compat_command(&root, false).unwrap());
    assert!(xtask::compat_command(&root, true).unwrap());
    let stats: serde_json::Value =
        serde_json::from_slice(&fs::read(compat.join("compat.json")).unwrap()).unwrap();
    assert_eq!(
        stats,
        serde_json::json!({
            "spring-boot": {"total": 11, "ported_passing": 0, "ported_failing": 0, "not_applicable": 0},
            "thymeleaf": {"total": 7, "ported_passing": 0, "ported_failing": 0, "not_applicable": 0},
        })
    );
}
