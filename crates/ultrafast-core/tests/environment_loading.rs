//! `application.yml` / `.properties` loading, profile-specific files, relaxed env binding and
//! typed binding. These are Spring Boot behaviours (no spring-framework test to port), so they
//! are not in the compat ledger.

use serde::Deserialize;
use ultrafast_core::env::{parse_properties, parse_yaml};
use ultrafast_core::{MapPropertySource, StandardEnvironment};

const BASE: &str = "
app:
  name: demo
  greeting: Hello ${app.name}
  ports: [8080, 8081]
  max-size: 10
  mode: FAST
server:
  port: 8080
";

const DEV: &str = "
app:
  greeting: Hi from dev
server:
  port: 9090
";

#[test]
fn yaml_is_flattened_to_dotted_keys() {
    let p = parse_yaml(BASE).unwrap();
    let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
    assert_eq!(get("app.name"), Some("demo"));
    assert_eq!(get("app.ports[1]"), Some("8081"));
    assert_eq!(get("server.port"), Some("8080"));
}

#[test]
fn properties_syntax() {
    let p = parse_properties("# c\na=1\nb : two\nc three\nd=multi\\\n  line\ne=\\u0041\\tz\n");
    assert_eq!(
        p,
        [
            ("a".to_string(), "1".to_string()),
            ("b".into(), "two".into()),
            ("c".into(), "three".into()),
            ("d".into(), "multiline".into()),
            ("e".into(), "A\tz".into()),
        ]
    );
}

fn env(args: &[&str]) -> StandardEnvironment {
    StandardEnvironment::builder()
        .ignore_system_environment()
        .args(args.iter().copied())
        .embedded_config("application.yml", BASE)
        .embedded_config("application-dev.yml", DEV)
        .default_property("app.fallback", "from-defaults")
        .build()
        .unwrap()
}

#[test]
fn default_profile_uses_base_file() {
    let e = env(&[]);
    assert_eq!(e.get_active_profiles().unwrap(), Vec::<String>::new());
    assert_eq!(e.get_property_as::<u16>("server.port").unwrap(), Some(8080));
    assert_eq!(
        e.get_property("app.greeting").unwrap().as_deref(),
        Some("Hello demo")
    );
    assert_eq!(
        e.get_property("app.fallback").unwrap().as_deref(),
        Some("from-defaults")
    );
}

#[test]
fn profile_file_overrides_base_and_args_override_everything() {
    let e = env(&["--spring.profiles.active=dev"]);
    assert_eq!(e.get_active_profiles().unwrap(), ["dev"]);
    assert_eq!(e.get_property_as::<u16>("server.port").unwrap(), Some(9090));
    assert_eq!(e.get_property("app.name").unwrap().as_deref(), Some("demo"));
    let e = env(&["--ultrafast.profiles.active=dev", "--server.port=7000"]);
    assert_eq!(e.get_property_as::<u16>("server.port").unwrap(), Some(7000));
    assert_eq!(
        e.get_property("app.greeting").unwrap().as_deref(),
        Some("Hi from dev")
    );
}

#[test]
fn environment_variables_use_relaxed_names() {
    let e = StandardEnvironment::empty();
    e.property_sources().add_first(
        ultrafast_core::env::SystemEnvironmentPropertySource::with_map(
            "systemEnvironment",
            [("SERVER_PORT".to_string(), "1234".to_string())].into(),
        ),
    );
    assert_eq!(e.get_property_as::<u16>("server.port").unwrap(), Some(1234));
}

#[derive(Debug, Deserialize, PartialEq)]
enum Mode {
    Fast,
    Slow,
}

#[derive(Debug, Deserialize, PartialEq)]
struct AppProps {
    name: String,
    max_size: u32,
    ports: Vec<u16>,
    mode: Mode,
    #[serde(default)]
    missing: Option<String>,
}

#[test]
fn bind_configuration_properties() {
    let e = env(&[]);
    let p: AppProps = e.bind("app").unwrap();
    assert_eq!(
        p,
        AppProps {
            name: "demo".into(),
            max_size: 10,
            ports: vec![8080, 8081],
            mode: Mode::Fast,
            missing: None,
        }
    );
}

#[test]
fn bind_comma_separated_list_and_reports_errors() {
    #[derive(Debug, Deserialize)]
    struct L {
        #[allow(dead_code)]
        hosts: Vec<String>,
        #[allow(dead_code)]
        size: u8,
    }
    let e = StandardEnvironment::empty();
    e.property_sources().add_first(
        MapPropertySource::new("m")
            .with_property("x.hosts", "a, b")
            .with_property("x.size", "300"),
    );
    let err = e.bind::<L>("x").unwrap_err().to_string();
    assert!(
        err.starts_with("BindException: Failed to bind properties under 'x'"),
        "{err}"
    );
    e.property_sources()
        .add_first(MapPropertySource::new("n").with_property("x.size", "3"));
    let l: L = e.bind("x").unwrap();
    assert_eq!(l.hosts, ["a", "b"]);
}

#[test]
fn missing_placeholder_names_illegal_argument_exception() {
    let e = env(&[]);
    let err = e
        .resolve_required_placeholders("${does.not.exist}")
        .unwrap_err()
        .to_string();
    assert_eq!(
        err,
        "IllegalArgumentException: Could not resolve placeholder 'does.not.exist' in value \"${does.not.exist}\""
    );
}
