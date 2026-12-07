//! Ported from `org.springframework.core.SimpleAliasRegistryTests`.
#![allow(non_snake_case)]

use std::collections::HashMap;

use ultrafast_core::{AliasRegistry, SimpleAliasRegistry};

const REAL_NAME: &str = "real_name";
const NICKNAME: &str = "nickname";
const NAME1: &str = "name1";
const NAME2: &str = "name2";
const NAME3: &str = "name3";
const NAME4: &str = "name4";
const NAME5: &str = "name5";
const ALIAS1: &str = "alias1";
const ALIAS2: &str = "alias2";
const ALIAS3: &str = "alias3";
const ALIAS4: &str = "alias4";
const ALIAS5: &str = "alias5";

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn stub_resolver(map: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
    move |v| {
        Some(
            map.get(v)
                .map(|s| s.to_string())
                .unwrap_or_else(|| v.to_string()),
        )
    }
}

#[test]
fn simple_alias_registry_tests__alias_chaining() {
    let r = SimpleAliasRegistry::new();
    r.register_alias(NAME1, ALIAS1).unwrap();
    r.register_alias(ALIAS1, ALIAS2).unwrap();
    r.register_alias(ALIAS2, ALIAS3).unwrap();
    assert!(r.has_alias(NAME1, ALIAS1));
    assert!(r.has_alias(NAME1, ALIAS2));
    assert!(r.has_alias(NAME1, ALIAS3));
    assert_eq!(r.canonical_name(ALIAS1), NAME1);
    assert_eq!(r.canonical_name(ALIAS2), NAME1);
    assert_eq!(r.canonical_name(ALIAS3), NAME1);
}

#[test]
fn simple_alias_registry_tests__alias_chaining_with_multiple_aliases() {
    let r = SimpleAliasRegistry::new();
    r.register_alias(NAME1, ALIAS1).unwrap();
    r.register_alias(NAME1, ALIAS2).unwrap();
    assert!(r.has_alias(NAME1, ALIAS1));
    assert!(r.has_alias(NAME1, ALIAS2));
    r.register_alias(REAL_NAME, NAME1).unwrap();
    assert!(r.has_alias(REAL_NAME, NAME1));
    assert!(r.has_alias(REAL_NAME, ALIAS1));
    assert!(r.has_alias(REAL_NAME, ALIAS2));
    r.register_alias(NAME1, ALIAS3).unwrap();
    assert!(r.has_alias(REAL_NAME, NAME1));
    assert!(r.has_alias(REAL_NAME, ALIAS1));
    assert!(r.has_alias(REAL_NAME, ALIAS2));
    assert!(r.has_alias(REAL_NAME, ALIAS3));
}

#[test]
fn simple_alias_registry_tests__remove_non_existent_alias() {
    let r = SimpleAliasRegistry::new();
    assert!(!r.has_alias(REAL_NAME, NICKNAME));
    assert_eq!(
        r.remove_alias(NICKNAME).unwrap_err(),
        format!("No alias '{NICKNAME}' registered")
    );
}

#[test]
fn simple_alias_registry_tests__remove_existing_alias() {
    let r = SimpleAliasRegistry::new();
    r.register_alias(REAL_NAME, NICKNAME).unwrap();
    assert!(r.has_alias(REAL_NAME, NICKNAME));
    r.remove_alias(NICKNAME).unwrap();
    assert!(!r.has_alias(REAL_NAME, NICKNAME));
}

#[test]
fn simple_alias_registry_tests__is_alias() {
    let r = SimpleAliasRegistry::new();
    r.register_alias(REAL_NAME, NICKNAME).unwrap();
    assert!(r.is_alias(NICKNAME));
    assert!(!r.is_alias(REAL_NAME));
    assert!(!r.is_alias("bogus"));
}

#[test]
fn simple_alias_registry_tests__get_aliases() {
    let r = SimpleAliasRegistry::new();
    assert!(r.get_aliases(NAME1).is_empty());
    r.register_alias(NAME1, ALIAS1).unwrap();
    assert_eq!(r.get_aliases(NAME1), vec![ALIAS1]);
    r.register_alias(ALIAS1, ALIAS2).unwrap();
    r.register_alias(ALIAS2, ALIAS3).unwrap();
    assert_eq!(sorted(r.get_aliases(NAME1)), vec![ALIAS1, ALIAS2, ALIAS3]);
    assert_eq!(sorted(r.get_aliases(ALIAS1)), vec![ALIAS2, ALIAS3]);
    assert_eq!(r.get_aliases(ALIAS2), vec![ALIAS3]);
    assert!(r.get_aliases(ALIAS3).is_empty());
}

#[test]
fn simple_alias_registry_tests__check_for_alias_circle() {
    let r = SimpleAliasRegistry::new();
    assert!(r.check_for_alias_circle(NAME1, ALIAS1).is_ok());
    r.register_alias(NAME1, ALIAS1).unwrap();
    assert!(r.check_for_alias_circle(NAME1, ALIAS1).is_ok());
    let err = r.register_alias(ALIAS1, NAME1).unwrap_err();
    assert!(
        err.contains(&format!(
            "'{ALIAS1}' is a direct or indirect alias for '{NAME1}'"
        )),
        "{err}"
    );
    r.register_alias(ALIAS1, ALIAS2).unwrap();
    let err = r.register_alias(ALIAS2, NAME1).unwrap_err();
    assert!(
        err.contains(&format!(
            "'{ALIAS2}' is a direct or indirect alias for '{NAME1}'"
        )),
        "{err}"
    );
}

#[test]
fn simple_alias_registry_tests__resolve_aliases_without_placeholder_replacement() {
    let r = SimpleAliasRegistry::new();
    let resolver = stub_resolver(HashMap::new());
    r.register_alias(NAME1, ALIAS1).unwrap();
    r.register_alias(NAME1, ALIAS3).unwrap();
    r.register_alias(NAME2, ALIAS2).unwrap();
    r.register_alias(NAME2, ALIAS4).unwrap();
    assert_eq!(sorted(r.get_aliases(NAME1)), vec![ALIAS1, ALIAS3]);
    assert_eq!(sorted(r.get_aliases(NAME2)), vec![ALIAS2, ALIAS4]);
    r.resolve_aliases(&resolver).unwrap();
    assert_eq!(sorted(r.get_aliases(NAME1)), vec![ALIAS1, ALIAS3]);
    assert_eq!(sorted(r.get_aliases(NAME2)), vec![ALIAS2, ALIAS4]);
    r.remove_alias(ALIAS1).unwrap();
    r.resolve_aliases(&resolver).unwrap();
    assert_eq!(r.get_aliases(NAME1), vec![ALIAS3]);
    assert_eq!(sorted(r.get_aliases(NAME2)), vec![ALIAS2, ALIAS4]);
}

#[test]
fn simple_alias_registry_tests__resolve_aliases_with_placeholder_replacement() {
    let r = SimpleAliasRegistry::new();
    let resolver = stub_resolver(HashMap::from([(NAME1, NAME2), (ALIAS1, ALIAS2)]));
    r.register_alias(NAME1, ALIAS1).unwrap();
    assert_eq!(r.get_aliases(NAME1), vec![ALIAS1]);
    r.resolve_aliases(&resolver).unwrap();
    assert!(r.get_aliases(NAME1).is_empty());
    assert_eq!(r.get_aliases(NAME2), vec![ALIAS2]);
    r.remove_alias(ALIAS2).unwrap();
    assert!(r.get_aliases(NAME1).is_empty());
    assert!(r.get_aliases(NAME2).is_empty());
}

#[test]
fn simple_alias_registry_tests__resolve_aliases_with_placeholder_replacement_conflict() {
    let r = SimpleAliasRegistry::new();
    let resolver = stub_resolver(HashMap::from([(ALIAS1, ALIAS2)]));
    r.register_alias(NAME1, ALIAS1).unwrap();
    r.register_alias(NAME2, ALIAS2).unwrap();
    assert_eq!(
        r.resolve_aliases(&resolver).unwrap_err(),
        format!(
            "Cannot register resolved alias '{ALIAS2}' (original: '{ALIAS1}') for name '{NAME1}': It is already registered for name '{NAME2}'."
        )
    );
}

#[test]
fn simple_alias_registry_tests__resolve_aliases_with_complex_placeholder_replacement_with_alias_switching()
 {
    for alias_x in ["alias4", "test", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"] {
        let r = SimpleAliasRegistry::new();
        let alias_x: &'static str = alias_x;
        let resolver = stub_resolver(HashMap::from([
            (ALIAS3, ALIAS1),
            (alias_x, ALIAS5),
            (ALIAS5, ALIAS2),
        ]));
        r.register_alias(NAME3, ALIAS3).unwrap();
        r.register_alias(NAME5, ALIAS5).unwrap();
        r.register_alias(NAME4, alias_x).unwrap();
        r.resolve_aliases(&resolver).unwrap();
        assert_eq!(r.get_aliases(NAME3), vec![ALIAS1]);
        assert_eq!(r.get_aliases(NAME4), vec![ALIAS5]);
        assert_eq!(r.get_aliases(NAME5), vec![ALIAS2]);
    }
}

#[test]
fn simple_alias_registry_tests__resolve_aliases_with_complex_placeholder_replacement_with_alias_and_name_switching()
 {
    for alias_x in ["alias4", "test", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"] {
        let r = SimpleAliasRegistry::new();
        let alias_x: &'static str = alias_x;
        let resolver = stub_resolver(HashMap::from([
            (ALIAS3, ALIAS1),
            (alias_x, ALIAS5),
            (ALIAS5, ALIAS2),
            (NAME3, NAME4),
            (NAME4, NAME3),
        ]));
        r.register_alias(NAME3, ALIAS3).unwrap();
        r.register_alias(NAME5, ALIAS5).unwrap();
        r.register_alias(NAME4, alias_x).unwrap();
        r.resolve_aliases(&resolver).unwrap();
        assert_eq!(r.get_aliases(NAME3), vec![ALIAS5]);
        assert_eq!(r.get_aliases(NAME4), vec![ALIAS1]);
        assert_eq!(r.get_aliases(NAME5), vec![ALIAS2]);
    }
}
