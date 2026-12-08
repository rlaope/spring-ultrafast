use std::{fs, io::Write as _, process::Command};

mod support;

#[test]
fn generated_project_preserves_common_mappings_and_fails_closed() {
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("src/main/java");
    let resources = scratch.path().join("src/main/resources");
    let generated = scratch.path().join("converted");
    fs::create_dir_all(&input).unwrap();
    fs::create_dir_all(&resources).unwrap();
    fs::write(
        input.join("Mappings.java"),
        include_bytes!("fixtures/mappings.java"),
    )
    .unwrap();
    let config = b"fixture:\r\n  greeting: from-yaml\r\n";
    fs::write(resources.join("application.yml"), config).unwrap();
    support::assert_success(&support::migrate(&input, &generated));
    assert_eq!(
        fs::read(generated.join("config/resources/application.yml")).unwrap(),
        config
    );
    let todo = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    assert!(todo.contains("headers = ROUTE_FILTER"));
    assert!(todo.contains("throw new IllegalStateException"));
    assert!(todo.contains("JPQL"));
    let source = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    assert!(!source.contains("get_mapping(path = [\"/narrow\"])"));
    assert!(source.contains("#[query(\"SELECT id, title FROM widgets WHERE title = :name\")]"));
    let tests = generated.join("tests");
    fs::create_dir(&tests).unwrap();
    fs::write(
        tests.join("contracts.rs"),
        include_str!("fixtures/runtime.rs.in"),
    )
    .unwrap();
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(generated.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[dev-dependencies]\ntokio = {{ version = \"1\", features = [\"macros\", \"rt\"] }}"
    )
    .unwrap();
    support::cargo(&generated, "test");
}

#[test]
fn reports_invalid_java_and_rejects_overwriting_output() {
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("java");
    let generated = scratch.path().join("converted");
    fs::create_dir(&input).unwrap();
    let broken = "@RestController class Broken { @GetMapping(\"/broken\") String broken( {";
    fs::write(input.join("Broken.java"), broken).unwrap();
    support::assert_success(&support::migrate(&input, &generated));
    let report = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    assert!(report.contains("## Broken.java:1"));
    assert!(report.contains(broken));
    let source = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    assert!(!source.contains("/broken"));
    let failure = support::migrate(&input, &generated);
    assert!(!failure.status.success());
    assert!(failure.stdout.is_empty());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("not an empty directory"));
    assert_eq!(
        fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap(),
        report
    );
}

#[test]
fn migrates_a_record_from_the_command_line() {
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("java");
    let output = scratch.path().join("rust");
    fs::create_dir(&input).unwrap();
    fs::write(
        input.join("Visit.java"),
        "public record Visit(String name, int duration) {}",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_ultrafast"))
        .arg("migrate")
        .arg(input)
        .arg("--out")
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let source = fs::read_to_string(output.join("src/lib.rs")).unwrap();
    assert!(source.contains("pub struct Visit"));
    assert!(source.contains("pub duration: i32"));
    assert!(
        fs::read_to_string(output.join("Cargo.toml"))
            .unwrap()
            .contains("[workspace]")
    );
    assert!(
        fs::read_to_string(output.join("MIGRATION_TODO.md"))
            .unwrap()
            .contains("Remaining items: 0")
    );
}
