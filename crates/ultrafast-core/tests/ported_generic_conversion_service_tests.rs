//! Ported from `org.springframework.core.convert.support.GenericConversionServiceTests`
//! (cases not covered by `default_conversion_service_tests.rs`).
//!
//! `new GenericConversionService()` is `DefaultConversionService::empty()`; Spring's
//! `ConvertiblePair` is the `(source, target)` `TypeKey` pair converters are registered under.
#![allow(non_snake_case)]

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use ultrafast_core::convert::ConversionError;
use ultrafast_core::{BoxError, ConversionService, DefaultConversionService, TypeKey};

fn empty() -> DefaultConversionService {
    DefaultConversionService::empty()
}

#[allow(clippy::ptr_arg)] // the converter signature is `Fn(&S)` with S = String
fn string_to_i32(s: &String) -> Result<i32, BoxError> {
    Ok(s.trim().parse::<i32>()?)
}

#[derive(Clone, Debug, PartialEq)]
enum MyEnum {
    A,
    B,
    C,
}

impl MyEnum {
    fn code(&self) -> &'static str {
        match self {
            MyEnum::A => "1",
            MyEnum::B => "2",
            MyEnum::C => "3",
        }
    }

    fn base_code(&self) -> String {
        format!("base{}", self.code())
    }

    fn all() -> [MyEnum; 3] {
        [MyEnum::A, MyEnum::B, MyEnum::C]
    }
}

fn with_my_enum(s: &DefaultConversionService) {
    s.add_enum(&[("A", MyEnum::A), ("B", MyEnum::B), ("C", MyEnum::C)]);
}

#[derive(Clone, Debug, PartialEq)]
enum EnumWithSubclass {
    First,
}

fn hash_of<T: Hash>(t: &T) -> u64 {
    let mut h = DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

#[test]
fn generic_conversion_service_tests__source_type_is_void() {
    let s = DefaultConversionService::new();
    assert!(!s.can_convert(TypeKey::of::<()>(), TypeKey::of::<String>()));
}

#[test]
fn generic_conversion_service_tests__target_type_is_void() {
    let s = DefaultConversionService::new();
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<()>()));
}

#[test]
fn generic_conversion_service_tests__convert_wrong_type_argument() {
    let s = empty();
    s.add_converter::<String, i32, _>(string_to_i32);
    let r = s.convert_str::<i32>("BOGUS");
    assert!(matches!(r, Err(ConversionError::ConversionFailed { .. })));
}

#[test]
fn generic_conversion_service_tests__convert_object_to_primitive() {
    let s = empty();
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<bool>()));
    s.add_converter::<String, bool, _>(|v| Ok(v == "true"));
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<bool>()));
    assert_eq!(s.convert_str::<bool>("true").unwrap(), Some(true));
    let erased: &dyn ConversionService = &s;
    assert_eq!(
        erased.convert::<String, bool>(&"true".to_string()).unwrap(),
        Some(true)
    );
}

#[test]
fn generic_conversion_service_tests__convert_object_to_primitive_via_converter_factory() {
    let s = empty();
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    s.add_converter::<String, i32, _>(string_to_i32);
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    assert_eq!(s.convert_str::<i32>("3").unwrap(), Some(3));
}

#[test]
fn generic_conversion_service_tests__string_array_to_integer_array() {
    let s = empty();
    s.add_converter::<Vec<String>, Vec<i32>, _>(|v| {
        v.iter()
            .map(|x| x[1..].parse::<i32>().map_err(BoxError::from))
            .collect()
    });
    let converted = s
        .convert::<Vec<String>, Vec<i32>>(&vec!["x1".to_string(), "z3".to_string()])
        .unwrap()
        .unwrap();
    assert_eq!(converted, vec![1, 3]);
}

#[test]
fn generic_conversion_service_tests__string_to_integer_array() {
    let s = empty();
    s.add_converter::<String, Vec<i32>, _>(|v| {
        v.split(',')
            .map(|x| x[1..].parse::<i32>().map_err(BoxError::from))
            .collect()
    });
    let converted = s.convert_str::<Vec<i32>>("x1,z3").unwrap().unwrap();
    assert_eq!(converted, vec![1, 3]);
}

#[test]
fn generic_conversion_service_tests__empty_list_to_array() {
    let s = empty();
    s.add_converter::<String, i32, _>(string_to_i32);
    let list: Vec<String> = Vec::new();
    let converted = s.convert_slice::<String, String>(&list).unwrap();
    assert!(converted.is_empty());
}

#[test]
fn generic_conversion_service_tests__empty_list_to_object() {
    let s = empty();
    s.add_converter::<String, i32, _>(string_to_i32);
    let list: Vec<String> = Vec::new();
    assert_eq!(
        s.convert_slice_to_object::<String, i32>(&list).unwrap(),
        None
    );
}

#[test]
fn generic_conversion_service_tests__string_to_array_can_convert() {
    let s = empty();
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    assert!(matches!(
        s.convert_str_to_vec::<i32>("1,2"),
        Err(ConversionError::ConverterNotFound { .. })
    ));
    s.add_converter::<String, i32, _>(string_to_i32);
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    assert_eq!(s.convert_str_to_vec::<i32>("1,2").unwrap(), vec![1, 2]);
}

#[test]
fn generic_conversion_service_tests__convertible_pairs_in_set() {
    let mut set = HashSet::new();
    set.insert((TypeKey::of::<f64>(), TypeKey::of::<String>()));
    assert!(set.contains(&(TypeKey::of::<f64>(), TypeKey::of::<String>())));
}

#[test]
fn generic_conversion_service_tests__convertible_pair_equals_and_hash() {
    let pair = (TypeKey::of::<f64>(), TypeKey::of::<String>());
    let pair_equal = (TypeKey::of::<f64>(), TypeKey::of::<String>());
    assert_eq!(pair_equal, pair);
    assert_eq!(hash_of(&pair_equal), hash_of(&pair));
}

#[test]
fn generic_conversion_service_tests__convertible_pair_different_equals_and_hash() {
    let pair = (TypeKey::of::<f64>(), TypeKey::of::<String>());
    let pair_opposite = (TypeKey::of::<String>(), TypeKey::of::<f64>());
    assert_ne!(pair, pair_opposite);
    assert_ne!(hash_of(&pair), hash_of(&pair_opposite));
}

#[test]
fn generic_conversion_service_tests__subclass_of_enum_to_string() {
    let s = empty();
    s.add_enum(&[("FIRST", EnumWithSubclass::First)]);
    assert_eq!(
        s.convert::<EnumWithSubclass, String>(&EnumWithSubclass::First)
            .unwrap()
            .unwrap(),
        "FIRST"
    );
}

#[test]
fn generic_conversion_service_tests__enum_with_interface_to_string_conversion() {
    let s = empty();
    with_my_enum(&s);
    s.add_converter::<MyEnum, String, _>(|e| Ok(e.code().to_string()));
    assert_eq!(
        s.convert::<MyEnum, String>(&MyEnum::A).unwrap().unwrap(),
        "1"
    );
}

#[test]
fn generic_conversion_service_tests__string_to_enum_with_interface_conversion() {
    let s = empty();
    with_my_enum(&s);
    s.add_optional_converter::<String, MyEnum, _>(|v| {
        Ok(MyEnum::all().into_iter().find(|e| e.code() == v))
    });
    assert_eq!(s.convert_str::<MyEnum>("1").unwrap(), Some(MyEnum::A));
}

#[test]
fn generic_conversion_service_tests__string_to_enum_with_base_interface_conversion() {
    let s = empty();
    with_my_enum(&s);
    s.add_optional_converter::<String, MyEnum, _>(|v| {
        Ok(MyEnum::all().into_iter().find(|e| e.base_code() == *v))
    });
    assert_eq!(s.convert_str::<MyEnum>("base1").unwrap(), Some(MyEnum::A));
}

#[test]
fn generic_conversion_service_tests__can_convert_to_enum_does_not_throw_for_non_enum_target_type() {
    let s = empty();
    with_my_enum(&s);
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<MyEnum>()));
    assert!(s.can_convert(TypeKey::of::<i32>(), TypeKey::of::<MyEnum>()));
    assert_eq!(s.convert_str::<MyEnum>("A").unwrap(), Some(MyEnum::A));
    assert_eq!(s.convert::<i32, MyEnum>(&0).unwrap(), Some(MyEnum::A));
}

#[derive(Debug, PartialEq)]
struct Color(u32);

#[derive(Debug, PartialEq)]
struct SystemColor(u32);

#[test]
fn generic_conversion_service_tests__convert_super_target() {
    let s = empty();
    s.add_converter::<String, Color, _>(|v| {
        Ok(Color(u32::from_str_radix(v.trim_start_matches('#'), 16)?))
    });
    let r = s.convert_str::<SystemColor>("#000000");
    assert!(matches!(r, Err(ConversionError::ConverterNotFound { .. })));
}

#[test]
fn generic_conversion_service_tests__string_array_to_resource_array() {
    use ultrafast_core::{ByteArrayResource, Resource};
    let s = empty();
    s.add_converter::<Vec<String>, Vec<ByteArrayResource>, _>(|v| {
        Ok(v.iter()
            .map(|x| ByteArrayResource::with_description(Vec::new(), &x[1..]))
            .collect())
    });
    let converted = s
        .convert::<Vec<String>, Vec<ByteArrayResource>>(&vec!["x1".to_string(), "z3".to_string()])
        .unwrap()
        .unwrap();
    let mut descriptions: Vec<String> = converted.iter().map(|r| r.description()).collect();
    descriptions.sort();
    assert_eq!(
        descriptions,
        vec!["Byte array resource [1]", "Byte array resource [3]"]
    );
}
