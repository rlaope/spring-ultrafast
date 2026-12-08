//! Ported from `org.springframework.core.convert.support.CollectionToCollectionConverterTests`.
//!
//! `CollectionToCollectionConverter` is `DefaultConversionService::convert_slice` (element-wise
//! conversion into a new `Vec`); `new GenericConversionService()` is
//! `DefaultConversionService::empty()`. `Vector`/`ArrayList` are both `Vec`.
#![allow(non_snake_case)]

use ultrafast_core::convert::ConversionError;
use ultrafast_core::{BoxError, DefaultConversionService};

#[allow(clippy::ptr_arg)] // the converter signature is `Fn(&S)` with S = String
fn string_to_i32(s: &String) -> Result<i32, BoxError> {
    Ok(s.parse::<i32>()?)
}

#[test]
fn collection_to_collection_converter_tests__scalar_list() {
    let s = DefaultConversionService::empty();
    let list = vec!["9".to_string(), "37".to_string()];
    // Without an element converter the conversion fails on the missing String -> Integer
    // converter (Spring: ConversionFailedException caused by ConverterNotFoundException).
    let r = s.convert_slice::<String, i32>(&list);
    assert!(matches!(r, Err(ConversionError::ConverterNotFound { .. })));
    s.add_converter::<String, i32, _>(string_to_i32);
    let result = s.convert_slice::<String, i32>(&list).unwrap();
    assert_eq!(result, vec![9, 37]);
}

#[test]
fn collection_to_collection_converter_tests__empty_list_to_list() {
    let s = DefaultConversionService::empty();
    s.add_converter::<String, i32, _>(string_to_i32);
    let list: Vec<String> = Vec::new();
    let result = s.convert_slice::<String, String>(&list);
    // An empty source needs no element converter.
    assert_eq!(result.unwrap(), list);
}

#[test]
fn collection_to_collection_converter_tests__empty_list_to_list_different_target_type() {
    let s = DefaultConversionService::empty();
    s.add_converter::<String, i32, _>(string_to_i32);
    let list: Vec<String> = Vec::new();
    let result: Vec<i32> = s.convert_slice::<String, i32>(&list).unwrap();
    assert!(result.is_empty());
}

#[test]
fn collection_to_collection_converter_tests__convert_empty_vector_should_return_empty_array_list() {
    let s = DefaultConversionService::empty();
    let vector: Vec<String> = Vec::new();
    let converted: Vec<String> = s.convert_slice::<String, String>(&vector).unwrap();
    assert!(converted.is_empty());
}

#[test]
fn collection_to_collection_converter_tests__convert_non_empty_vector_should_return_non_empty_array_list()
 {
    let s = DefaultConversionService::new();
    let vector = vec!["Element".to_string()];
    let converted: Vec<String> = s.convert_slice::<String, String>(&vector).unwrap();
    assert_eq!(converted, vec!["Element"]);
}
