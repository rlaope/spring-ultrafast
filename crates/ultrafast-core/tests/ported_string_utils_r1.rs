//! Ported from `org.springframework.util.StringUtilsTests` (comma-delimited list cases and
//! `getFilename`).
//!
//! ultrafast-core has no `StringUtils`. Comma-delimited splitting/joining is exposed through
//! `DefaultConversionService::convert_str_to_vec::<String>` / `convert_slice_to_string`
//! (Spring's `StringToArrayConverter` / `ArrayToStringConverter`, which delegate to
//! `StringUtils.commaDelimitedListToStringArray` / `arrayToCommaDelimitedString`). The
//! converter additionally trims each element; the inputs below carry no surrounding
//! whitespace, so they exercise the same split/join contract. `getFilename` is exercised
//! through `Resource::filename` of a `ClassPathResource` (Spring's
//! `ClassPathResource#getFilename` delegates to `StringUtils.getFilename`).
#![allow(non_snake_case)]

use ultrafast_core::io::ClassPathResource;
use ultrafast_core::{DefaultConversionService, Resource};

fn comma_delimited_list_to_string_array(s: &str) -> Vec<String> {
    DefaultConversionService::new()
        .convert_str_to_vec::<String>(s)
        .unwrap()
}

fn array_to_comma_delimited_string(a: &[String]) -> String {
    DefaultConversionService::new()
        .convert_slice_to_string(a)
        .unwrap()
}

fn owned(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn do_test_comma_delimited_list_to_string_array_legal_match(components: &[&str]) {
    let sb = components.join(",");
    let array = comma_delimited_list_to_string_array(&sb);
    assert_eq!(array, owned(components), "Output equals input");
}

fn do_test_string_array_reverse_transformation_matches(array: &[&str]) {
    let array = owned(array);
    let reverse = comma_delimited_list_to_string_array(&array_to_comma_delimited_string(&array));
    assert_eq!(reverse, array, "Reverse transformation is equal");
}

#[test]
fn string_utils_tests__comma_delimited_list_to_string_array_with_empty_string_produces_empty_array()
{
    let array = comma_delimited_list_to_string_array("");
    assert!(array.is_empty());
}

#[test]
fn string_utils_tests__comma_delimited_list_to_string_array_match_words() {
    let array = ["foo", "bar", "big"];
    do_test_comma_delimited_list_to_string_array_legal_match(&array);
    do_test_string_array_reverse_transformation_matches(&array);

    let array = ["a", "b", "c"];
    do_test_comma_delimited_list_to_string_array_legal_match(&array);
    do_test_string_array_reverse_transformation_matches(&array);

    // Test same words
    let array = ["AA", "AA", "AA", "AA", "AA"];
    do_test_comma_delimited_list_to_string_array_legal_match(&array);
    do_test_string_array_reverse_transformation_matches(&array);
}

#[test]
fn string_utils_tests__comma_delimited_list_to_string_array_single_string() {
    let s = "woeirqupoiewuropqiewuorpqiwueopriquwopeiurqopwieur";
    let array = comma_delimited_list_to_string_array(s);
    assert_eq!(
        array,
        owned(&[s]),
        "Single array entry matches input String with no delimiters"
    );
}

#[test]
fn string_utils_tests__comma_delimited_list_to_string_array_with_other_punctuation() {
    let array = ["xcvwert4456346&*.", "///", ".!", ".", ";"];
    do_test_comma_delimited_list_to_string_array_legal_match(&array);
}

#[test]
fn string_utils_tests__comma_delimited_list_to_string_array_empty_strings() {
    let array = comma_delimited_list_to_string_array("a,,b");
    assert_eq!(array, owned(&["a", "", "b"]));

    let array = ["", "", "a", ""];
    do_test_comma_delimited_list_to_string_array_legal_match(&array);
}

#[test]
fn string_utils_tests__tokenize_to_string_array_with_not_ignore_empty_tokens() {
    // Spring: tokenizeToStringArray("a,b , ,c", ",", trimTokens = true, ignoreEmptyTokens = false)
    let array = comma_delimited_list_to_string_array("a,b , ,c");
    assert_eq!(array, owned(&["a", "b", "", "c"]));
}

#[test]
fn string_utils_tests__delimited_list_to_string_array_with_comma() {
    let array = comma_delimited_list_to_string_array("a,b");
    assert_eq!(array, owned(&["a", "b"]));
}

fn get_filename(path: &str) -> Option<String> {
    ClassPathResource::embedded(path, b"").filename()
}

#[test]
fn string_utils_tests__get_filename() {
    // Spring's `getFilename(null)` -> null has no Rust counterpart (&str is never null).
    assert_eq!(get_filename("").as_deref(), Some(""));
    assert_eq!(get_filename("myfile").as_deref(), Some("myfile"));
    assert_eq!(get_filename("my/path/myfile").as_deref(), Some("myfile"));
    assert_eq!(get_filename("myfile.").as_deref(), Some("myfile."));
    assert_eq!(get_filename("mypath/myfile.").as_deref(), Some("myfile."));
    assert_eq!(get_filename("myfile.txt").as_deref(), Some("myfile.txt"));
    assert_eq!(
        get_filename("my/path/myfile.txt").as_deref(),
        Some("myfile.txt")
    );
}
