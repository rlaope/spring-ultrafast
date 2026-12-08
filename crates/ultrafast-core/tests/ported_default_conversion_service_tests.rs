//! Ported from `org.springframework.core.convert.converter.DefaultConversionServiceTests`
//! (array, collection and custom-converter cases not covered by
//! `default_conversion_service_tests.rs`).
//!
//! Java arrays and collections map to Rust slices and `Vec`s; Spring's array/collection
//! converters map to `convert_slice`, `convert_slice_to_string`, `convert_slice_to_object` and
//! `convert_str_to_vec`.
#![allow(non_snake_case)]

use std::collections::HashSet;

use ultrafast_core::convert::ConversionError;
use ultrafast_core::{BoxError, ConversionService, DefaultConversionService, TypeKey};

fn cs() -> DefaultConversionService {
    DefaultConversionService::new()
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Foo {
    Bar,
    Baz,
}

#[derive(Debug, PartialEq)]
struct Color(u32);

impl Color {
    const WHITE: Color = Color(0xffffff);
    const BLACK: Color = Color(0x000000);
}

#[allow(clippy::ptr_arg)] // the converter signature is `Fn(&S)` with S = String
fn color_converter(s: &String) -> Result<Color, BoxError> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    Ok(Color(u32::from_str_radix(hex, 16)?))
}

#[derive(Debug, PartialEq)]
struct ListWrapper {
    list: Vec<String>,
}

struct TestEntity;

struct Ssn;

#[test]
fn default_conversion_service_tests__string_to_enum_set() {
    let s = cs();
    s.add_enum(&[("BAR", Foo::Bar), ("BAZ", Foo::Baz)]);
    let set: HashSet<Foo> = s
        .convert_str_to_vec::<Foo>("BAR")
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!(set, HashSet::from([Foo::Bar]));
}

#[test]
fn default_conversion_service_tests__convert_array_to_collection_interface() {
    let result = cs()
        .convert_slice::<String, String>(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_array_to_list_interface() {
    let result = cs()
        .convert_slice::<String, String>(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_array_to_collection_generic_type_conversion() {
    let result = cs()
        .convert_slice::<String, i32>(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__spr7766() {
    let s = cs();
    s.add_converter::<String, Color, _>(color_converter);
    let colors = s
        .convert_slice::<String, Color>(&strings(&["ffffff", "#000000"]))
        .unwrap();
    assert_eq!(colors, vec![Color::WHITE, Color::BLACK]);
}

#[test]
fn default_conversion_service_tests__convert_array_to_collection_impl() {
    let result: Vec<String> = cs()
        .convert_slice::<String, String>(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_array_to_string() {
    let result = cs()
        .convert_slice_to_string(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, "1,2,3");
}

#[test]
fn default_conversion_service_tests__convert_empty_array_to_string() {
    let result = cs().convert_slice_to_string::<String>(&[]).unwrap();
    assert!(result.is_empty());
}

#[test]
fn default_conversion_service_tests__convert_string_to_array() {
    let result = cs().convert_str_to_vec::<String>("1,2,3").unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_string_to_primitive_array_with_element_conversion() {
    let result = cs().convert_str_to_vec::<i32>("1,2,3").unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_array_to_object() {
    let result = cs().convert_slice_to_object::<i64, i64>(&[3]).unwrap();
    assert_eq!(result, Some(3));
}

#[test]
fn default_conversion_service_tests__convert_array_to_object_with_element_conversion() {
    let result = cs()
        .convert_slice_to_object::<String, i32>(&strings(&["3"]))
        .unwrap();
    assert_eq!(result, Some(3));
}

#[test]
fn default_conversion_service_tests__convert_collection_to_array() {
    let list = strings(&["1", "2", "3"]);
    let result = cs().convert_slice::<String, String>(&list).unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_collection_to_array_with_element_conversion() {
    let list = strings(&["1", "2", "3"]);
    let result = cs().convert_slice::<String, i32>(&list).unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_collection_to_string() {
    let list = strings(&["foo", "bar"]);
    assert_eq!(cs().convert_slice_to_string(&list).unwrap(), "foo,bar");
}

#[test]
fn default_conversion_service_tests__convert_string_to_collection() {
    let result = cs().convert_str_to_vec::<String>("1,2,3").unwrap();
    assert_eq!(result, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_empty_string_to_collection() {
    let result = cs().convert_str_to_vec::<String>("").unwrap();
    assert!(result.is_empty());
}

#[test]
fn default_conversion_service_tests__convert_collection_to_object() {
    let result = cs().convert_slice_to_object::<i64, i64>(&[3]).unwrap();
    assert_eq!(result, Some(3));
}

#[test]
fn default_conversion_service_tests__convert_collection_to_object_with_custom_converter() {
    let s = cs();
    s.add_converter::<Vec<String>, ListWrapper, _>(|l| Ok(ListWrapper { list: l.clone() }));
    let source = strings(&["A", "B"]);
    let result = s
        .convert::<Vec<String>, ListWrapper>(&source)
        .unwrap()
        .unwrap();
    assert_eq!(result.list, source);
}

#[test]
fn default_conversion_service_tests__convert_string_array_to_int_array() {
    let result = cs()
        .convert_slice::<String, i32>(&strings(&["1", "2", "3"]))
        .unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_integer_array_to_integer_array() {
    let result = cs().convert_slice::<i32, i32>(&[1, 2, 3]).unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_integer_array_to_int_array() {
    let result = cs().convert_slice::<i32, i32>(&[1, 2, 3]).unwrap();
    assert_eq!(result, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_int_array_to_integer_array() {
    let result = cs().convert_slice::<i32, i32>(&[1, 2]).unwrap();
    assert_eq!(result, vec![1, 2]);
}

#[test]
fn default_conversion_service_tests__convert_int_array_to_primitive_float_array() {
    let result = cs().convert_slice::<i32, f32>(&[1, 2]).unwrap();
    assert_eq!(result, vec![1.0f32, 2.0f32]);
}

#[test]
fn default_conversion_service_tests__convert_primitive_byte_array_to_byte_wrapper_array() {
    let result = cs().convert_slice::<i8, i8>(&[1, 2, 3]).unwrap();
    assert_eq!(result, vec![1i8, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_list_of_string_to_string() {
    let list = strings(&["Foo", "Bar"]);
    assert_eq!(cs().convert_slice_to_string(&list).unwrap(), "Foo,Bar");
}

#[test]
fn default_conversion_service_tests__convert_collection_to_collection() {
    // Spring uses a LinkedHashSet source; iteration order is insertion order.
    let foo = strings(&["1", "2", "3"]);
    let bar = cs().convert_slice::<String, i32>(&foo).unwrap();
    assert_eq!(bar, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__convert_collection_to_collection_not_generic() {
    let foo = strings(&["1", "2", "3"]);
    let bar = cs().convert_slice::<String, String>(&foo).unwrap();
    assert_eq!(bar, vec!["1", "2", "3"]);
}

#[test]
fn default_conversion_service_tests__convert_collection_to_collection_special_case_source_impl() {
    // Spring converts `LinkedHashMap#values()`, which keeps insertion order.
    let map: Vec<(String, String)> = vec![
        ("1".into(), "1".into()),
        ("2".into(), "2".into()),
        ("3".into(), "3".into()),
    ];
    let values: Vec<String> = map.into_iter().map(|(_, v)| v).collect();
    let bar = cs().convert_slice::<String, i32>(&values).unwrap();
    assert_eq!(bar, vec![1, 2, 3]);
}

#[test]
fn default_conversion_service_tests__collection() {
    let strings = strings(&["3", "9"]);
    let integers = cs().convert_slice::<String, i32>(&strings).unwrap();
    assert_eq!(integers, vec![3, 9]);
}

#[test]
fn default_conversion_service_tests__convert_hash_map_values_to_list() {
    let hash_map: Vec<(&str, i32)> = vec![("1", 1), ("2", 2)];
    let values: Vec<i32> = hash_map.iter().map(|(_, v)| *v).collect();
    let converted = cs().convert_slice::<i32, i32>(&values).unwrap();
    assert_eq!(converted, vec![1, 2]);
}

#[test]
fn default_conversion_service_tests__convert_object_to_string_not_supported() {
    assert!(!cs().can_convert(TypeKey::of::<TestEntity>(), TypeKey::of::<String>()));
}

#[test]
fn default_conversion_service_tests__convert_object_to_object_no_value_of_method_or_constructor() {
    let r = cs().convert::<i64, Ssn>(&3);
    assert!(matches!(r, Err(ConversionError::ConverterNotFound { .. })));
}

#[test]
fn default_conversion_service_tests__convert_char_array_to_string() {
    let converted = cs().convert_slice_to_string(&['a', 'b', 'c']).unwrap();
    assert_eq!(converted, "a,b,c");
}

#[test]
fn default_conversion_service_tests__convert_string_to_char_array() {
    let converted = cs().convert_str_to_vec::<char>("a,b,c").unwrap();
    assert_eq!(converted, vec!['a', 'b', 'c']);
}

#[test]
fn default_conversion_service_tests__convert_string_to_custom_char_array() {
    let s = cs();
    s.add_converter::<String, Vec<char>, _>(|s| Ok(s.chars().collect()));
    let converted = s.convert_str::<Vec<char>>("abc").unwrap().unwrap();
    assert_eq!(converted, vec!['a', 'b', 'c']);
}

#[test]
fn default_conversion_service_tests__convert_cannot_optimize_array() {
    let s = cs();
    s.add_converter::<i8, i8, _>(|b| Ok(b + 1));
    let byte_array: [i8; 3] = [1, 2, 3];
    let converted = s.convert_slice::<i8, i8>(&byte_array).unwrap();
    assert_ne!(converted, byte_array.to_vec());
    assert_eq!(converted, vec![2, 3, 4]);
}
