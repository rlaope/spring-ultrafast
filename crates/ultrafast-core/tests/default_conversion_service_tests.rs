//! Ported from `org.springframework.core.convert.converter.DefaultConversionServiceTests`
//! and `org.springframework.core.convert.support.GenericConversionServiceTests`.
#![allow(non_snake_case)]

use std::time::Duration;

use ultrafast_core::convert::ConversionError;
use ultrafast_core::{ConversionService, DefaultConversionService, TypeKey};

fn cs() -> DefaultConversionService {
    DefaultConversionService::new()
}

fn is_failed<T: std::fmt::Debug>(r: Result<T, ConversionError>) -> bool {
    matches!(r, Err(ConversionError::ConversionFailed { .. }))
}

#[derive(Clone, Debug, PartialEq)]
enum Foo {
    Bar,
    Baz,
}

fn with_foo() -> DefaultConversionService {
    let s = cs();
    s.add_enum(&[("BAR", Foo::Bar), ("BAZ", Foo::Baz)]);
    s
}

#[test]
fn default_conversion_service_tests__string_to_character() {
    assert_eq!(cs().convert_str::<char>("1").unwrap(), Some('1'));
}

#[test]
fn default_conversion_service_tests__string_to_character_empty_string() {
    assert_eq!(cs().convert_str::<char>("").unwrap(), None);
}

#[test]
fn default_conversion_service_tests__string_to_character_invalid_string() {
    assert!(is_failed(cs().convert_str::<char>("invalid")));
}

#[test]
fn default_conversion_service_tests__character_to_string() {
    assert_eq!(cs().convert::<char, String>(&'3').unwrap().unwrap(), "3");
}

#[test]
fn default_conversion_service_tests__string_to_boolean_true() {
    for v in ["true", "on", "yes", "1", "TRUE", "ON", "YES"] {
        assert_eq!(cs().convert_str::<bool>(v).unwrap(), Some(true), "{v}");
    }
}

#[test]
fn default_conversion_service_tests__string_to_boolean_false() {
    for v in ["false", "off", "no", "0", "FALSE", "OFF", "NO"] {
        assert_eq!(cs().convert_str::<bool>(v).unwrap(), Some(false), "{v}");
    }
}

#[test]
fn default_conversion_service_tests__string_to_boolean_empty_string() {
    assert_eq!(cs().convert_str::<bool>("").unwrap(), None);
}

#[test]
fn default_conversion_service_tests__string_to_boolean_invalid_string() {
    assert!(is_failed(cs().convert_str::<bool>("invalid")));
}

#[test]
fn default_conversion_service_tests__boolean_to_string() {
    assert_eq!(
        cs().convert::<bool, String>(&true).unwrap().unwrap(),
        "true"
    );
}

#[test]
fn default_conversion_service_tests__string_to_byte() {
    assert_eq!(cs().convert_str::<i8>("1").unwrap(), Some(1));
}

#[test]
fn default_conversion_service_tests__byte_to_string() {
    assert_eq!(cs().convert::<i8, String>(&65).unwrap().unwrap(), "65");
}

#[test]
fn default_conversion_service_tests__string_to_short() {
    assert_eq!(cs().convert_str::<i16>("1").unwrap(), Some(1));
}

#[test]
fn default_conversion_service_tests__short_to_string() {
    assert_eq!(cs().convert::<i16, String>(&3).unwrap().unwrap(), "3");
}

#[test]
fn default_conversion_service_tests__string_to_integer() {
    assert_eq!(cs().convert_str::<i32>("1").unwrap(), Some(1));
}

#[test]
fn default_conversion_service_tests__integer_to_string() {
    assert_eq!(cs().convert::<i32, String>(&3).unwrap().unwrap(), "3");
}

#[test]
fn default_conversion_service_tests__string_to_long() {
    assert_eq!(cs().convert_str::<i64>("1").unwrap(), Some(1));
}

#[test]
fn default_conversion_service_tests__long_to_string() {
    assert_eq!(cs().convert::<i64, String>(&3).unwrap().unwrap(), "3");
}

#[test]
fn default_conversion_service_tests__string_to_float() {
    assert_eq!(cs().convert_str::<f32>("1.0").unwrap(), Some(1.0));
}

#[test]
fn default_conversion_service_tests__float_to_string() {
    assert_eq!(cs().convert::<f32, String>(&1.0).unwrap().unwrap(), "1.0");
}

#[test]
fn default_conversion_service_tests__string_to_double() {
    assert_eq!(cs().convert_str::<f64>("1.0").unwrap(), Some(1.0));
}

#[test]
fn default_conversion_service_tests__double_to_string() {
    assert_eq!(cs().convert::<f64, String>(&1.0).unwrap().unwrap(), "1.0");
}

#[test]
fn default_conversion_service_tests__string_to_big_integer() {
    assert_eq!(cs().convert_str::<i128>("1").unwrap(), Some(1));
}

#[test]
fn default_conversion_service_tests__big_integer_to_string() {
    assert_eq!(cs().convert::<i128, String>(&100).unwrap().unwrap(), "100");
}

#[test]
fn default_conversion_service_tests__string_to_number_empty_string() {
    assert_eq!(cs().convert_str::<i64>("").unwrap(), None);
    assert_eq!(cs().convert_str::<f64>("").unwrap(), None);
}

#[test]
fn default_conversion_service_tests__string_to_enum() {
    assert_eq!(
        with_foo().convert_str::<Foo>("BAR").unwrap(),
        Some(Foo::Bar)
    );
}

#[test]
fn default_conversion_service_tests__string_to_enum_empty_string() {
    assert_eq!(with_foo().convert_str::<Foo>("").unwrap(), None);
}

#[test]
fn default_conversion_service_tests__enum_to_string() {
    assert_eq!(
        with_foo()
            .convert::<Foo, String>(&Foo::Bar)
            .unwrap()
            .unwrap(),
        "BAR"
    );
}

#[test]
fn default_conversion_service_tests__integer_to_enum() {
    assert_eq!(with_foo().convert::<i32, Foo>(&0).unwrap(), Some(Foo::Bar));
}

#[test]
fn default_conversion_service_tests__enum_to_integer() {
    assert_eq!(with_foo().convert::<Foo, i32>(&Foo::Bar).unwrap(), Some(0));
}

#[test]
fn default_conversion_service_tests__string_to_string() {
    assert_eq!(cs().convert_str::<String>("test").unwrap().unwrap(), "test");
}

#[test]
fn default_conversion_service_tests__number_to_number() {
    assert_eq!(cs().convert::<i32, i64>(&1).unwrap(), Some(1i64));
}

/// Not a Spring test: narrowing a number that does not fit fails (Spring's
/// `NumberUtils.convertNumberToTargetClass` overflow check).
#[test]
fn number_overflow_fails() {
    assert!(is_failed(cs().convert::<i32, u8>(&1000)));
}

#[test]
fn default_conversion_service_tests__number_to_character() {
    assert_eq!(cs().convert::<i32, char>(&65).unwrap(), Some('A'));
}

#[test]
fn default_conversion_service_tests__character_to_number() {
    assert_eq!(cs().convert::<char, i32>(&'A').unwrap(), Some(65));
}

#[test]
fn default_conversion_service_tests__convert_string_to_array_with_element_conversion() {
    assert_eq!(
        cs().convert_str_to_vec::<i32>("1,2,3").unwrap(),
        vec![1, 2, 3]
    );
}

#[test]
fn default_conversion_service_tests__convert_empty_string_to_array() {
    assert!(cs().convert_str_to_vec::<String>("").unwrap().is_empty());
}

#[test]
fn default_conversion_service_tests__convert_string_to_collection_with_element_conversion() {
    assert_eq!(
        cs().convert_str_to_vec::<i32>("1, 2, 3").unwrap(),
        vec![1, 2, 3]
    );
}

#[test]
fn default_conversion_service_tests__convert_array_to_string_with_element_conversion() {
    assert_eq!(cs().convert_slice_to_string(&[1, 2, 3]).unwrap(), "1,2,3");
}

#[test]
fn default_conversion_service_tests__convert_collection_to_string_with_element_conversion() {
    assert_eq!(cs().convert_slice_to_string(&[3, 5]).unwrap(), "3,5");
}

#[test]
fn default_conversion_service_tests__convert_string_array_to_integer_array() {
    let src = ["1".to_string(), "2".to_string(), "3".to_string()];
    assert_eq!(
        cs().convert_slice::<String, i32>(&src).unwrap(),
        vec![1, 2, 3]
    );
}

#[test]
fn default_conversion_service_tests__convert_int_array_to_string_array() {
    assert_eq!(
        cs().convert_slice::<i32, String>(&[1, 2, 3]).unwrap(),
        vec!["1", "2", "3"]
    );
}

#[test]
fn default_conversion_service_tests__convert_int_array_to_float_array() {
    assert_eq!(
        cs().convert_slice::<i32, f32>(&[1, 2, 3]).unwrap(),
        vec![1.0f32, 2.0, 3.0]
    );
}

#[test]
fn default_conversion_service_tests__convert_collection_to_object_with_element_conversion() {
    assert_eq!(
        cs().convert_slice_to_object::<String, i32>(&["3".to_string()])
            .unwrap(),
        Some(3)
    );
}

#[test]
fn generic_conversion_service_tests__can_convert() {
    let s = DefaultConversionService::empty();
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    s.add_converter::<String, i32, _>(|v| Ok(v.parse::<i32>()?));
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
}

#[test]
fn generic_conversion_service_tests__convert() {
    let s = DefaultConversionService::empty();
    s.add_converter::<String, i32, _>(|v| Ok(v.parse::<i32>()?));
    assert_eq!(s.convert_str::<i32>("3").unwrap(), Some(3));
}

#[test]
fn generic_conversion_service_tests__converter_not_found() {
    let s = DefaultConversionService::empty();
    let err = s.convert_str::<i32>("3").unwrap_err();
    assert!(matches!(err, ConversionError::ConverterNotFound { .. }));
    assert!(err.to_string().starts_with("ConverterNotFoundException"));
}

#[test]
fn generic_conversion_service_tests__remove_convertible() {
    let s = DefaultConversionService::new();
    assert!(s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
    s.remove_convertible(TypeKey::of::<String>(), TypeKey::of::<i32>());
    assert!(!s.can_convert(TypeKey::of::<String>(), TypeKey::of::<i32>()));
}

#[test]
fn generic_conversion_service_tests__enum_to_string_conversion() {
    assert_eq!(
        with_foo()
            .convert::<Foo, String>(&Foo::Baz)
            .unwrap()
            .unwrap(),
        "BAZ"
    );
}

#[test]
fn generic_conversion_service_tests__string_to_string() {
    let s = DefaultConversionService::new();
    let out: Option<String> = (&s as &dyn ConversionService)
        .convert(&"hello".to_string())
        .unwrap();
    assert_eq!(out.unwrap(), "hello");
}

/// Not a Spring test: the duration format used by `@Value` injection (Spring Boot style).
#[test]
fn duration_conversion() {
    let s = cs();
    assert_eq!(
        s.convert_str::<Duration>("10s").unwrap(),
        Some(Duration::from_secs(10))
    );
    assert_eq!(
        s.convert_str::<Duration>("PT1M").unwrap(),
        Some(Duration::from_secs(60))
    );
    assert_eq!(
        s.convert_str::<Duration>("250").unwrap(),
        Some(Duration::from_millis(250))
    );
    assert!(is_failed(s.convert_str::<Duration>("ten")));
}
