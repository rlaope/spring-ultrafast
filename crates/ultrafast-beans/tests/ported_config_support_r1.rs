//! Repair-round (r1) ports from `org.springframework.beans.factory.config.PropertyPlaceholderConfigurerTests`,
//! `config.PropertyResourceConfigurerTests`, `config.YamlMapFactoryBeanTests` and
//! `propertyeditors.CustomEditorTests`.
//!
//! A `PropertyPlaceholderConfigurer` resolves `${...}` in bean definition values against its
//! local properties and, depending on `systemPropertiesMode`, the JVM system properties. In
//! ultrafast that is a `StandardEnvironment` whose property sources are ordered the same way:
//! local properties first for `SYSTEM_PROPERTIES_MODE_FALLBACK` (the default), system
//! properties first for `SYSTEM_PROPERTIES_MODE_OVERRIDE`, and no system source for `NEVER`.
//! Rust has no JVM system properties, so a `MapPropertySource` named `systemProperties` stands
//! in for them. Alias placeholders (`registerAlias("tb", "${alias}")`) are resolved through
//! `SimpleAliasRegistry#resolve_aliases`, which Spring's configurer calls on the bean factory.
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_core::env::parse_properties;
use ultrafast_core::{
    AliasRegistry, DefaultConversionService, MapPropertySource, PlaceholderParser,
    SimpleAliasRegistry, StandardEnvironment,
};

const P1: &str = "p1";
const P1_LOCAL_PROPS_VAL: &str = "p1LocalPropsVal";
const P1_SYSTEM_PROPS_VAL: &str = "p1SystemPropsVal";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Never,
    Fallback,
    Override,
}

fn env(local: &[(&str, &str)], system: &[(&str, &str)], mode: Mode) -> StandardEnvironment {
    let env = StandardEnvironment::empty();
    let local = MapPropertySource::from_pairs("localProperties", local.iter().copied());
    let system = MapPropertySource::from_pairs("systemProperties", system.iter().copied());
    match mode {
        Mode::Never => env.property_sources().add_last(local),
        Mode::Fallback => {
            env.property_sources().add_last(local);
            env.property_sources().add_last(system);
        }
        Mode::Override => {
            env.property_sources().add_last(system);
            env.property_sources().add_last(local);
        }
    }
    env
}

// ------------------------------------------------------------------ PropertyPlaceholderConfigurerTests

#[test]
fn property_placeholder_configurer_tests__local_properties_via_resource() {
    // `PropertyPlaceholderConfigurerTests.properties` contains `my.name=foo`.
    let local = parse_properties("my.name=foo");
    let pairs: Vec<(&str, &str)> = local
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let env = env(&pairs, &[], Mode::Fallback);
    assert_eq!(
        env.resolve_required_placeholders("${my.name}").unwrap(),
        "foo"
    );
}

#[test]
fn property_placeholder_configurer_tests__resolve_from_system_properties() {
    let env = env(
        &[(P1, P1_LOCAL_PROPS_VAL)],
        &[(P1, P1_SYSTEM_PROPS_VAL), ("otherKey", "systemValue")],
        Mode::Fallback,
    );
    assert_eq!(
        env.resolve_required_placeholders("${p1}").unwrap(),
        P1_LOCAL_PROPS_VAL
    );
    assert_eq!(
        env.resolve_required_placeholders("${otherKey}").unwrap(),
        "systemValue"
    );
}

#[test]
fn property_placeholder_configurer_tests__set_system_properties_mode_default_is_fallback() {
    let env = env(
        &[(P1, P1_LOCAL_PROPS_VAL)],
        &[(P1, P1_SYSTEM_PROPS_VAL)],
        Mode::Fallback,
    );
    assert_eq!(
        env.resolve_required_placeholders("${p1}").unwrap(),
        P1_LOCAL_PROPS_VAL
    );
}

#[test]
fn property_placeholder_configurer_tests__set_system_system_properties_mode_to_override_and_resolve_from_system_properties()
 {
    let env = env(
        &[(P1, P1_LOCAL_PROPS_VAL)],
        &[(P1, P1_SYSTEM_PROPS_VAL)],
        Mode::Override,
    );
    assert_eq!(
        env.resolve_required_placeholders("${p1}").unwrap(),
        P1_SYSTEM_PROPS_VAL
    );
}

#[test]
fn property_placeholder_configurer_tests__set_system_system_properties_mode_to_override_and_set_search_system_environment_to_false()
 {
    // The system property is cleared and the OS environment is not searched: override mode
    // has to fall back to the local properties.
    let env = env(&[(P1, P1_LOCAL_PROPS_VAL)], &[], Mode::Override);
    assert_eq!(
        env.resolve_required_placeholders("${p1}").unwrap(),
        P1_LOCAL_PROPS_VAL
    );
}

#[test]
fn property_placeholder_configurer_tests__two_placeholder_configurers_with_conflicting_settings() {
    // ppc (fallback, ignoreUnresolvablePlaceholders) runs first and leaves `${p2}` alone; ppc2
    // (override, local p2) then resolves `${p2}` from the system property.
    let ppc = env(&[(P1, P1_LOCAL_PROPS_VAL)], &[], Mode::Fallback);
    let p1_name = ppc.resolve_placeholders("${p1}").unwrap();
    let p2_name = ppc.resolve_placeholders("${p1}").unwrap();
    let p2_country = ppc.resolve_placeholders("${p2}").unwrap();
    assert_eq!(p2_country, "${p2}");
    let ppc2 = env(
        &[("p2", "p2LocalPropsVal")],
        &[("p2", "p2SystemPropsVal")],
        Mode::Override,
    );
    let p2_country = ppc2.resolve_required_placeholders(&p2_country).unwrap();
    assert_eq!(p1_name, P1_LOCAL_PROPS_VAL);
    assert_eq!(p2_name, P1_LOCAL_PROPS_VAL);
    assert_eq!(p2_country, "p2SystemPropsVal");
}

// ------------------------------------------------------------------ PropertyResourceConfigurerTests

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_system_property_fallback()
 {
    let env = env(&[], &[("os.name", "TestOS")], Mode::Fallback);
    assert_eq!(
        env.resolve_required_placeholders("${os.name}").unwrap(),
        "TestOS"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_system_property_not_used()
 {
    let env = env(
        &[("os.name", "myos")],
        &[("os.name", "TestOS")],
        Mode::Fallback,
    );
    assert_eq!(
        env.resolve_required_placeholders("${os.name}").unwrap(),
        "myos"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_overriding_system_property()
 {
    let env = env(
        &[("os.name", "myos")],
        &[("os.name", "TestOS")],
        Mode::Override,
    );
    assert_eq!(
        env.resolve_required_placeholders("${os.name}").unwrap(),
        "TestOS"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_unresolvable_system_property()
 {
    let env = env(&[], &[("user.dir", "/home")], Mode::Never);
    let err = env
        .resolve_required_placeholders("${user.dir}")
        .unwrap_err();
    assert!(err.to_string().contains("user.dir"), "{err}");
}

fn resolver(props: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
    let parser = PlaceholderParser::standard(false);
    move |v: &str| {
        parser
            .replace_placeholders(v, &|k| props.get(k).map(|s| s.to_string()))
            .ok()
    }
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_placeholder_in_alias() {
    let reg = SimpleAliasRegistry::new();
    reg.register_alias("tb", "${alias}").unwrap();
    reg.resolve_aliases(&resolver(HashMap::from([("alias", "tb2")])))
        .unwrap();
    assert_eq!(reg.canonical_name("tb2"), "tb");
    assert_eq!(reg.get_aliases("tb"), ["tb2"]);
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_self_referencing_placeholder_in_alias()
 {
    let reg = SimpleAliasRegistry::new();
    reg.register_alias("tb", "${alias}").unwrap();
    reg.resolve_aliases(&resolver(HashMap::from([("alias", "tb")])))
        .unwrap();
    assert_eq!(reg.canonical_name("tb"), "tb");
    assert!(reg.get_aliases("tb").is_empty());
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_aliases() {
    let reg = SimpleAliasRegistry::new();
    reg.register_alias("tb", "${myAlias}").unwrap();
    reg.register_alias("${myTarget}", "alias2").unwrap();
    let props = HashMap::from([("test", "mytest"), ("myAlias", "alias"), ("myTarget", "tb")]);
    reg.resolve_aliases(&resolver(props.clone())).unwrap();
    assert_eq!(reg.canonical_name("alias"), "tb");
    assert_eq!(reg.canonical_name("alias2"), "tb");
    // `touchy` = `${test}` on the bean definition.
    assert_eq!(
        PlaceholderParser::standard(false)
            .replace_placeholders("${test}", &|k| props.get(k).map(|s| s.to_string()))
            .unwrap(),
        "mytest"
    );
}

// ------------------------------------------------------------------ YamlMapFactoryBeanTests

#[test]
fn yaml_map_factory_bean_tests__duplicate_key() {
    // Spring: `DuplicateKeyException` for `mymap` defined twice in one document.
    assert!(ultrafast_core::env::parse_yaml("mymap:\n  foo: bar\nmymap:\n  bar: foo").is_err());
}

// ------------------------------------------------------------------ CustomEditorTests

fn cs() -> DefaultConversionService {
    DefaultConversionService::new()
}

#[test]
fn custom_editor_tests__custom_boolean_editor() {
    // `CustomBooleanEditor(false)`: "true"/"false" round-trip through text.
    let cs = cs();
    assert_eq!(cs.convert_str::<bool>("true").unwrap(), Some(true));
    assert_eq!(
        cs.convert::<bool, String>(&true).unwrap().as_deref(),
        Some("true")
    );
    assert_eq!(cs.convert_str::<bool>("false").unwrap(), Some(false));
    assert_eq!(
        cs.convert::<bool, String>(&false).unwrap().as_deref(),
        Some("false")
    );
}

#[test]
fn custom_editor_tests__character_editor_get_as_text_returns_empty_string_if_value_is_null() {
    // `CharacterEditor(true)`: "" is null (text ""), " " is the space character.
    let cs = cs();
    assert_eq!(cs.convert_str::<char>("").unwrap(), None);
    let space = cs.convert_str::<char>(" ").unwrap();
    assert_eq!(space, Some(' '));
    assert_eq!(
        cs.convert::<char, String>(&space.unwrap())
            .unwrap()
            .as_deref(),
        Some(" ")
    );
}

#[test]
fn custom_editor_tests__file_editor_with_absolute_path() {
    let cs = cs();
    let p = cs
        .convert_str::<std::path::PathBuf>("/myfile.txt")
        .unwrap()
        .unwrap();
    assert!(p.is_absolute());
    assert_eq!(p, std::path::PathBuf::from("/myfile.txt"));
}
