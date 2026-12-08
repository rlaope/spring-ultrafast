use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use clap::Parser;

// Exercise the same Args and generator before the top-level binary dispatch is wired.
#[path = "../src/new/mod.rs"]
mod starter;

#[derive(Debug, Parser)]
struct NewCommand {
    #[command(flatten)]
    args: starter::Args,
}

fn generate(directory: &Path, arguments: &[&str]) -> Result<String, starter::Error> {
    let command =
        NewCommand::try_parse_from(["new"].into_iter().chain(arguments.iter().copied())).unwrap();
    starter::run(command.args, directory)
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn assert_success(output: &Output) -> &str {
    assert!(
        output.status.success(),
        "{}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    std::str::from_utf8(&output.stdout).unwrap()
}

fn test_generated_app(project: &Path) {
    let output = Command::new(env!("CARGO"))
        .arg("test")
        .current_dir(project)
        .env("CARGO_TARGET_DIR", workspace().join("target"))
        .env("CARGO_BUILD_JOBS", "3")
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_PROFILE_TEST_DEBUG", "0")
        .output()
        .unwrap();
    let stdout = assert_success(&output);
    assert!(
        stdout.contains("tests::hello_route_uses_application_config"),
        "{stdout}"
    );
    assert!(stdout.contains("1 passed; 0 failed; 0 ignored"), "{stdout}");
    println!("cargo test in {}:\n{stdout}", project.display());
}

#[test]
fn local_starter_tests_in_its_own_workspace_with_selected_features() {
    let temp = tempfile::tempdir().unwrap();
    let outer_manifest = temp.path().join("Cargo.toml");
    fs::write(&outer_manifest, "[workspace]\nresolver = \"3\"\n").unwrap();
    let facade = workspace().join("crates/ultrafast");
    generate(
        temp.path(),
        &[
            "local-hello",
            "--deps",
            "web,jdbc,tx,web",
            "--ultrafast-path",
            facade.to_str().unwrap(),
        ],
    )
    .unwrap();

    let project = temp.path().join("local-hello");
    let manifest = fs::read_to_string(project.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("name = \"local-hello\""), "{manifest}");
    assert!(
        manifest.contains(r#"features = ["context", "jdbc", "tx", "web", "webmvc"]"#),
        "{manifest}"
    );
    assert!(
        manifest.contains("path = ") && !manifest.contains("git = "),
        "{manifest}"
    );
    test_generated_app(&project);
    assert!(project.join("Cargo.lock").is_file());
    assert!(!temp.path().join("Cargo.lock").exists());
}

#[test]
fn portable_starter_tests_against_the_published_facade() {
    let temp = tempfile::tempdir().unwrap();
    generate(temp.path(), &["portable-hello"]).unwrap();
    let project = temp.path().join("portable-hello");
    let manifest = fs::read_to_string(project.join("Cargo.toml")).unwrap();
    assert!(manifest.contains(r#"rust-version = "1.88""#), "{manifest}");
    assert!(
        manifest.contains(r#"features = ["context", "webmvc"]"#),
        "{manifest}"
    );
    assert!(!manifest.contains("path = "), "{manifest}");
    test_generated_app(&project);
    let lockfile = fs::read_to_string(project.join("Cargo.lock")).unwrap();
    assert!(lockfile.contains(concat!(
        "name = \"ultrafast\"\nversion = \"0.0.1\"\n",
        "source = \"git+https://github.com/rlaope/spring-ultrafast.git",
        "?rev=f9699aa8d0ecef28df8bd94d6a453d042be84d8f#f9699aa8d0ecef28df8bd94d6a453d042be84d8f\""
    )));
}

#[test]
fn rejects_invalid_project_names() {
    for name in [
        "../escape",
        "two/parts",
        "a\\b",
        ".hidden",
        "0digits",
        "Bad",
        "    ",
        "fn",
        "ultrafast",
        "lpt1",
        "a\"b",
    ] {
        let error = NewCommand::try_parse_from(["new", name]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::ValueValidation,
            "{name:?}: {error}"
        );
    }
}

#[test]
fn rejects_invalid_facade_features() {
    for deps in ["jdbc,not-a-feature", "web,,tx", "web,", ""] {
        let error = NewCommand::try_parse_from(["new", "sample", "--deps", deps]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::InvalidValue,
            "{deps:?}: {error}"
        );
    }
}

#[test]
fn rejects_a_local_override_without_a_manifest_before_creating_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let error = generate(temp.path(), &["sample", "--ultrafast-path", "."]).unwrap_err();
    assert!(matches!(error, starter::Error::MissingFacadeManifest(_)));
    assert!(!temp.path().join("sample").exists());
}

#[test]
fn refuses_existing_empty_and_nonempty_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("sample");
    fs::create_dir(&project).unwrap();
    let error = generate(temp.path(), &["sample"]).unwrap_err();
    assert!(matches!(error, starter::Error::DestinationExists(_)));
    assert!(project.read_dir().unwrap().next().is_none());

    let sentinel = project.join("Cargo.toml");
    fs::write(&sentinel, "keep me").unwrap();
    let error = generate(temp.path(), &["sample"]).unwrap_err();
    assert!(matches!(error, starter::Error::DestinationExists(_)));
    assert_eq!(fs::read_to_string(sentinel).unwrap(), "keep me");
    assert_eq!(project.read_dir().unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn refuses_a_destination_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("target");
    let symlink = temp.path().join("sample");
    std::os::unix::fs::symlink(&target, &symlink).unwrap();
    let error = generate(temp.path(), &["sample"]).unwrap_err();
    assert!(matches!(error, starter::Error::DestinationExists(_)));
    assert_eq!(fs::read_link(symlink).unwrap(), target);
    assert!(!target.exists());
}

#[test]
fn public_cli_generates_and_tests_a_project() {
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ultrafast"))
        .args([
            "new",
            "hello-app",
            "--deps",
            "web,jdbc,tx",
            "--ultrafast-path",
        ])
        .arg(workspace().join("crates/ultrafast"))
        .current_dir(temp.path())
        .output()
        .unwrap();
    let stdout = assert_success(&output);
    assert!(stdout.contains("hello-app"), "{stdout}");
    test_generated_app(&temp.path().join("hello-app"));
}
