use std::fs;
use ultrafast_boot::{BootEnvironment, Source};

#[test]
fn process_and_apply_sets_active_profiles_and_profile_groups() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .embedded(
            "application.properties",
            "spring.profiles.active=one,two,three\nspring.profiles.group.one=four,five\n",
        )
        .build()
        .unwrap();
    assert_eq!(
        env.get_active_profiles().unwrap(),
        ["one", "four", "five", "two", "three"]
    );
}

#[test]
fn external_file_overrides_packaged_profile_config() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("application.properties"),
        "example.value=external\n",
    )
    .unwrap();
    let env = BootEnvironment::new()
        .without_system_environment()
        .embedded(
            "application.properties",
            "spring.profiles.active=test\nexample.value=base\n",
        )
        .embedded(
            "application-test.properties",
            "example.value=packaged-profile\n",
        )
        .external(dir.path())
        .build()
        .unwrap();
    assert_eq!(
        env.get_required_property("example.value").unwrap(),
        "external"
    );
}

#[test]
fn imports_override_declaring_document_and_relative_imports_are_resolved() {
    let env = BootEnvironment::new().without_system_environment()
        .embedded("application.properties", "app.name=base\nspring.config.import=optional:missing.properties,sub/extra.yml")
        .embedded("sub/extra.yml", "spring.config.import: other.properties\napp.name: yaml\n---\nspring.config.activate.on-profile: development\napp.name: dev")
        .embedded("sub/other.properties", "app.name=imported")
        .build().unwrap();
    assert_eq!(env.get_required_property("app.name").unwrap(), "imported");
}

#[test]
fn json_null_does_not_override_lower_sources() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [("example.mode", "default"), ("example.name", "fallback")],
        )
        .source(
            Source::SystemProperties,
            [(
                "spring.application.json",
                r#"{"example":{"mode":"json","name":null}}"#,
            )],
        )
        .build()
        .unwrap();
    assert_eq!(env.get_required_property("example.mode").unwrap(), "json");
    assert_eq!(
        env.get_required_property("example.name").unwrap(),
        "fallback"
    );
}
