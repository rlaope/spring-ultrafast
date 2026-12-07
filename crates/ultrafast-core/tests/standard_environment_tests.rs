//! Ported from `org.springframework.core.env` tests: `StandardEnvironmentTests`,
//! `PropertySourcesPropertyResolverTests`, `MutablePropertySourcesTests`,
//! `SimpleCommandLineArgsParserTests`, `SimpleCommandLinePropertySourceTests`,
//! `SystemEnvironmentPropertySourceTests`.
//!
//! Rust has no JVM system properties: where Spring calls `System.setProperty`, these tests add a
//! first-precedence `MapPropertySource` instead (same lookup semantics).
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_core::env::{
    ACTIVE_PROFILES_PROPERTY_NAME, CommandLineArgs, DEFAULT_PROFILES_PROPERTY_NAME,
    RESERVED_DEFAULT_PROFILE_NAME, SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME,
    SimpleCommandLinePropertySource, SystemEnvironmentPropertySource,
};
use ultrafast_core::{
    EnvError, MapPropertySource, MutablePropertySources, Profiles, PropertySource,
    StandardEnvironment,
};

fn mock(name: &str) -> MapPropertySource {
    MapPropertySource::new(name)
}

fn sys_props(env: &StandardEnvironment, k: &str, v: &str) {
    env.property_sources()
        .add_first(mock("systemProperties").with_property(k, v));
}

// ------------------------------------------------------------------ StandardEnvironmentTests

#[test]
fn standard_environment_tests__merge() {
    let child = StandardEnvironment::new();
    child.set_active_profiles(&["c1", "c2"]).unwrap();
    child.property_sources().add_last(
        mock("childMock")
            .with_property("childKey", "childVal")
            .with_property("bothKey", "childBothVal"),
    );
    let parent = StandardEnvironment::new();
    parent.set_active_profiles(&["p1", "p2"]).unwrap();
    parent.property_sources().add_last(
        mock("parentMock")
            .with_property("parentKey", "parentVal")
            .with_property("bothKey", "parentBothVal"),
    );
    let g = |e: &StandardEnvironment, k: &str| e.get_property(k).unwrap();
    assert_eq!(g(&child, "childKey").as_deref(), Some("childVal"));
    assert_eq!(g(&child, "parentKey"), None);
    assert_eq!(g(&child, "bothKey").as_deref(), Some("childBothVal"));
    assert_eq!(g(&parent, "childKey"), None);
    assert_eq!(g(&parent, "parentKey").as_deref(), Some("parentVal"));

    child.merge(&parent).unwrap();
    assert_eq!(g(&child, "childKey").as_deref(), Some("childVal"));
    assert_eq!(g(&child, "parentKey").as_deref(), Some("parentVal"));
    assert_eq!(g(&child, "bothKey").as_deref(), Some("childBothVal"));
    assert_eq!(g(&parent, "childKey"), None);
    assert_eq!(g(&parent, "bothKey").as_deref(), Some("parentBothVal"));
    assert_eq!(
        child.get_active_profiles().unwrap(),
        ["c1", "c2", "p1", "p2"]
    );
    assert_eq!(parent.get_active_profiles().unwrap(), ["p1", "p2"]);
}

#[test]
fn standard_environment_tests__property_source_order() {
    let env = StandardEnvironment::new();
    let sources = env.property_sources();
    assert_eq!(
        sources.precedence_of(SYSTEM_ENVIRONMENT_PROPERTY_SOURCE_NAME),
        Some(0)
    );
    assert_eq!(sources.len(), 1);
}

#[test]
fn standard_environment_tests__active_profiles_is_empty_by_default() {
    assert!(
        StandardEnvironment::empty()
            .get_active_profiles()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn standard_environment_tests__default_profiles_contains_default_profile_by_default() {
    assert_eq!(
        StandardEnvironment::empty().get_default_profiles().unwrap(),
        ["default"]
    );
}

#[test]
fn standard_environment_tests__set_active_profiles() {
    let env = StandardEnvironment::empty();
    env.set_active_profiles(&["local", "embedded"]).unwrap();
    assert_eq!(env.get_active_profiles().unwrap(), ["local", "embedded"]);
}

#[test]
fn standard_environment_tests__set_active_profiles_with_empty_profile() {
    assert!(
        StandardEnvironment::empty()
            .set_active_profiles(&[""])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__set_active_profiles_with_not_operator() {
    assert!(
        StandardEnvironment::empty()
            .set_active_profiles(&["p1", "!p2"])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__set_default_profiles_with_empty_profile() {
    assert!(
        StandardEnvironment::empty()
            .set_default_profiles(&[""])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__set_default_profiles_with_not_operator() {
    assert!(
        StandardEnvironment::empty()
            .set_default_profiles(&["d1", "!d2"])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__add_active_profile() {
    let env = StandardEnvironment::empty();
    assert!(env.get_active_profiles().unwrap().is_empty());
    env.set_active_profiles(&["local", "embedded"]).unwrap();
    env.add_active_profile("p1").unwrap();
    assert_eq!(
        env.get_active_profiles().unwrap(),
        ["local", "embedded", "p1"]
    );
    env.add_active_profile("p2").unwrap();
    env.add_active_profile("p3").unwrap();
    assert_eq!(
        env.get_active_profiles().unwrap(),
        ["local", "embedded", "p1", "p2", "p3"]
    );
}

#[test]
fn standard_environment_tests__add_active_profile_when_active_profiles_property_is_already_set() {
    let env = StandardEnvironment::empty();
    assert_eq!(
        env.get_property(ACTIVE_PROFILES_PROPERTY_NAME).unwrap(),
        None
    );
    env.property_sources()
        .add_first(mock("m").with_property(ACTIVE_PROFILES_PROPERTY_NAME, "p1"));
    assert_eq!(
        env.get_property(ACTIVE_PROFILES_PROPERTY_NAME)
            .unwrap()
            .as_deref(),
        Some("p1")
    );
    env.add_active_profile("p2").unwrap();
    assert_eq!(env.get_active_profiles().unwrap(), ["p1", "p2"]);
}

#[test]
fn standard_environment_tests__reserved_default_profile() {
    let env = StandardEnvironment::empty();
    assert_eq!(
        env.get_default_profiles().unwrap(),
        [RESERVED_DEFAULT_PROFILE_NAME]
    );
    sys_props(&env, DEFAULT_PROFILES_PROPERTY_NAME, "d0");
    assert_eq!(env.get_default_profiles().unwrap(), ["d0"]);
    env.set_default_profiles(&["d1", "d2"]).unwrap();
    assert_eq!(env.get_default_profiles().unwrap(), ["d1", "d2"]);
}

#[test]
fn standard_environment_tests__default_profile_with_circular_placeholder() {
    let env = StandardEnvironment::empty();
    sys_props(
        &env,
        DEFAULT_PROFILES_PROPERTY_NAME,
        "${spring.profiles.default}",
    );
    let err = env.get_default_profiles().unwrap_err();
    assert!(
        err.to_string()
            .contains("Circular placeholder reference 'spring.profiles.default'"),
        "{err}"
    );
}

#[test]
fn standard_environment_tests__get_default_profiles() {
    let env = StandardEnvironment::empty();
    assert_eq!(
        env.get_default_profiles().unwrap(),
        [RESERVED_DEFAULT_PROFILE_NAME]
    );
    env.property_sources()
        .add_first(mock("m").with_property(DEFAULT_PROFILES_PROPERTY_NAME, "pd1"));
    assert_eq!(env.get_default_profiles().unwrap(), ["pd1"]);
}

#[test]
fn standard_environment_tests__set_default_profiles() {
    let env = StandardEnvironment::empty();
    env.set_default_profiles::<&str>(&[]).unwrap();
    assert!(env.get_default_profiles().unwrap().is_empty());
    env.set_default_profiles(&["pd1"]).unwrap();
    assert_eq!(env.get_default_profiles().unwrap(), ["pd1"]);
    env.set_default_profiles(&["pd2", "pd3"]).unwrap();
    assert_eq!(env.get_default_profiles().unwrap(), ["pd2", "pd3"]);
}

#[test]
fn standard_environment_tests__environment_subclass_with_custom_profile_validation() {
    let env = StandardEnvironment::empty();
    env.set_profile_validator(|p| {
        if p.contains('-') {
            Err(format!(
                "Invalid profile [{p}]: must not contain dash character"
            ))
        } else {
            Ok(())
        }
    });
    env.add_active_profile("validProfile").unwrap();
    let err = env.add_active_profile("invalid-profile").unwrap_err();
    assert_eq!(
        err.to_string(),
        "IllegalArgumentException: Invalid profile [invalid-profile]: must not contain dash character"
    );
}

#[test]
fn standard_environment_tests__get_active_profiles__system_properties_empty() {
    let env = StandardEnvironment::empty();
    assert!(env.get_active_profiles().unwrap().is_empty());
    sys_props(&env, ACTIVE_PROFILES_PROPERTY_NAME, "");
    assert!(env.get_active_profiles().unwrap().is_empty());
}

#[test]
fn standard_environment_tests__get_active_profiles__from_system_properties() {
    let env = StandardEnvironment::empty();
    sys_props(&env, ACTIVE_PROFILES_PROPERTY_NAME, "foo");
    assert_eq!(env.get_active_profiles().unwrap(), ["foo"]);
}

#[test]
fn standard_environment_tests__get_active_profiles__from_system_properties_with_multiple_profiles()
{
    let env = StandardEnvironment::empty();
    sys_props(&env, ACTIVE_PROFILES_PROPERTY_NAME, "foo,bar");
    assert_eq!(env.get_active_profiles().unwrap(), ["foo", "bar"]);
}

#[test]
fn standard_environment_tests__get_active_profiles__from_system_properties_with_multiple_profiles_with_whitespace()
 {
    let env = StandardEnvironment::empty();
    sys_props(&env, ACTIVE_PROFILES_PROPERTY_NAME, " bar , baz ");
    assert_eq!(env.get_active_profiles().unwrap(), ["bar", "baz"]);
}

#[test]
fn standard_environment_tests__accepts_profiles_tests__with_profile_expression() {
    let env = StandardEnvironment::empty();
    let p = Profiles::of(&["p1 & p2"]).unwrap();
    assert!(!env.accepts_profiles(&p).unwrap());
    env.add_active_profile("p1").unwrap();
    assert!(!env.accepts_profiles(&p).unwrap());
    env.add_active_profile("p2").unwrap();
    assert!(env.accepts_profiles(&p).unwrap());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_empty_argument_list() {
    assert!(
        StandardEnvironment::empty()
            .matches_profiles::<&str>(&[])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_empty_argument() {
    let env = StandardEnvironment::empty();
    assert!(env.matches_profiles(&[""]).is_err());
    assert!(env.matches_profiles(&["p1", ""]).is_err());
    assert!(env.matches_profiles(&["p1", "      "]).is_err());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_invalid_not_operator() {
    assert!(
        StandardEnvironment::empty()
            .matches_profiles(&["p1", "!"])
            .is_err()
    );
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_invalid_compound_expression_grouping() {
    let env = StandardEnvironment::empty();
    assert!(env.matches_profiles(&["p1 | p2 & p3"]).is_err());
    assert!(env.matches_profiles(&["p1 & p2 | p3"]).is_err());
    assert!(env.matches_profiles(&["p1 & (p2 | p3) | p4"]).is_err());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__active_profile_set_programmatically() {
    let env = StandardEnvironment::empty();
    assert!(!env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p1"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p2"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
    env.set_active_profiles(&["p1", "p2"]).unwrap();
    assert!(env.matches_profiles(&["p1", "p2"]).unwrap());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__active_profile_set_via_property() {
    let env = StandardEnvironment::empty();
    assert!(!env.matches_profiles(&["p1"]).unwrap());
    env.property_sources()
        .add_first(mock("m").with_property(ACTIVE_PROFILES_PROPERTY_NAME, "p1"));
    assert!(env.matches_profiles(&["p1"]).unwrap());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__default_profile() {
    let env = StandardEnvironment::empty();
    assert!(!env.matches_profiles(&["pd"]).unwrap());
    env.set_default_profiles(&["pd"]).unwrap();
    assert!(env.matches_profiles(&["pd"]).unwrap());
    env.set_active_profiles(&["p1"]).unwrap();
    assert!(!env.matches_profiles(&["pd"]).unwrap());
    assert!(env.matches_profiles(&["p1"]).unwrap());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_not_operator() {
    let env = StandardEnvironment::empty();
    assert!(!env.matches_profiles(&["p1"]).unwrap());
    assert!(env.matches_profiles(&["!p1"]).unwrap());
    env.add_active_profile("p1").unwrap();
    assert!(env.matches_profiles(&["p1"]).unwrap());
    assert!(!env.matches_profiles(&["!p1"]).unwrap());
}

#[test]
fn standard_environment_tests__matches_profiles_tests__with_profile_expressions() {
    let env = StandardEnvironment::empty();
    let m = |e: &[&str]| env.matches_profiles(e).unwrap();
    assert!(!m(&["p1 & p2"]));
    env.add_active_profile("p1").unwrap();
    assert!(m(&["p1 | p2"]));
    assert!(!m(&["p1 & p2"]));
    env.add_active_profile("p2").unwrap();
    assert!(m(&["p1 & p2"]));
    assert!(m(&["p1 | p2"]));
    assert!(m(&["foo | p1", "p2"]));
    assert!(m(&["foo | p2", "p1"]));
    assert!(m(&["foo | (p2 & p1)"]));
    assert!(m(&["p2 & (foo | p1)"]));
    assert!(m(&["foo", "(p2 & p1)"]));
}

// ------------------------------------------------------ PropertySourcesPropertyResolverTests

/// Spring's fixture: an environment whose first source is a mutable `testProperties` map.
fn resolver() -> (StandardEnvironment, MapPropertySource) {
    let env = StandardEnvironment::empty();
    let test = mock("testProperties");
    env.property_sources().add_first(test.clone());
    (env, test)
}

#[test]
fn property_sources_property_resolver_tests__contains_property() {
    let (env, test) = resolver();
    assert!(!env.contains_property("foo"));
    test.set("foo", "bar");
    assert!(env.contains_property("foo"));
}

#[test]
fn property_sources_property_resolver_tests__get_property() {
    let (env, test) = resolver();
    assert_eq!(env.get_property("foo").unwrap(), None);
    test.set("foo", "bar");
    assert_eq!(env.get_property("foo").unwrap().as_deref(), Some("bar"));
}

#[test]
fn property_sources_property_resolver_tests__get_property_with_default_value() {
    let (env, test) = resolver();
    assert_eq!(
        env.get_property_or("foo", "myDefault").unwrap(),
        "myDefault"
    );
    test.set("foo", "bar");
    assert_eq!(env.get_property("foo").unwrap().as_deref(), Some("bar"));
}

#[test]
fn property_sources_property_resolver_tests__get_property_property_source_search_order_is_fifo() {
    let (env, _) = resolver();
    let ps = env.property_sources();
    ps.add_first(mock("ps1").with_property("pName", "ps1Value"));
    assert_eq!(
        env.get_property("pName").unwrap().as_deref(),
        Some("ps1Value")
    );
    ps.add_first(mock("ps2").with_property("pName", "ps2Value"));
    assert_eq!(
        env.get_property("pName").unwrap().as_deref(),
        Some("ps2Value")
    );
    ps.add_first(mock("ps3").with_property("pName", "ps3Value"));
    assert_eq!(
        env.get_property("pName").unwrap().as_deref(),
        Some("ps3Value")
    );
}

#[test]
fn property_sources_property_resolver_tests__get_property_with_target_type_and_default_value() {
    let (env, test) = resolver();
    assert_eq!(env.get_property_as_or::<i32>("foo", 42).unwrap(), 42);
    test.set("foo", "13");
    assert_eq!(env.get_property_as_or::<i32>("foo", 42).unwrap(), 13);
}

#[test]
fn property_sources_property_resolver_tests__get_property_with_string_array_conversion() {
    let (env, test) = resolver();
    test.set("foo", "bar,baz");
    assert_eq!(
        env.get_property_vec::<String>("foo").unwrap().unwrap(),
        ["bar", "baz"]
    );
}

#[test]
fn property_sources_property_resolver_tests__get_property_with_non_convertible_target_type() {
    let (env, test) = resolver();
    test.set("foo", "bar");
    struct TestType;
    let err = env.get_property_as::<TestType>("foo").err().unwrap();
    assert!(
        err.to_string().starts_with("ConverterNotFoundException"),
        "{err}"
    );
}

#[test]
fn property_sources_property_resolver_tests__get_property_does_not_cache_replace_existing_key_post_construction()
 {
    let (env, _) = resolver();
    let map = mock("testProperties").with_property("foo", "bar");
    env.property_sources().add_first(map.clone());
    assert_eq!(env.get_property("foo").unwrap().as_deref(), Some("bar"));
    map.set("foo", "biz");
    assert_eq!(env.get_property("foo").unwrap().as_deref(), Some("biz"));
}

#[test]
fn property_sources_property_resolver_tests__get_property_does_not_cache_add_new_key_post_construction()
 {
    let (env, _) = resolver();
    let map = mock("testProperties");
    env.property_sources().add_first(map.clone());
    assert_eq!(env.get_property("foo").unwrap(), None);
    map.set("foo", "42");
    assert_eq!(env.get_property("foo").unwrap().as_deref(), Some("42"));
}

#[test]
fn property_sources_property_resolver_tests__get_property_sources_replace_property_source() {
    let (env, _) = resolver();
    let ps = env.property_sources();
    ps.add_last(mock("local").with_property("foo", "localValue"));
    ps.add_last(mock("system").with_property("foo", "systemValue"));
    assert_eq!(ps.len(), 3);
    assert_eq!(
        env.get_property("foo").unwrap().as_deref(),
        Some("localValue")
    );
    ps.replace("local", mock("new").with_property("foo", "newValue"))
        .unwrap();
    assert_eq!(
        env.get_property("foo").unwrap().as_deref(),
        Some("newValue")
    );
    assert_eq!(ps.len(), 3);
}

#[test]
fn property_sources_property_resolver_tests__get_required_property() {
    let (env, test) = resolver();
    test.set("exists", "xyz");
    assert_eq!(env.get_required_property("exists").unwrap(), "xyz");
    let err = env.get_required_property("bogus").unwrap_err();
    assert!(matches!(err, EnvError::IllegalState(_)), "{err}");
}

#[test]
fn property_sources_property_resolver_tests__get_required_property_with_string_array_conversion() {
    let (env, test) = resolver();
    test.set("exists", "abc,123");
    assert_eq!(
        env.get_required_property_vec::<String>("exists").unwrap(),
        ["abc", "123"]
    );
    assert!(matches!(
        env.get_required_property_vec::<String>("bogus"),
        Err(EnvError::IllegalState(_))
    ));
}

#[test]
fn property_sources_property_resolver_tests__resolve_placeholders() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    assert_eq!(
        env.resolve_placeholders("Replace this ${key}").unwrap(),
        "Replace this value"
    );
}

#[test]
fn property_sources_property_resolver_tests__resolve_placeholders_with_unresolvable() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    assert_eq!(
        env.resolve_placeholders("Replace this ${key} plus ${unknown}")
            .unwrap(),
        "Replace this value plus ${unknown}"
    );
}

#[test]
fn property_sources_property_resolver_tests__resolve_placeholders_with_default_value() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    assert_eq!(
        env.resolve_placeholders("Replace this ${key} plus ${unknown:defaultValue}")
            .unwrap(),
        "Replace this value plus defaultValue"
    );
}

#[test]
fn property_sources_property_resolver_tests__resolve_required_placeholders() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    assert_eq!(
        env.resolve_required_placeholders("Replace this ${key}")
            .unwrap(),
        "Replace this value"
    );
}

#[test]
fn property_sources_property_resolver_tests__resolve_required_placeholders_with_unresolvable() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    let err = env
        .resolve_required_placeholders("Replace this ${key} plus ${unknown}")
        .unwrap_err();
    assert!(matches!(err, EnvError::Placeholder(_)));
    assert_eq!(
        err.to_string(),
        "IllegalArgumentException: Could not resolve placeholder 'unknown' in value \"Replace this ${key} plus ${unknown}\""
    );
}

#[test]
fn property_sources_property_resolver_tests__resolve_required_placeholders_with_default_value() {
    let (env, _) = resolver();
    env.property_sources()
        .add_first(mock("m").with_property("key", "value"));
    assert_eq!(
        env.resolve_required_placeholders("Replace this ${key} plus ${unknown:defaultValue}")
            .unwrap(),
        "Replace this value plus defaultValue"
    );
}

#[test]
fn property_sources_property_resolver_tests__set_required_properties_and_validate_required_properties()
 {
    let (env, test) = resolver();
    env.validate_required_properties().unwrap();
    env.set_required_properties(&["foo", "bar"]);
    assert_eq!(
        env.validate_required_properties().unwrap_err().to_string(),
        "MissingRequiredPropertiesException: The following properties were declared as required but could not be resolved: [foo, bar]"
    );
    test.set("foo", "fooValue");
    assert_eq!(
        env.validate_required_properties().unwrap_err().to_string(),
        "MissingRequiredPropertiesException: The following properties were declared as required but could not be resolved: [bar]"
    );
    test.set("bar", "");
    env.validate_required_properties().unwrap();
}

fn nested_env() -> StandardEnvironment {
    let env = StandardEnvironment::empty();
    env.property_sources().add_first(
        mock("m")
            .with_property("p1", "v1")
            .with_property("p2", "v2")
            .with_property("p3", "${p1}:${p2}")
            .with_property("p4", "${p3}")
            .with_property("p5", "${p1}:${p2}:${bogus}")
            .with_property("p6", "${p1}:${p2}:${bogus:def}")
            .with_property("pL", "${pR}")
            .with_property("pR", "${pL}"),
    );
    env
}

#[test]
fn property_sources_property_resolver_tests__resolve_nested_property_placeholders() {
    let pr = nested_env();
    let g = |k: &str| pr.get_property(k);
    assert_eq!(g("p1").unwrap().as_deref(), Some("v1"));
    assert_eq!(g("p2").unwrap().as_deref(), Some("v2"));
    assert_eq!(g("p3").unwrap().as_deref(), Some("v1:v2"));
    assert_eq!(g("p4").unwrap().as_deref(), Some("v1:v2"));
    assert!(
        g("p5")
            .unwrap_err()
            .to_string()
            .contains("Could not resolve placeholder 'bogus' in value \"${p1}:${p2}:${bogus}\"")
    );
    assert_eq!(g("p6").unwrap().as_deref(), Some("v1:v2:def"));
    assert!(g("pL").unwrap_err().to_string().contains("Circular"));
}

#[test]
fn property_sources_property_resolver_tests__resolve_nested_place_holder_if_value_should_convert_to_other_types()
 {
    let env = StandardEnvironment::empty();
    env.property_sources()
        .add_first(mock("m").with_property("new.enabled", "${old.enabled:true}"));
    assert!(
        env.get_property_as_or::<bool>("new.enabled", false)
            .unwrap()
    );
}

#[test]
fn property_sources_property_resolver_tests__ignore_unresolvable_nested_placeholders_is_configurable()
 {
    let pr = StandardEnvironment::empty();
    pr.property_sources().add_first(
        mock("m")
            .with_property("p1", "v1")
            .with_property("p2", "v2")
            .with_property("p3", "${p1}:${p2}:${bogus:def}")
            .with_property("p4", "${p1}:${p2}:${bogus}"),
    );
    assert_eq!(pr.get_property("p3").unwrap().as_deref(), Some("v1:v2:def"));
    assert!(
        pr.get_property("p4")
            .unwrap_err()
            .to_string()
            .contains("Could not resolve placeholder 'bogus' in value \"${p1}:${p2}:${bogus}\"")
    );
    pr.set_ignore_unresolvable_nested_placeholders(true);
    assert_eq!(
        pr.get_property("p4").unwrap().as_deref(),
        Some("v1:v2:${bogus}")
    );
    assert_eq!(
        pr.resolve_placeholders("${p1}:${p2}:${bogus}").unwrap(),
        "v1:v2:${bogus}"
    );
    assert!(
        pr.resolve_required_placeholders("${p1}:${p2}:${bogus}")
            .unwrap_err()
            .to_string()
            .contains("Could not resolve placeholder 'bogus' in value \"${p1}:${p2}:${bogus}\"")
    );
}

#[test]
fn property_sources_property_resolver_tests__escaped_placeholder_tests__escaped_placeholders_are_not_evaluated()
 {
    let (env, test) = resolver();
    test.set("prop1", "value1");
    test.set("prop2", "value2\\${prop1}");
    assert_eq!(
        env.get_property("prop2").unwrap().as_deref(),
        Some("value2${prop1}")
    );
}

#[test]
fn property_sources_property_resolver_tests__escaped_placeholder_tests__multiple_escaped_placeholders_are_preserved()
 {
    let (env, test) = resolver();
    test.set("prop1", "value1");
    test.set("prop2", "value2");
    test.set("complex", "start\\${prop1}middle\\${prop2}end");
    assert_eq!(
        env.get_property("complex").unwrap().as_deref(),
        Some("start${prop1}middle${prop2}end")
    );
}

#[test]
fn property_sources_property_resolver_tests__escaped_placeholder_tests__double_backslashes_are_processed_correctly()
 {
    let (env, test) = resolver();
    test.set("prop1", "value1");
    test.set("doubleEscaped", "value2\\\\${prop1}");
    assert_eq!(
        env.get_property("doubleEscaped").unwrap().as_deref(),
        Some("value2\\${prop1}")
    );
}

#[test]
fn property_sources_property_resolver_tests__escaped_placeholder_tests__escaped_placeholders_in_nested_properties_are_not_evaluated()
 {
    let (env, test) = resolver();
    test.set("p1", "v1");
    test.set("p2", "v2");
    test.set("escaped", "prefix-\\${p1}");
    test.set("nested", "${escaped}-${p2}");
    assert_eq!(
        env.get_property("nested").unwrap().as_deref(),
        Some("prefix-${p1}-v2")
    );
}

// ---------------------------------------------------------------- MutablePropertySourcesTests

#[test]
fn mutable_property_sources_tests__test() {
    let sources = MutablePropertySources::new();
    sources.add_last(mock("b").with_property("p1", "bValue"));
    sources.add_last(mock("d").with_property("p1", "dValue"));
    sources.add_last(mock("f").with_property("p1", "fValue"));
    assert_eq!(sources.len(), 3);
    for (n, present) in [
        ("a", false),
        ("b", true),
        ("c", false),
        ("d", true),
        ("e", false),
        ("f", true),
        ("g", false),
    ] {
        assert_eq!(sources.contains(n), present, "{n}");
    }
    assert_eq!(
        sources.get("b").unwrap().get_property("p1").as_deref(),
        Some("bValue")
    );
    assert_eq!(
        sources.get("d").unwrap().get_property("p1").as_deref(),
        Some("dValue")
    );

    let order = |s: &MutablePropertySources, names: &[&str]| {
        for (i, n) in names.iter().enumerate() {
            assert_eq!(s.precedence_of(n), Some(i), "{n}");
        }
    };
    sources.add_before("b", mock("a")).unwrap();
    sources.add_after("b", mock("c")).unwrap();
    assert_eq!(sources.len(), 5);
    order(&sources, &["a", "b", "c", "d", "f"]);

    sources.add_before("f", mock("e")).unwrap();
    sources.add_after("f", mock("g")).unwrap();
    assert_eq!(sources.len(), 7);
    order(&sources, &["a", "b", "c", "d", "e", "f", "g"]);

    sources.add_last(mock("a"));
    assert_eq!(sources.len(), 7);
    order(&sources, &["b", "c", "d", "e", "f", "g", "a"]);

    sources.add_first(mock("a"));
    assert_eq!(sources.len(), 7);
    order(&sources, &["a", "b", "c", "d", "e", "f", "g"]);

    assert_eq!(sources.remove("a").unwrap().name(), "a");
    assert_eq!(sources.len(), 6);
    assert!(!sources.contains("a"));
    assert!(sources.remove("a").is_none());
    assert_eq!(sources.len(), 6);

    let err = sources.add_after("bogus", mock("h")).unwrap_err();
    assert!(err.to_string().contains("does not exist"));

    sources.add_first(mock("a"));
    assert_eq!(sources.len(), 7);
    order(&sources, &["a", "b", "c"]);

    sources.replace("a", mock("a-replaced")).unwrap();
    assert_eq!(sources.len(), 7);
    order(&sources, &["a-replaced", "b", "c"]);

    sources.replace("a-replaced", mock("a")).unwrap();
    assert!(
        sources
            .replace("bogus", mock("bogus-replaced"))
            .unwrap_err()
            .to_string()
            .contains("does not exist")
    );
    assert!(
        sources
            .add_before("b", mock("b"))
            .unwrap_err()
            .to_string()
            .contains("cannot be added relative to itself")
    );
    assert!(
        sources
            .add_after("b", mock("b"))
            .unwrap_err()
            .to_string()
            .contains("cannot be added relative to itself")
    );
}

#[test]
fn mutable_property_sources_tests__get_non_existent_property_source_returns_null() {
    assert!(MutablePropertySources::new().get("bogus").is_none());
}

#[test]
fn mutable_property_sources_tests__iterator_contains_property_source() {
    let sources = MutablePropertySources::new();
    sources.add_last(mock("test"));
    let mut it = sources.iter().into_iter();
    assert_eq!(it.next().unwrap().name(), "test");
    assert!(it.next().is_none());
}

#[test]
fn mutable_property_sources_tests__iterator_is_empty_for_empty_sources() {
    assert!(MutablePropertySources::new().iter().is_empty());
}

#[test]
fn mutable_property_sources_tests__stream_contains_property_source() {
    let sources = MutablePropertySources::new();
    sources.add_last(mock("test"));
    let all = sources.iter();
    assert_eq!(all.len(), 1);
    assert!(all.iter().any(|s| s.name() == "test"));
    assert!(!all.iter().any(|s| s.name() == "bogus"));
}

#[test]
fn mutable_property_sources_tests__stream_is_empty_for_empty_sources() {
    assert_eq!(MutablePropertySources::new().iter().len(), 0);
}

// ----------------------------------------------------------- SimpleCommandLineArgsParserTests

fn parse(args: &[&str]) -> CommandLineArgs {
    CommandLineArgs::parse(args).unwrap()
}

#[test]
fn simple_command_line_args_parser_tests__with_no_options() {
    assert!(parse(&[]).option_values("foo").is_none());
}

#[test]
fn simple_command_line_args_parser_tests__with_single_option_and_no_value() {
    let a = parse(&["--o1"]);
    assert!(a.contains_option("o1"));
    assert!(a.option_values("o1").unwrap().is_empty());
}

#[test]
fn simple_command_line_args_parser_tests__with_single_option_and_value() {
    let a = parse(&["--o1=v1"]);
    assert!(a.contains_option("o1"));
    assert_eq!(a.option_values("o1").unwrap(), ["v1"]);
}

#[test]
fn simple_command_line_args_parser_tests__with_repeated_option_and_same_values() {
    let a = parse(&["--o1=v1", "--o1=v1", "--o1=v1"]);
    assert_eq!(a.option_values("o1").unwrap(), ["v1", "v1", "v1"]);
}

#[test]
fn simple_command_line_args_parser_tests__with_repeated_option_and_different_values() {
    let a = parse(&["--o1=v1", "--o1=v2", "--o1=v3"]);
    assert_eq!(a.option_values("o1").unwrap(), ["v1", "v2", "v3"]);
}

#[test]
fn simple_command_line_args_parser_tests__with_mix_of_options_having_value_and_options_having_no_value()
 {
    let a = parse(&["--o1=v1", "--o2"]);
    assert!(a.contains_option("o1"));
    assert!(a.contains_option("o2"));
    assert!(!a.contains_option("o3"));
    assert_eq!(a.option_values("o1").unwrap(), ["v1"]);
    assert!(a.option_values("o2").unwrap().is_empty());
    assert!(a.option_values("o3").is_none());
}

#[test]
fn simple_command_line_args_parser_tests__with_empty_option_name() {
    assert!(CommandLineArgs::parse(&["--=v1"]).is_err());
}

#[test]
fn simple_command_line_args_parser_tests__with_empty_option_value() {
    let a = parse(&["--o1="]);
    assert!(a.contains_option("o1"));
    assert_eq!(a.option_values("o1").unwrap(), [""]);
}

#[test]
fn simple_command_line_args_parser_tests__with_empty_option_name_and_empty_option_value() {
    assert!(CommandLineArgs::parse(&["--="]).is_err());
}

#[test]
fn simple_command_line_args_parser_tests__with_non_option_arguments() {
    let a = parse(&["--o1=v1", "noa1", "--o2=v2", "noa2"]);
    assert_eq!(a.option_values("o1").unwrap(), ["v1"]);
    assert_eq!(a.option_values("o2").unwrap(), ["v2"]);
    assert_eq!(a.non_option_args(), ["noa1", "noa2"]);
}

#[test]
fn simple_command_line_args_parser_tests__supports_end_of_options_delimiter() {
    let a = parse(&["--o1=v1", "--", "--o2=v2"]);
    assert!(a.contains_option("o1"));
    assert!(!a.contains_option("o2"));
    assert_eq!(a.option_values("o1").unwrap(), ["v1"]);
    assert!(a.non_option_args().contains(&"--o2=v2".to_string()));
}

// ------------------------------------------------------ SimpleCommandLinePropertySourceTests

fn cl(args: &[&str]) -> SimpleCommandLinePropertySource {
    SimpleCommandLinePropertySource::new(args).unwrap()
}

#[test]
fn simple_command_line_property_source_tests__with_default_name() {
    assert_eq!(cl(&[]).name(), "commandLineArgs");
}

#[test]
fn simple_command_line_property_source_tests__with_custom_name() {
    let ps = SimpleCommandLinePropertySource::named("ps1", &[] as &[&str]).unwrap();
    assert_eq!(ps.name(), "ps1");
}

#[test]
fn simple_command_line_property_source_tests__with_no_args() {
    let ps = cl(&[]);
    assert!(!ps.contains_property("foo"));
    assert_eq!(ps.get_property("foo"), None);
}

#[test]
fn simple_command_line_property_source_tests__with_option_args_only() {
    let ps = cl(&["--o1=v1", "--o2"]);
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert!(!ps.contains_property("o3"));
    assert_eq!(ps.get_property("o1").as_deref(), Some("v1"));
    assert_eq!(ps.get_property("o2").as_deref(), Some(""));
    assert_eq!(ps.get_property("o3"), None);
}

#[test]
fn simple_command_line_property_source_tests__with_repeated_option_args() {
    let ps = cl(&["--o1=v1", "--o1=v2", "--o1=v3"]);
    assert!(ps.contains_property("o1"));
    assert!(!ps.contains_property("o2"));
    assert_eq!(ps.get_property("o1").as_deref(), Some("v1,v2,v3"));
    assert_eq!(ps.get_property("o2"), None);
}

#[test]
fn simple_command_line_property_source_tests__with_optional_arg_and_arg_is_empty() {
    let ps = cl(&["--foo="]);
    assert!(ps.contains_property("foo"));
    assert_eq!(ps.get_property("foo").as_deref(), Some(""));
}

#[test]
fn simple_command_line_property_source_tests__with_default_non_option_args_name_and_no_non_option_args_present()
 {
    let ps = cl(&["--o1=v1", "--o2"]);
    assert!(!ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert_eq!(ps.get_property("nonOptionArgs"), None);
    assert_eq!(ps.property_names().unwrap().len(), 2);
}

#[test]
fn simple_command_line_property_source_tests__with_default_non_option_args_name_and_non_option_args_present()
 {
    let ps = cl(&["--o1=v1", "noa1", "--o2", "noa2"]);
    assert!(ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert_eq!(
        ps.get_property("nonOptionArgs").as_deref(),
        Some("noa1,noa2")
    );
}

#[test]
fn simple_command_line_property_source_tests__with_custom_non_option_args_name_and_no_non_option_args_present()
 {
    let mut ps = cl(&["--o1=v1", "noa1", "--o2", "noa2"]);
    ps.set_non_option_args_property_name("NOA");
    assert!(!ps.contains_property("nonOptionArgs"));
    assert!(ps.contains_property("NOA"));
    assert!(ps.contains_property("o1"));
    assert!(ps.contains_property("o2"));
    assert_eq!(ps.get_property("NOA").as_deref(), Some("noa1,noa2"));
}

#[test]
fn simple_command_line_property_source_tests__covert_non_option_args_to_string_array_and_list() {
    let env = StandardEnvironment::new();
    env.property_sources()
        .add_first(cl(&["--o1=v1", "noa1", "--o2", "noa2"]));
    assert_eq!(
        env.get_property("nonOptionArgs").unwrap().as_deref(),
        Some("noa1,noa2")
    );
    let v = env
        .get_property_vec::<String>("nonOptionArgs")
        .unwrap()
        .unwrap();
    assert_eq!(v[0], "noa1");
    assert_eq!(v[1], "noa2");
    assert_eq!(v, ["noa1", "noa2"]);
}

// ------------------------------------------------------ SystemEnvironmentPropertySourceTests

fn sys(pairs: &[(&str, &str)]) -> SystemEnvironmentPropertySource {
    let m: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    SystemEnvironmentPropertySource::with_map("sysEnv", m)
}

#[test]
fn system_environment_property_source_tests__none() {
    let ps = sys(&[]);
    assert!(!ps.contains_property("a.key"));
    assert_eq!(ps.get_property("a.key"), None);
}

#[test]
fn system_environment_property_source_tests__normal_without_period() {
    let ps = sys(&[("akey", "avalue")]);
    assert!(ps.contains_property("akey"));
    assert_eq!(ps.get_property("akey").as_deref(), Some("avalue"));
}

#[test]
fn system_environment_property_source_tests__normal_with_period() {
    let ps = sys(&[("a.key", "a.value")]);
    assert!(ps.contains_property("a.key"));
    assert_eq!(ps.get_property("a.key").as_deref(), Some("a.value"));
}

#[test]
fn system_environment_property_source_tests__with_underscore() {
    let ps = sys(&[("a_key", "a_value")]);
    assert!(ps.contains_property("a_key"));
    assert!(ps.contains_property("a.key"));
    assert_eq!(ps.get_property("a_key").as_deref(), Some("a_value"));
    assert_eq!(ps.get_property("a.key").as_deref(), Some("a_value"));
}

#[test]
fn system_environment_property_source_tests__with_both_period_and_underscore() {
    let ps = sys(&[("a_key", "a_value"), ("a.key", "a.value")]);
    assert_eq!(ps.get_property("a_key").as_deref(), Some("a_value"));
    assert_eq!(ps.get_property("a.key").as_deref(), Some("a.value"));
}

#[test]
fn system_environment_property_source_tests__with_uppercase() {
    let ps = sys(&[
        ("A_KEY", "a_value"),
        ("A_LONG_KEY", "a_long_value"),
        ("A_DOT.KEY", "a_dot_value"),
        ("A_HYPHEN-KEY", "a_hyphen_value"),
    ]);
    let expect = [
        (
            "a_value",
            &["A_KEY", "A.KEY", "A-KEY", "a_key", "a.key", "a-key"][..],
        ),
        (
            "a_long_value",
            &[
                "A_LONG_KEY",
                "A.LONG.KEY",
                "A-LONG-KEY",
                "A.LONG-KEY",
                "A-LONG.KEY",
                "A_long_KEY",
                "A.long.KEY",
                "A-long-KEY",
                "A.long-KEY",
                "A-long.KEY",
            ][..],
        ),
        (
            "a_dot_value",
            &["A_DOT.KEY", "A-DOT.KEY", "A_dot.KEY", "A-dot.KEY"][..],
        ),
        (
            "a_hyphen_value",
            &[
                "A_HYPHEN-KEY",
                "A.HYPHEN-KEY",
                "A_hyphen-KEY",
                "A.hyphen-KEY",
            ][..],
        ),
    ];
    for (value, keys) in expect {
        for k in keys {
            assert!(ps.contains_property(k), "{k}");
            assert_eq!(ps.get_property(k).as_deref(), Some(value), "{k}");
        }
    }
}
