//! End-to-end: a throw-away workspace with a real crate and a fixture ledger.

use std::fs;
use std::path::PathBuf;

use xtask::{compat_command, load_ledgers};

fn fixture(name: &str, ledger: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("crates/ultrafast-fix/src")).unwrap();
    fs::create_dir_all(root.join("crates/ultrafast-fix/tests")).unwrap();
    fs::create_dir_all(root.join("compat/mapping")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/ultrafast-fix/Cargo.toml"),
        "[package]\nname = \"ultrafast-fix\"\nversion = \"0.0.1\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(root.join("crates/ultrafast-fix/src/lib.rs"), "").unwrap();
    fs::write(
        root.join("crates/ultrafast-fix/tests/fix_tests.rs"),
        "#[test]\nfn good() {}\n#[test]\nfn bad() { panic!(\"nope\"); }\n",
    )
    .unwrap();
    fs::write(root.join("compat/totals.json"), "{\"spring-fix\": 7}\n").unwrap();
    fs::write(root.join("compat/mapping/spring-fix.toml"), ledger).unwrap();
    root
}

const GOOD: &str = "\
[[test]]\nspring = \"a.A#good\"\nrust = \"ultrafast-fix::fix_tests::good\"\nstatus = \"ported\"\n\
[[test]]\nspring = \"a.A#refl\"\nstatus = \"not-applicable\"\nreason = \"reflection\"\n";

#[test]
fn compat_runs_real_cargo_and_gates_drift() {
    let root = fixture("compat-good", GOOD);
    assert!(load_ledgers(&root).is_ok());
    // --check before compat.json exists = drift.
    assert!(!compat_command(&root, true).unwrap());
    assert!(compat_command(&root, false).unwrap());
    let json = fs::read_to_string(root.join("compat/compat.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["spring-fix"]["total"], 7);
    assert_eq!(v["spring-fix"]["ported_passing"], 1);
    assert_eq!(v["spring-fix"]["ported_failing"], 0);
    assert_eq!(v["spring-fix"]["not_applicable"], 1);
    assert!(compat_command(&root, true).unwrap());
    // Tamper -> drift gate trips.
    fs::write(root.join("compat/compat.json"), "{}\n").unwrap();
    assert!(!compat_command(&root, true).unwrap());
}

#[test]
fn failing_and_missing_entries_are_reported() {
    let ledger = "\
[[test]]\nspring = \"a.A#bad\"\nrust = \"ultrafast-fix::fix_tests::bad\"\nstatus = \"ported\"\n\
[[test]]\nspring = \"a.A#gone\"\nrust = \"ultrafast-fix::fix_tests::gone\"\nstatus = \"ported\"\n";
    let root = fixture("compat-bad", ledger);
    assert!(!compat_command(&root, false).unwrap());
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("compat/compat.json")).unwrap())
            .unwrap();
    assert_eq!(v["spring-fix"]["ported_failing"], 2);
    assert_eq!(v["spring-fix"]["ported_passing"], 0);
}
