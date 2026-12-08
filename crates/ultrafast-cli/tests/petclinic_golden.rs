use std::{fs, path::PathBuf, process::Command};

mod support;

#[test]
fn migrates_the_pinned_java_petclinic_and_checks_generated_rust() {
    let scratch = tempfile::tempdir().unwrap();
    let archive =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/petclinic-1a87d298.tar.gz");
    support::assert_success(
        &Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(scratch.path())
            .output()
            .unwrap(),
    );
    let generated = scratch.path().join("converted");
    let output = support::migrate(scratch.path(), &generated);
    support::assert_success(&output);
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let source = fs::read_to_string(generated.join("src/lib.rs")).unwrap();
    let todo = fs::read_to_string(generated.join("MIGRATION_TODO.md")).unwrap();
    let mut snapshot = String::from_utf8(output.stdout).unwrap();
    for line in source.lines().map(str::trim).filter(|line| {
        line.contains("_mapping(")
            || line.contains("::orm::entity(")
            || line.contains("::orm::repository_trait(")
    }) {
        snapshot.push_str(line);
        snapshot.push('\n');
    }
    assert_eq!(snapshot, include_str!("fixtures/petclinic.golden"));
    let remaining = todo.lines().filter(|line| line.starts_with("## ")).count();
    assert!(todo.contains(&format!("Remaining items: {remaining}\n")));
    assert!(snapshot.contains(&format!("Remaining items: {remaining} ")));
    assert!(source.contains("GeneratedQueries::find_by_last_name_starting_with(&self.queries"));
    assert!(todo.contains("PetTypeRepository.java:36"));
    assert!(todo.contains("@Query(\"SELECT ptype FROM PetType ptype ORDER BY ptype.name\")"));
    assert!(todo.contains("@Cacheable(\"vets\")"));
    for name in [
        "application.properties",
        "application-mysql.properties",
        "application-postgres.properties",
    ] {
        assert_eq!(
            fs::read(generated.join("config/resources").join(name)).unwrap(),
            fs::read(scratch.path().join("src/main/resources").join(name)).unwrap()
        );
    }
    support::cargo(&generated, "check");
}
