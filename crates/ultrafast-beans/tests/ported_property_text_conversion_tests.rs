//! Ported from `org.springframework.beans.propertyeditors.PropertiesEditorTests`,
//! `StringArrayPropertyEditorTests` and the text-conversion cases of `CustomEditorTests`.
//!
//! ultrafast has no `java.beans.PropertyEditor`s; the same text conversions live in
//! `ultrafast_core`: `env::parse_properties` (`java.util.Properties` text, what
//! `PropertiesEditor#setAsText` loads) and `DefaultConversionService` (`StringToBoolean`,
//! `StringToNumber`, `StringToCharacter`, `StringToArray`, the converters Spring's default
//! editors mirror). An empty source converts to `None` (Spring: `allowEmpty` -> `null`).
#![allow(non_snake_case)]

use ultrafast_core::DefaultConversionService;
use ultrafast_core::env::parse_properties;

fn get<'a>(p: &'a [(String, String)], key: &str) -> Option<&'a str> {
    p.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

// ------------------------------------------------------------------ PropertiesEditorTests

#[test]
fn properties_editor_tests__one_property() {
    let p = parse_properties("foo=bar");
    assert_eq!(p.len(), 1, "contains one entry");
    assert_eq!(get(&p, "foo"), Some("bar"));
}

#[test]
fn properties_editor_tests__two_properties() {
    let p = parse_properties("foo=bar with whitespace\nme=mi");
    assert_eq!(p.len(), 2);
    assert_eq!(get(&p, "foo"), Some("bar with whitespace"));
    assert_eq!(get(&p, "me"), Some("mi"));
}

#[test]
fn properties_editor_tests__handles_equals_in_value() {
    let p = parse_properties("foo=bar\nme=mi\nx=y=z");
    assert_eq!(p.len(), 3);
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "me"), Some("mi"));
    assert_eq!(get(&p, "x"), Some("y=z"));
}

#[test]
fn properties_editor_tests__handles_empty_property() {
    let p = parse_properties("foo=bar\nme=mi\nx=");
    assert_eq!(p.len(), 3);
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "me"), Some("mi"));
    assert_eq!(get(&p, "x"), Some(""));
}

#[test]
fn properties_editor_tests__handles_empty_property_without_equals() {
    let p = parse_properties("foo\nme=mi\nx=x");
    assert_eq!(p.len(), 3);
    assert_eq!(get(&p, "foo"), Some(""));
    assert_eq!(get(&p, "me"), Some("mi"));
}

#[test]
fn properties_editor_tests__ignores_comment_lines_and_empty_lines() {
    let p = parse_properties(
        "#Ignore this comment\nfoo=bar\n#Another=comment more junk /\nme=mi\nx=x\n\n",
    );
    assert_eq!(p.len(), 3);
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "me"), Some("mi"));
}

#[test]
fn properties_editor_tests__ignores_leading_spaces_and_tabs() {
    let p = parse_properties(
        "    #Ignore this comment\n\t\tfoo=bar\n\t#Another comment more junk \n me=mi\nx=x\n\n",
    );
    assert_eq!(get(&p, "foo"), Some("bar"));
    assert_eq!(get(&p, "me"), Some("mi"));
    assert_eq!(p.len(), 3);
}

#[test]
fn properties_editor_tests__empty_string() {
    assert!(parse_properties("").is_empty());
}

// ------------------------------------------------------------------ StringArrayPropertyEditorTests

fn cs() -> DefaultConversionService {
    DefaultConversionService::new()
}

fn assert_trimmed_elements(v: &[String]) {
    assert_eq!(v, ["0", "1", "2"]);
}

#[test]
fn string_array_property_editor_tests__with_default_separator() {
    let cs = cs();
    let v = cs.convert_str_to_vec::<String>("0,1,2").unwrap();
    assert_trimmed_elements(&v);
    assert_eq!(cs.convert_slice_to_string(&v).unwrap(), "0,1,2");
}

#[test]
fn string_array_property_editor_tests__trim_by_default() {
    let cs = cs();
    let v = cs.convert_str_to_vec::<String>(" 0,1 , 2 ").unwrap();
    assert_trimmed_elements(&v);
    assert_eq!(cs.convert_slice_to_string(&v).unwrap(), "0,1,2");
}

#[test]
fn string_array_property_editor_tests__with_empty_array() {
    assert!(cs().convert_str_to_vec::<String>("").unwrap().is_empty());
}

// ------------------------------------------------------------------ CustomEditorTests

fn boolean(cs: &DefaultConversionService, s: &str) -> Option<bool> {
    cs.convert_str::<bool>(s).unwrap()
}

#[test]
fn custom_editor_tests__default_boolean_editor_for_primitive_type() {
    let cs = cs();
    for (text, expected) in [
        ("true", true),
        ("false", false),
        ("  true  ", true),
        ("  false  ", false),
        ("on", true),
        ("off", false),
        ("yes", true),
        ("no", false),
        ("1", true),
        ("0", false),
    ] {
        assert_eq!(boolean(&cs, text), Some(expected), "{text:?}");
    }
    assert!(cs.convert_str::<bool>("argh").is_err());
}

#[test]
fn custom_editor_tests__default_boolean_editor_for_wrapper_type() {
    let cs = cs();
    for (text, expected) in [
        ("true", Some(true)),
        ("false", Some(false)),
        ("on", Some(true)),
        ("off", Some(false)),
        ("yes", Some(true)),
        ("no", Some(false)),
        ("1", Some(true)),
        ("0", Some(false)),
        ("", None),
    ] {
        assert_eq!(boolean(&cs, text), expected, "{text:?}");
    }
}

#[test]
fn custom_editor_tests__custom_boolean_editor_with_allow_empty() {
    let cs = cs();
    assert_eq!(boolean(&cs, "true"), Some(true));
    assert_eq!(boolean(&cs, "false"), Some(false));
    assert_eq!(boolean(&cs, "on"), Some(true));
    assert_eq!(boolean(&cs, "off"), Some(false));
    assert_eq!(boolean(&cs, "yes"), Some(true));
    assert_eq!(boolean(&cs, "no"), Some(false));
    assert_eq!(boolean(&cs, "1"), Some(true));
    assert_eq!(boolean(&cs, "0"), Some(false));
    assert_eq!(boolean(&cs, ""), None);
}

#[test]
fn custom_editor_tests__custom_boolean_editor_with_empty_as_null() {
    let cs = cs();
    assert_eq!(boolean(&cs, "true"), Some(true));
    assert_eq!(
        cs.convert::<bool, String>(&true).unwrap().as_deref(),
        Some("true")
    );
    assert_eq!(boolean(&cs, "false"), Some(false));
    assert_eq!(
        cs.convert::<bool, String>(&false).unwrap().as_deref(),
        Some("false")
    );
}

#[test]
fn custom_editor_tests__default_number_editor() {
    let cs = cs();
    assert_eq!(cs.convert_str::<i16>("1").unwrap(), Some(1));
    assert_eq!(cs.convert_str::<i32>("7").unwrap(), Some(7));
    assert_eq!(cs.convert_str::<i64>("5").unwrap(), Some(5));
    assert_eq!(cs.convert_str::<i128>("3").unwrap(), Some(3));
    assert_eq!(cs.convert_str::<f32>("7.1").unwrap(), Some(7.1f32));
    assert_eq!(cs.convert_str::<f64>("5.1").unwrap(), Some(5.1));
    assert_eq!(cs.convert_str::<f64>("6.1").unwrap(), Some(6.1));
}

#[test]
fn custom_editor_tests__custom_number_editor() {
    let cs = cs();
    assert_eq!(cs.convert_str::<i32>("5").unwrap(), Some(5));
    assert_eq!(cs.convert::<i32, String>(&5).unwrap().as_deref(), Some("5"));
}

#[test]
fn custom_editor_tests__custom_number_editor_with_hex() {
    assert_eq!(cs().convert_str::<i32>("0x40").unwrap(), Some(64));
}

#[test]
fn custom_editor_tests__custom_number_editor_with_empty_as_null() {
    let cs = cs();
    assert_eq!(cs.convert_str::<i32>("5").unwrap(), Some(5));
    assert_eq!(cs.convert_str::<i32>("").unwrap(), None);
}

#[test]
fn custom_editor_tests__parse_short_greater_than_max_value_without_number_format() {
    let too_big = (i16::MAX as i32 + 1).to_string();
    assert!(cs().convert_str::<i16>(&too_big).is_err());
}

#[test]
fn custom_editor_tests__character_editor_with_allow_empty() {
    let cs = cs();
    assert_eq!(cs.convert_str::<char>("c").unwrap(), Some('c'));
    assert_eq!(cs.convert_str::<char>("\u{0041}").unwrap(), Some('A'));
    assert_eq!(cs.convert_str::<char>(" ").unwrap(), Some(' '));
    assert_eq!(cs.convert_str::<char>("").unwrap(), None);
}

#[test]
fn custom_editor_tests__character_editor_set_as_text_with_string_longer_than_one_character() {
    assert!(cs().convert_str::<char>("ColdWaterCanyon").is_err());
}
