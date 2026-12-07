//! Runs the hello-di binary and compares its stdout with `expected.txt`.

use std::process::Command;

#[test]
fn output_matches_expected() {
    let out = Command::new(env!("CARGO_BIN_EXE_hello-di"))
        .output()
        .expect("run hello-di");
    assert!(out.status.success(), "hello-di failed: {out:?}");
    let expected = include_str!("../expected.txt");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}
