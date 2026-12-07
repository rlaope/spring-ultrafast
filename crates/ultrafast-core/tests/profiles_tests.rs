//! Ported from `org.springframework.core.env.ProfilesTests`.
#![allow(non_snake_case)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use ultrafast_core::Profiles;

fn of(e: &[&str]) -> Profiles {
    Profiles::of(e).unwrap()
}

/// Spring's `MockActiveProfiles`: also asserts the parser never passes an invalid name.
fn active<'a>(profiles: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
    move |p: &str| {
        assert!(
            !p.trim().is_empty() && !p.starts_with('!'),
            "Invalid profile [{p}]"
        );
        profiles.contains(&p)
    }
}

fn m(p: &Profiles, a: &[&str]) -> bool {
    p.matches(&active(a))
}

fn err(e: &[&str]) -> String {
    Profiles::of(e).unwrap_err().to_string()
}

#[test]
fn profiles_tests__of_when_empty_throws_exception() {
    assert_eq!(
        err(&[]),
        "IllegalArgumentException: Must specify at least one profile expression"
    );
}

#[test]
fn profiles_tests__of_empty_element() {
    assert_eq!(
        err(&["  "]),
        "IllegalArgumentException: Invalid profile expression [  ]: must contain text"
    );
}

#[test]
fn profiles_tests__of_single_element() {
    let p = of(&["spring"]);
    assert!(m(&p, &["spring"]));
    assert!(!m(&p, &["framework"]));
}

#[test]
fn profiles_tests__of_single_inverted_element() {
    let p = of(&["!spring"]);
    assert!(!m(&p, &["spring"]));
    assert!(m(&p, &["framework"]));
}

#[test]
fn profiles_tests__of_multiple_elements() {
    let p = of(&["spring", "framework"]);
    assert!(m(&p, &["spring"]));
    assert!(m(&p, &["framework"]));
    assert!(!m(&p, &["java"]));
}

#[test]
fn profiles_tests__of_multiple_elements_with_inverted() {
    let p = of(&["!spring", "framework"]);
    assert!(!m(&p, &["spring"]));
    assert!(m(&p, &["spring", "framework"]));
    assert!(m(&p, &["framework"]));
    assert!(m(&p, &["java"]));
}

#[test]
fn profiles_tests__of_multiple_elements_all_inverted() {
    let p = of(&["!spring", "!framework"]);
    assert!(m(&p, &["spring"]));
    assert!(m(&p, &["framework"]));
    assert!(m(&p, &["java"]));
    assert!(!m(&p, &["spring", "framework"]));
    assert!(!m(&p, &["spring", "framework", "java"]));
}

#[test]
fn profiles_tests__of_single_expression() {
    let p = of(&["(spring)"]);
    assert!(m(&p, &["spring"]));
    assert!(!m(&p, &["framework"]));
}

#[test]
fn profiles_tests__of_single_expression_inverted() {
    let p = of(&["!(spring)"]);
    assert!(!m(&p, &["spring"]));
    assert!(m(&p, &["framework"]));
}

#[test]
fn profiles_tests__of_single_inverted_expression() {
    let p = of(&["(!spring)"]);
    assert!(!m(&p, &["spring"]));
    assert!(m(&p, &["framework"]));
}

fn assert_or(p: &Profiles) {
    assert!(m(p, &["spring"]));
    assert!(m(p, &["framework"]));
    assert!(m(p, &["spring", "framework"]));
    assert!(!m(p, &["java"]));
}

#[test]
fn profiles_tests__of_or_expression() {
    assert_or(&of(&["(spring | framework)"]));
}

#[test]
fn profiles_tests__of_or_expression_without_spaces() {
    assert_or(&of(&["(spring|framework)"]));
}

fn assert_and(p: &Profiles) {
    assert!(!m(p, &["spring"]));
    assert!(!m(p, &["framework"]));
    assert!(m(p, &["spring", "framework"]));
    assert!(!m(p, &["java"]));
}

#[test]
fn profiles_tests__of_and_expression() {
    assert_and(&of(&["(spring & framework)"]));
}

#[test]
fn profiles_tests__of_and_expression_without_spaces() {
    assert_and(&of(&["spring&framework)"]));
}

#[test]
fn profiles_tests__of_and_expression_without_parentheses() {
    assert_and(&of(&["spring & framework"]));
}

fn assert_not_and(p: &Profiles) {
    assert!(m(p, &["spring"]));
    assert!(m(p, &["framework"]));
    assert!(!m(p, &["spring", "framework"]));
    assert!(m(p, &["java"]));
}

#[test]
fn profiles_tests__of_not_and_expression() {
    assert_not_and(&of(&["!(spring & framework)"]));
}

#[test]
fn profiles_tests__of_not_and_expression_without_spaces() {
    assert_not_and(&of(&["!(spring&framework)"]));
}

fn assert_and_inverted_single(p: &Profiles) {
    assert!(m(p, &["framework"]));
    assert!(!m(p, &["java"]));
    assert!(!m(p, &["spring", "framework"]));
    assert!(!m(p, &["spring"]));
}

#[test]
fn profiles_tests__of_and_expression_with_inverted_single_element() {
    assert_and_inverted_single(&of(&["!spring & framework"]));
}

#[test]
fn profiles_tests__of_and_expression_with_in_brackets_inverted_single_element() {
    assert_and_inverted_single(&of(&["(!spring) & framework"]));
}

#[test]
fn profiles_tests__of_and_expression_with_inverted_single_element_in_brackets() {
    assert_and_inverted_single(&of(&["! (spring) & framework"]));
}

#[test]
fn profiles_tests__of_and_expression_with_inverted_single_element_in_brackets_without_spaces() {
    assert_and_inverted_single(&of(&["!(spring)&framework"]));
}

#[test]
fn profiles_tests__of_and_expression_with_inverted_single_element_without_spaces() {
    assert_and_inverted_single(&of(&["!spring&framework"]));
}

#[test]
fn profiles_tests__of_or_expression_with_inverted_single_element_without_spaces() {
    let p = of(&["!spring|framework"]);
    assert!(m(&p, &["framework"]));
    assert!(m(&p, &["java"]));
    assert!(m(&p, &["spring", "framework"]));
    assert!(!m(&p, &["spring"]));
}

fn assert_not_or(p: &Profiles) {
    assert!(!m(p, &["spring"]));
    assert!(!m(p, &["framework"]));
    assert!(!m(p, &["spring", "framework"]));
    assert!(m(p, &["java"]));
}

#[test]
fn profiles_tests__of_not_or_expression() {
    assert_not_or(&of(&["!(spring | framework)"]));
}

#[test]
fn profiles_tests__of_not_or_expression_without_spaces() {
    assert_not_or(&of(&["!(spring|framework)"]));
}

fn assert_complex(p: &Profiles) {
    assert!(!m(p, &["spring"]));
    assert!(m(p, &["spring", "framework"]));
    assert!(m(p, &["spring", "java"]));
    assert!(!m(p, &["java", "framework"]));
}

#[test]
fn profiles_tests__of_complex_expression() {
    assert_complex(&of(&["(spring & framework) | (spring & java)"]));
}

#[test]
fn profiles_tests__of_complex_expression_without_spaces() {
    assert_complex(&of(&["(spring&framework)|(spring&java)"]));
}

#[test]
fn profiles_tests__of_complex_expression_enclosed_in_parentheses() {
    assert_complex(&of(&["((spring & framework) | (spring & java))"]));
}

#[test]
fn profiles_tests__malformed_expressions() {
    for e in ["(", ")", "a & b | c"] {
        assert!(
            err(&[e]).starts_with("IllegalArgumentException: Malformed profile expression"),
            "{e}"
        );
    }
}

#[test]
fn profiles_tests__sensible_to_string() {
    assert_eq!(of(&["spring"]).to_string(), "spring");
    assert_eq!(
        of(&["(spring & framework) | (spring & java)"]).to_string(),
        "(spring & framework) | (spring & java)"
    );
    assert_eq!(
        of(&["(spring&framework)|(spring&java)"]).to_string(),
        "(spring&framework)|(spring&java)"
    );
    assert_eq!(
        of(&["spring & framework", "java | kotlin"]).to_string(),
        "(spring & framework) | (java | kotlin)"
    );
    assert_eq!(
        of(&["java | kotlin", "spring & framework"]).to_string(),
        "(java | kotlin) | (spring & framework)"
    );
    assert_eq!(
        of(&["java | kotlin", "spring & framework", "cat | dog"]).to_string(),
        "(java | kotlin) | (spring & framework) | (cat | dog)"
    );
}

#[test]
fn profiles_tests__to_string_generates_valid_composite_profile_expression() {
    for exprs in [
        vec!["spring"],
        vec!["(spring & kotlin) | (spring & java)"],
        vec!["spring & kotlin", "spring & java"],
        vec!["spring & kotlin", "spring & java", "cat | dog"],
    ] {
        let p = of(&exprs);
        assert!(m(&p, &["spring", "java"]));
        assert!(!m(&p, &["kotlin"]));
        let composite = of(&[p.to_string().as_str()]);
        assert!(m(&composite, &["spring", "java"]));
        assert!(!m(&composite, &["kotlin"]));
    }
}

fn hash(p: &Profiles) -> u64 {
    let mut h = DefaultHasher::new();
    p.hash(&mut h);
    h.finish()
}

#[test]
fn profiles_tests__sensible_equals() {
    for e in [
        vec!["(spring & framework) | (spring & java)"],
        vec!["(spring&framework)|(spring&java)"],
        vec!["spring & framework", "java | kotlin"],
    ] {
        assert_eq!(of(&e), of(&e));
    }
    let p1 = of(&["A | B", "C & (D | E)"]);
    let p2 = of(&["C & (D | E)", "A | B"]);
    assert_eq!(p1, p2);
    assert_eq!(p2, p1);
}

#[test]
fn profiles_tests__sensible_hash_code() {
    for e in [
        vec!["(spring & framework) | (spring & java)"],
        vec!["(spring&framework)|(spring&java)"],
        vec!["spring & framework", "java | kotlin"],
    ] {
        assert_eq!(hash(&of(&e)), hash(&of(&e)));
    }
    let p1 = of(&["A | B", "C & (D | E)"]);
    let p2 = of(&["C & (D | E)", "A | B"]);
    assert_eq!(hash(&p1), hash(&p2));
}

#[test]
fn profiles_tests__equals_and_hash_code_are_not_based_on_logical_structure_of_nodes_within_expression_tree()
 {
    let p1 = of(&["A | B"]);
    let p2 = of(&["B | A"]);
    assert!(m(&p1, &["A"]));
    assert!(m(&p1, &["B"]));
    assert!(m(&p2, &["A"]));
    assert!(m(&p2, &["B"]));
    assert_ne!(p1, p2);
    assert_ne!(hash(&p1), hash(&p2));
}
