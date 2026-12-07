//! Runs the hello-config binary under both profiles and compares stdout with the expected files.
//! Also checks the env-var activation (`ULTRAFAST_PROFILES_ACTIVE`), relaxed env binding
//! (`SERVER_PORT`) and the startup error for a missing placeholder.

use std::process::Command;

fn run(args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hello-config"));
    c.args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("ULTRAFAST_PROFILES_ACTIVE")
        .env_remove("SPRING_PROFILES_ACTIVE")
        .env_remove("SERVER_PORT")
        .env_remove("APP_MOTTO");
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().expect("run hello-config")
}

fn stdout(o: &std::process::Output) -> String {
    assert!(o.status.success(), "hello-config failed: {o:?}");
    String::from_utf8(o.stdout.clone()).unwrap()
}

#[test]
fn default_profile_matches_expected() {
    let out = run(&[], &[]);
    assert_eq!(stdout(&out), include_str!("../expected-default.txt"));
}

#[test]
fn dev_profile_matches_expected() {
    let out = run(&["--spring.profiles.active=dev"], &[]);
    assert_eq!(stdout(&out), include_str!("../expected-dev.txt"));
}

#[test]
fn dev_profile_from_environment_variable() {
    let out = run(&[], &[("ULTRAFAST_PROFILES_ACTIVE", "dev")]);
    assert_eq!(stdout(&out), include_str!("../expected-dev.txt"));
}

#[test]
fn environment_variable_overrides_yaml_with_relaxed_name() {
    let out = stdout(&run(&[], &[("SERVER_PORT", "7777")]));
    assert!(out.contains("server.port: 7777"), "{out}");
}

#[test]
fn command_line_overrides_environment_variable() {
    let out = stdout(&run(&["--server.port=6000"], &[("SERVER_PORT", "7777")]));
    assert!(out.contains("server.port: 6000"), "{out}");
}

#[test]
fn unresolvable_placeholder_fails_startup_with_spring_message() {
    let out = run(&["--app.greeting=${does.not.exist}"], &[]);
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("IllegalArgumentException: Could not resolve placeholder 'does.not.exist'"),
        "{err}"
    );
}
