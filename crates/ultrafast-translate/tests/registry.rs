use ultrafast_javac::Frontend;
use ultrafast_translate::{Registry, missing_symbols};

#[test]
fn inventory_linkage_by_erased_symbol_and_report_source() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Sample.java");
    std::fs::write(&source, "class Sample {\n int demo(int n) { return Math.abs(n); }\n long wide(long n) { return Math.abs(n); }\n}").unwrap();
    let program = Frontend::new(17)
        .analyze(temp.path(), &[source], &[])
        .unwrap();
    let registry = Registry::parse(
        r#"
        version = 1
        [[mapping]]
        kind = "type"
        symbol = "java.lang.Math"
        rust = "test::Math"
        [[mapping]]
        kind = "method"
        symbol = "java.lang.Math#abs(int)"
        descriptor = "(I)I"
        rust = "test::abs"
    "#,
    )
    .unwrap();
    let missing = missing_symbols(&program, &registry);
    assert_eq!(missing.len(), 1, "{missing:#?}");
    assert_eq!(missing[0].what, "java.lang.Math#abs(long)");
    assert_eq!(missing[0].descriptor.as_deref(), Some("(J)J"));
    assert_eq!(missing[0].line, 3);
    let report = missing[0].to_string();
    assert!(report.starts_with("UF0001 unsupported java.lang.Math#abs(long) at Sample.java:3\n"));
    assert!(
        report
            .contains("template=unsupported-api.yml&title=UF0001%20java.lang.Math%23abs%28long%29")
    );
}

#[test]
fn rejects_duplicate_and_invalid_entries() {
    let mapping = "[[mapping]]\nkind=\"type\"\nsymbol=\"a.B\"\nrust=\"x::y\"\n";
    assert!(Registry::parse(&format!("version=1\n{mapping}{mapping}")).is_err());
    assert!(Registry::parse(&format!("version=1\n{mapping}feature=\"solo\"")).is_err());
    assert!(Registry::parse(&format!("version=2\n{mapping}")).is_err());
    assert!(
        Registry::parse(
            "version=1\n[[mapping]]\nkind=\"method\"\nsymbol=\"a.B#f()\"\nrust=\"x::y\"\n"
        )
        .is_err()
    );
}
