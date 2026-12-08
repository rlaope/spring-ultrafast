use std::{
    env,
    path::Path,
    process::{Command, Output},
};

pub const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "status: {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn cargo(project: &Path, subcommand: &str) {
    let workspace = Path::new(WORKSPACE).canonicalize().unwrap();
    let target = env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| workspace.join("target"), |path| workspace.join(path));
    // Cargo releases its workspace build lock before running an integration-test executable.
    let output = Command::new(env!("CARGO"))
        .args([subcommand, "--jobs", "3"])
        .current_dir(project)
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_PROFILE_TEST_DEBUG", "0")
        .output()
        .unwrap();
    assert_success(&output);
}

pub fn migrate(input: &Path, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ultrafast"))
        .arg("migrate")
        .arg(input)
        .arg("--out")
        .arg(output)
        .arg("--ultrafast-path")
        .arg(Path::new(WORKSPACE).join("crates/ultrafast"))
        .output()
        .unwrap()
}
