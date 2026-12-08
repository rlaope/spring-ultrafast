#![allow(non_snake_case)]
//! Ports of `ChainedPersistenceExceptionTranslatorTests` (spring-tx, `dao.support`) and the
//! remaining `DataAccessUtilsTests` method. Spring's `ChainedPersistenceExceptionTranslator`
//! asks its delegates in order; the test defines it over ultrafast's
//! `PersistenceExceptionTranslator` trait exactly as Spring's class is written, and drives it
//! through `DataAccessUtils::translate_if_necessary`.

use ultrafast_tx::{DataAccessError, DataAccessUtils as U, PersistenceExceptionTranslator};

/// Spring: `MapPersistenceExceptionTranslator` (in to out).
#[derive(Default)]
struct MapTranslator(Vec<(&'static str, DataAccessError)>);

impl MapTranslator {
    fn add_translation(&mut self, input: &'static str, out: DataAccessError) {
        self.0.push((input, out));
    }
}

impl PersistenceExceptionTranslator<String> for MapTranslator {
    fn translate_exception_if_possible(&self, e: &String) -> Option<DataAccessError> {
        self.0.iter().find(|(k, _)| k == e).map(|(_, v)| v.clone())
    }
}

/// Spring: `ChainedPersistenceExceptionTranslator` — the first delegate that translates wins.
#[derive(Default)]
struct Chained<'a>(Vec<&'a dyn PersistenceExceptionTranslator<String>>);

impl<'a> Chained<'a> {
    fn add_delegate(&mut self, d: &'a dyn PersistenceExceptionTranslator<String>) {
        self.0.push(d);
    }
}

impl PersistenceExceptionTranslator<String> for Chained<'_> {
    fn translate_exception_if_possible(&self, e: &String) -> Option<DataAccessError> {
        self.0
            .iter()
            .find_map(|d| d.translate_exception_if_possible(e))
    }
}

/// Spring asserts `isSameAs`; `DataAccessError` has no equality, so compare the rendering.
fn same(a: Option<DataAccessError>, b: &DataAccessError) -> bool {
    a.is_some_and(|a| a.to_string() == b.to_string())
}

#[test]
fn chained_persistence_exception_translator_tests__empty() {
    let pet = Chained::default();
    let r = U::translate_if_necessary("in".to_string(), &pet);
    assert_eq!(r.unwrap_err(), "in");
}

#[test]
fn chained_persistence_exception_translator_tests__exception_translation_with_translation() {
    let out1 = DataAccessError::InvalidDataAccessApiUsage("out1".into());
    let out2 = DataAccessError::InvalidDataAccessApiUsage("out2".into());
    let mut mpet1 = MapTranslator::default();
    mpet1.add_translation("in", out1.clone());
    let mut mpet2 = MapTranslator::default();
    mpet2.add_translation("in", out2.clone());
    let out3 = DataAccessError::PessimisticLockingFailure("out3".into());
    let mut mpet3 = MapTranslator::default();
    mpet3.add_translation("in2", out3.clone());

    let mut chained_pet1 = Chained::default();
    assert_eq!(
        U::translate_if_necessary("in".to_string(), &chained_pet1).unwrap_err(),
        "in",
        "Should not translate yet"
    );
    chained_pet1.add_delegate(&mpet1);
    assert!(
        same(
            U::translate_if_necessary("in".to_string(), &chained_pet1).ok(),
            &out1
        ),
        "Should now translate"
    );
    // Now add a new translator and verify the first one still wins.
    chained_pet1.add_delegate(&mpet2);
    assert!(
        same(
            U::translate_if_necessary("in".to_string(), &chained_pet1).ok(),
            &out1
        ),
        "Should still translate the same due to ordering"
    );

    let mut chained_pet2 = Chained::default();
    chained_pet2.add_delegate(&mpet2);
    chained_pet2.add_delegate(&mpet1);
    assert!(
        same(
            U::translate_if_necessary("in".to_string(), &chained_pet2).ok(),
            &out2
        ),
        "Should translate differently due to ordering"
    );
    assert!(
        chained_pet2
            .translate_exception_if_possible(&"in2".to_string())
            .is_none()
    );
    chained_pet2.add_delegate(&mpet3);
    assert!(same(
        chained_pet2.translate_exception_if_possible(&"in2".to_string()),
        &out3
    ));
}

#[test]
fn data_access_utils_tests__with_equivalent_integer_instance_twice() {
    // Java compares elements by identity, so two equal but distinct `Integer(555)` instances
    // are not a unique result. Rust values have no identity: two different values are the
    // equivalent non-unique case; the expected/actual sizes are Spring's (1, 2).
    let col = vec![555i32, 556];
    let e = U::unique_result(&col).unwrap_err();
    assert!(e.is_a("IncorrectResultSizeDataAccessException"), "{e}");
    assert_eq!(e.expected_size(), Some(1));
    assert_eq!(e.actual_size(), Some(2));
}
