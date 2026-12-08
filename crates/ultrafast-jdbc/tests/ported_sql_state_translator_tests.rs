#![allow(non_snake_case)]
//! Ports of the remaining methods of Spring's `SQLStateSQLExceptionTranslatorTests`
//! (spring-jdbc). No database needed.

use ultrafast_jdbc::DataAccessError;
use ultrafast_jdbc::translate::{SqlError, SqlExceptionTranslator, SqlStateSqlExceptionTranslator};

fn translate(state: Option<&str>, code: i32) -> Option<DataAccessError> {
    SqlStateSqlExceptionTranslator.translate(
        "task",
        Some("SQL"),
        &SqlError::new("reason", state, code),
    )
}

/// Spring: `assertTranslation(sqlState, errorCode, type)` — the translator returns exactly
/// `expected` (by Spring class name), or `None` when `expected` is `None`.
fn assert_translation(state: Option<&str>, code: i32, expected: Option<&str>) {
    let dae = translate(state, code);
    match expected {
        None => assert!(
            dae.is_none(),
            "expected no translation for {state:?}, got {dae:?}"
        ),
        Some(name) => {
            let dae = dae
                .unwrap_or_else(|| panic!("specific translation for {state:?} must not be None"));
            assert_eq!(
                dae.spring_name(),
                name,
                "wrong DataAccessException type for {state:?}"
            );
        }
    }
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_bad_sql_grammar() {
    assert_translation(Some("07"), 0, Some("BadSqlGrammarException"));
    let dae = translate(Some("07"), 0).unwrap();
    assert!(dae.is_a("InvalidDataAccessResourceUsageException"));
    assert!(dae.is_a("DataAccessException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_data_integrity_violation() {
    assert_translation(Some("23"), 0, Some("DataIntegrityViolationException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key() {
    assert_translation(Some("23505"), 0, Some("DuplicateKeyException"));
    assert!(
        translate(Some("23505"), 0)
            .unwrap()
            .is_a("DataIntegrityViolationException")
    );
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_oracle() {
    assert_translation(Some("23000"), 1, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_my_s_q_l() {
    assert_translation(Some("23000"), 1062, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_m_s_s_q_l1() {
    assert_translation(Some("23000"), 2601, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_m_s_s_q_l2() {
    assert_translation(Some("23000"), 2627, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_sap_hana() {
    assert_translation(Some("23000"), 301, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_informix1() {
    assert_translation(Some("23000"), -239, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_informix2() {
    assert_translation(Some("23000"), -268, Some("DuplicateKeyException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_data_access_resource_failure() {
    assert_translation(Some("53"), 0, Some("DataAccessResourceFailureException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_transient_data_access_resource_failure()
{
    assert_translation(Some("S1"), 0, Some("TransientDataAccessResourceException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_pessimistic_locking_failure() {
    assert_translation(Some("40"), 0, Some("PessimisticLockingFailureException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_cannot_acquire_lock() {
    assert_translation(Some("40001"), 0, Some("CannotAcquireLockException"));
    assert!(
        translate(Some("40001"), 0)
            .unwrap()
            .is_a("PessimisticLockingFailureException")
    );
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_query_timeout() {
    assert_translation(Some("57014"), 0, Some("QueryTimeoutException"));
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_uncategorized() {
    assert_translation(Some("00000000"), 0, None);
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__invalid_sql_state_code() {
    assert_translation(Some("NO SUCH CODE"), 0, None);
}
