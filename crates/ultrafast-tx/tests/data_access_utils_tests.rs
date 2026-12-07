#![allow(non_snake_case)]
//! Port of Spring's `DataAccessUtilsTests` (spring-tx, `org.springframework.dao.support`).
//! Java's `null` element is `None` in an `Option` collection.

use ultrafast_tx::dao::PersistenceExceptionTranslator;
use ultrafast_tx::{DataAccessError, DataAccessUtils as U};

fn size(e: DataAccessError, expected: usize, actual: Option<usize>) {
    assert!(e.is_a("IncorrectResultSizeDataAccessException"), "{e}");
    assert_eq!(e.expected_size(), Some(expected), "expected size");
    if let Some(a) = actual {
        assert_eq!(e.actual_size(), Some(a), "actual size");
    }
}

#[test]
fn data_access_utils_tests__with_empty_collection() {
    let col: Vec<String> = vec![];
    assert_eq!(U::unique_result(&col).unwrap(), None);
    assert_eq!(U::single_result(&col).unwrap(), None);
    assert_eq!(U::single_result_iter(col.iter().cloned()).unwrap(), None);
    assert_eq!(U::optional_result(&col).unwrap(), None);
    assert_eq!(U::optional_result_iter(col.iter().cloned()).unwrap(), None);
    size(U::required_single_result(&col).unwrap_err(), 1, Some(0));
    size(U::required_unique_result(&col).unwrap_err(), 1, Some(0));
    size(U::string_result(&col).unwrap_err(), 1, Some(0));
    let ints: Vec<i32> = vec![];
    size(U::int_result(&ints).unwrap_err(), 1, Some(0));
    size(U::long_result(&ints).unwrap_err(), 1, Some(0));
}

#[test]
fn data_access_utils_tests__with_too_large_collection() {
    let col = vec!["test1".to_string(), "test2".to_string()];
    size(U::unique_result(&col).unwrap_err(), 1, Some(2));
    size(U::required_unique_result(&col).unwrap_err(), 1, Some(2));
    size(U::string_result(&col).unwrap_err(), 1, Some(2));
    size(U::required_single_result(&col).unwrap_err(), 1, Some(2));
    size(U::single_result(&col).unwrap_err(), 1, Some(2));
    size(
        U::single_result_iter(col.iter().cloned()).unwrap_err(),
        1,
        None,
    );
    size(U::optional_result(&col).unwrap_err(), 1, Some(2));
    size(
        U::optional_result_iter(col.iter().cloned()).unwrap_err(),
        1,
        None,
    );
    let ints = vec![1, 2];
    size(U::int_result(&ints).unwrap_err(), 1, Some(2));
    size(U::long_result(&ints).unwrap_err(), 1, Some(2));
}

#[test]
fn data_access_utils_tests__with_null_value_in_collection() {
    let col: Vec<Option<String>> = vec![None];
    assert_eq!(U::unique_result(&col).unwrap(), None);
    assert_eq!(U::single_result(&col).unwrap(), None);
    assert_eq!(U::single_result_iter(col.iter().cloned()).unwrap(), None);
    assert_eq!(U::optional_result(&col).unwrap(), None);
    let tm = |e: DataAccessError| assert!(e.is_a("TypeMismatchDataAccessException"), "{e}");
    tm(U::required_single_result(&col).unwrap_err());
    tm(U::required_unique_result(&col).unwrap_err());
    tm(U::string_result(&col).unwrap_err());
    let ints: Vec<Option<i32>> = vec![None];
    tm(U::int_result(&ints).unwrap_err());
    tm(U::long_result(&ints).unwrap_err());
}

#[test]
fn data_access_utils_tests__with_integer() {
    let col = vec![5i32];
    assert_eq!(U::unique_result(&col).unwrap(), Some(5));
    assert_eq!(U::required_unique_result(&col).unwrap(), 5);
    assert_eq!(U::string_result(&col).unwrap(), "5");
    assert_eq!(U::int_result(&col).unwrap(), 5);
    assert_eq!(U::long_result(&col).unwrap(), 5);
    assert_eq!(U::required_single_result(&col).unwrap(), 5);
    assert_eq!(U::single_result(&col).unwrap(), Some(5));
    assert_eq!(U::single_result_iter(col.iter().cloned()).unwrap(), Some(5));
    assert_eq!(U::optional_result(&col).unwrap(), Some(5));
    assert_eq!(
        U::optional_result_iter(col.iter().cloned()).unwrap(),
        Some(5)
    );
}

#[test]
fn data_access_utils_tests__with_same_integer_instance_twice() {
    let col = vec![5i32, 5];
    assert_eq!(U::unique_result(&col).unwrap(), Some(5));
    assert_eq!(U::required_unique_result(&col).unwrap(), 5);
    assert_eq!(U::string_result(&col).unwrap(), "5");
    assert_eq!(U::int_result(&col).unwrap(), 5);
    assert_eq!(U::long_result(&col).unwrap(), 5);
}

#[test]
fn data_access_utils_tests__with_long() {
    let col = vec![5i64];
    assert_eq!(U::unique_result(&col).unwrap(), Some(5));
    assert_eq!(U::required_unique_result(&col).unwrap(), 5);
    assert_eq!(U::string_result(&col).unwrap(), "5");
    assert_eq!(U::int_result(&col).unwrap(), 5);
    assert_eq!(U::long_result(&col).unwrap(), 5);
    assert_eq!(U::required_single_result(&col).unwrap(), 5);
    assert_eq!(U::single_result(&col).unwrap(), Some(5));
    assert_eq!(U::optional_result(&col).unwrap(), Some(5));
}

#[test]
fn data_access_utils_tests__with_string() {
    let col = vec!["test1".to_string()];
    assert_eq!(U::unique_result(&col).unwrap().as_deref(), Some("test1"));
    assert_eq!(U::required_unique_result(&col).unwrap(), "test1");
    assert_eq!(U::string_result(&col).unwrap(), "test1");
    assert_eq!(U::required_single_result(&col).unwrap(), "test1");
    assert_eq!(U::single_result(&col).unwrap().as_deref(), Some("test1"));
    assert_eq!(U::optional_result(&col).unwrap().as_deref(), Some("test1"));
    assert!(
        U::int_result(&col)
            .unwrap_err()
            .is_a("TypeMismatchDataAccessException")
    );
    assert!(
        U::long_result(&col)
            .unwrap_err()
            .is_a("TypeMismatchDataAccessException")
    );
}

struct MapTranslator(Vec<(&'static str, DataAccessError)>);
impl PersistenceExceptionTranslator<String> for MapTranslator {
    fn translate_exception_if_possible(&self, e: &String) -> Option<DataAccessError> {
        self.0.iter().find(|(k, _)| k == e).map(|(_, v)| v.clone())
    }
}

#[test]
fn data_access_utils_tests__exception_translation_with_no_translation() {
    let mpet = MapTranslator(vec![]);
    let r = U::translate_if_necessary("in".to_string(), &mpet);
    assert_eq!(r.unwrap_err(), "in");
}

#[test]
fn data_access_utils_tests__exception_translation_with_translation() {
    let mpet = MapTranslator(vec![(
        "in",
        DataAccessError::InvalidDataAccessApiUsage("out".into()),
    )]);
    let out = U::translate_if_necessary("in".to_string(), &mpet).unwrap();
    assert_eq!(out.spring_name(), "InvalidDataAccessApiUsageException");
    assert_eq!(out.message(), "out");
}

#[test]
fn data_access_errors_name_spring_hierarchy() {
    let e = DataAccessError::DuplicateKey("x".into());
    assert!(e.is_a("DataIntegrityViolationException"));
    assert!(e.is_a("NonTransientDataAccessException"));
    assert!(!e.is_a("TransientDataAccessException"));
    assert!(e.to_string().starts_with("DuplicateKeyException: "));
}
