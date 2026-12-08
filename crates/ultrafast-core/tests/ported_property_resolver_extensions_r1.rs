//! Ported from `org.springframework.core.env.PropertyResolverExtensionsKotlinTests`.
//!
//! The Kotlin extensions (`resolver["name"]`, `getProperty<T>(name)`,
//! `getProperty<T>(name, default)`, `getRequiredProperty<T>(name)`) are reified-generic
//! shorthands for the `Class<T>`-taking `PropertyResolver` methods. ultrafast's
//! `StandardEnvironment` exposes the same calls as generic methods. Spring verifies the
//! delegation with a mockk mock; here the environment holds a real property source and the
//! tests assert the values the delegated calls return.
#![allow(non_snake_case)]

use ultrafast_core::{MapPropertySource, StandardEnvironment};

fn property_resolver() -> StandardEnvironment {
    let env = StandardEnvironment::empty();
    env.property_sources()
        .add_first(MapPropertySource::new("test").with_property("name", "foo"));
    env
}

#[test]
fn property_resolver_extensions_kotlin_tests__get_operator() {
    let resolver = property_resolver();
    assert_eq!(
        resolver.get_property("name").unwrap().as_deref(),
        Some("foo")
    );
}

#[test]
fn property_resolver_extensions_kotlin_tests__getProperty_extension() {
    let resolver = property_resolver();
    assert_eq!(
        resolver
            .get_property_as::<String>("name")
            .unwrap()
            .as_deref(),
        Some("foo")
    );
}

#[test]
fn property_resolver_extensions_kotlin_tests__getProperty_with_default_extension() {
    let resolver = StandardEnvironment::empty();
    assert_eq!(
        resolver
            .get_property_as_or::<String>("name", "default".to_string())
            .unwrap(),
        "default"
    );
}

#[test]
fn property_resolver_extensions_kotlin_tests__getRequiredProperty_extension() {
    let resolver = property_resolver();
    assert_eq!(
        resolver.get_required_property_as::<String>("name").unwrap(),
        "foo"
    );
    assert!(
        StandardEnvironment::empty()
            .get_required_property_as::<String>("name")
            .is_err()
    );
}
