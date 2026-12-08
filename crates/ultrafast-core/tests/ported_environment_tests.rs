//! Ported from `org.springframework.core.env` tests: `StandardEnvironmentTests` (the
//! `AcceptsProfilesTests` nested class and `propertySourceTypes`), `CustomEnvironmentTests`,
//! `PropertySourcesPropertyResolverTests` (remaining cases) and `PropertySourceTests`.
//!
//! Spring's deprecated `acceptsProfiles(String...)` is `matches_profiles` here (same expression
//! semantics); `Profiles.of(..)` + `accepts_profiles` is the non-deprecated form.
#![allow(non_snake_case)]

use ultrafast_core::env::{
    ACTIVE_PROFILES_PROPERTY_NAME, RESERVED_DEFAULT_PROFILE_NAME,
    SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME,
};
use ultrafast_core::{MapPropertySource, MutablePropertySources, StandardEnvironment};

fn env() -> StandardEnvironment {
    StandardEnvironment::new()
}

// ------------------------------------------------- StandardEnvironmentTests

#[test]
fn standard_environment_tests__property_source_types() {
    let env = env();
    let sources = env.property_sources();
    let ps = sources
        .get(SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME)
        .unwrap();
    assert_eq!(ps.name(), SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME);
    assert!(format!("{:?}", ps).contains(SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME));
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__with_empty_argument_list() {
    let none: [&str; 0] = [];
    assert!(env().matches_profiles(&none).is_err());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__with_empty_argument() {
    assert!(env().matches_profiles(&[""]).is_err());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__active_profile_set_programmatically() {
    let env = env();
    assert!(!env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p1"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p2"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p1", "p2"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__active_profile_set_via_property() {
    let env = StandardEnvironment::empty();
    assert!(!env.matches_profiles(&["p1"]).unwrap());
    env.property_sources().add_first(
        MapPropertySource::new("mockProperties").with_property(ACTIVE_PROFILES_PROPERTY_NAME, "p1"),
    );
    assert!(env.matches_profiles(&["p1"]).unwrap());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__default_profile() {
    let env = env();
    assert!(!env.matches_profiles(&["pd"]).unwrap());
    env.set_default_profiles(&["pd"]).unwrap();
    assert!(env.matches_profiles(&["pd"]).unwrap());
    env.set_active_profiles(&["p1"]).unwrap();
    assert!(!env.matches_profiles(&["pd"]).unwrap());
    assert!(env.matches_profiles(&["p1"]).unwrap());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__with_not_operator() {
    let env = env();
    assert!(!env.matches_profiles(&["p1"]).unwrap());
    assert!(env.matches_profiles(&["!p1"]).unwrap());
    env.add_active_profile("p1").unwrap();
    assert!(env.matches_profiles(&["p1"]).unwrap());
    assert!(!env.matches_profiles(&["!p1"]).unwrap());
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__with_invalid_not_operator() {
    assert!(env().matches_profiles(&["p1", "!"]).is_err());
}

// ------------------------------------------------- CustomEnvironmentTests

#[test]
fn custom_environment_tests__control() {
    let env = StandardEnvironment::empty();
    assert!(
        env.matches_profiles(&[RESERVED_DEFAULT_PROFILE_NAME])
            .unwrap()
    );
}

#[test]
fn custom_environment_tests__with_no_reserved_default_profile() {
    // Spring overrides getReservedDefaultProfiles(); here the default profiles are cleared.
    let env = StandardEnvironment::empty();
    let none: [&str; 0] = [];
    env.set_default_profiles(&none).unwrap();
    assert!(
        !env.matches_profiles(&[RESERVED_DEFAULT_PROFILE_NAME])
            .unwrap()
    );
}

#[test]
fn custom_environment_tests__with_single_custom_reserved_default_profile() {
    let env = StandardEnvironment::empty();
    env.set_default_profiles(&["rd1"]).unwrap();
    assert!(
        !env.matches_profiles(&[RESERVED_DEFAULT_PROFILE_NAME])
            .unwrap()
    );
    assert!(env.matches_profiles(&["rd1"]).unwrap());
}

#[test]
fn custom_environment_tests__with_multi_custom_reserved_default_profile() {
    let env = StandardEnvironment::empty();
    env.set_default_profiles(&["rd1", "rd2"]).unwrap();
    assert!(
        !env.matches_profiles(&[RESERVED_DEFAULT_PROFILE_NAME])
            .unwrap()
    );
    assert!(env.matches_profiles(&["rd1 | rd2"]).unwrap());

    env.set_default_profiles(&["d1"]).unwrap();
    assert!(!env.matches_profiles(&["rd1 | rd2"]).unwrap());
    assert!(env.matches_profiles(&["d1"]).unwrap());

    env.set_active_profiles(&["a1", "a2"]).unwrap();
    assert!(!env.matches_profiles(&["d1"]).unwrap());
    assert!(env.matches_profiles(&["a1 | a2"]).unwrap());

    let none: [&str; 0] = [];
    env.set_active_profiles(&none).unwrap();
    assert!(env.matches_profiles(&["d1"]).unwrap());
    assert!(!env.matches_profiles(&["a1 | a2"]).unwrap());

    env.set_default_profiles(&none).unwrap();
    assert!(
        !env.matches_profiles(&[RESERVED_DEFAULT_PROFILE_NAME])
            .unwrap()
    );
    assert!(!env.matches_profiles(&["rd1 | rd2"]).unwrap());
    assert!(!env.matches_profiles(&["d1"]).unwrap());
    assert!(!env.matches_profiles(&["a1 | a2"]).unwrap());
}

// ------------------------------------------------- PropertySourceTests

#[test]
fn property_source_tests__collections_operations() {
    let ps1 = MapPropertySource::new("ps1").with_property("a", "b");
    let sources = MutablePropertySources::new();
    sources.add_last(ps1.clone());
    assert!(sources.contains("ps1"));
    let ps1_replacement = MapPropertySource::new("ps1").with_property("c", "d");
    // Unlike Spring's plain list, MutablePropertySources keeps names unique.
    sources.add_last(ps1_replacement);
    assert_eq!(sources.len(), 1);
    assert_eq!(
        sources.get("ps1").unwrap().get_property("c").as_deref(),
        Some("d")
    );
    assert!(sources.remove("ps1").is_some());
    assert!(sources.is_empty());
    assert!(sources.remove("ps1").is_none());
    let ps2 = MapPropertySource::new("ps2").with_property("c", "d");
    sources.add_last(ps1);
    sources.add_last(ps2);
    assert_eq!(sources.precedence_of("ps1"), Some(0));
    assert_eq!(sources.precedence_of("ps2"), Some(1));
}
