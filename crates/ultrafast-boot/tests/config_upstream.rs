//! Ports from the Spring Boot 4.2.0 config-data and properties-loader suites.
use ultrafast_boot::{BootEnvironment, Source};
use ultrafast_context::StandardEnvironment;

fn application_properties(contents: &str) -> StandardEnvironment {
    BootEnvironment::new()
        .without_system_environment()
        .embedded("application.properties", contents)
        .build()
        .unwrap()
}

#[test]
fn process_and_apply_adds_imported_source_to_environment() {
    let env = application_properties("spring=boot");
    assert_eq!(env.get_property("spring").unwrap().as_deref(), Some("boot"));
}

#[test]
fn process_and_apply_only_adds_active_contributors() {
    let env = application_properties(
        "spring=boot\n#---\nspring.config.activate.on-profile=missing\nother=value\nNo newline at end of file\n",
    );
    assert_eq!(env.get_property("spring").unwrap().as_deref(), Some("boot"));
    assert_eq!(env.get_property("other").unwrap(), None);
}

#[test]
fn process_and_apply_sets_default_profiles() {
    let env = application_properties("spring.profiles.default=one,two,three");
    assert_eq!(env.get_default_profiles().unwrap(), ["one", "two", "three"]);
}

#[test]
fn process_and_apply_sets_active_profiles() {
    let env = application_properties("spring.profiles.active=one,two,three");
    assert_eq!(env.get_active_profiles().unwrap(), ["one", "two", "three"]);
}

#[test]
fn load_properties() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [("spring.config.location", "classpath:test.properties")],
        )
        .embedded("test.properties", "test=properties")
        .build()
        .unwrap();
    assert_eq!(
        env.get_property("test").unwrap().as_deref(),
        Some("properties")
    );
}

#[test]
fn load_with_empty_values() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [("spring.config.location", "classpath:test.properties")],
        )
        .embedded("test.properties", "one=1\nnone\nzero=\ntwo=2\n")
        .build()
        .unwrap();
    for (key, expected) in [("one", "1"), ("none", ""), ("zero", ""), ("two", "2")] {
        assert_eq!(env.get_property(key).unwrap().as_deref(), Some(expected));
    }
}

#[test]
fn resolve_if_placeholder_present_resolves_property() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(Source::Defaults, [("FOO", "hello world")])
        .build()
        .unwrap();
    assert_eq!(env.resolve_placeholders("${FOO}").unwrap(), "hello world");
}

#[test]
fn resolve_if_placeholder_absent_uses_default() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .build()
        .unwrap();
    assert_eq!(env.resolve_placeholders("${FOO:bar}").unwrap(), "bar");
}

#[test]
fn resolve_if_placeholder_absent_and_no_default_uses_placeholder() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .build()
        .unwrap();
    assert_eq!(env.resolve_placeholders("${FOO}").unwrap(), "${FOO}");
}
