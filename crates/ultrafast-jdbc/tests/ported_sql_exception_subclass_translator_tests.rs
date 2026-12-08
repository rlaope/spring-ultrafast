#![allow(non_snake_case)]
//! Ports of Spring's `SQLExceptionSubclassTranslatorTests` (spring-jdbc). ultrafast has one translator, the SQLSTATE one that
//! Spring's subclass translator falls back to; the JDBC exception subclasses do not exist
//! for sqlx, so the cases are expressed through the SQLSTATE each subclass carries, and
//! checked once more against real PostgreSQL errors (own `ufb_jdbc` database).

mod common;

use ultrafast_jdbc::translate::{SqlError, SqlExceptionTranslator, SqlStateSqlExceptionTranslator};
use ultrafast_jdbc::{DataAccessError, JdbcTemplate, args};

fn translate(ex: &SqlError) -> Option<DataAccessError> {
    SqlStateSqlExceptionTranslator.translate("task", Some("SQL"), ex)
}

fn assert_translation(ex: SqlError, expected: &str) {
    let dae = translate(&ex).unwrap_or_else(|| panic!("no translation for {ex:?}"));
    assert_eq!(dae.spring_name(), expected, "for {ex:?}");
}

fn batch(state: Option<&str>, next: SqlError) -> SqlError {
    SqlError {
        sql_state: state.map(str::to_string),
        batch: true,
        next: Some(Box::new(next)),
        ..Default::default()
    }
}

#[test]
fn s_q_l_exception_subclass_translator_tests__batch_exception_translation() {
    assert_translation(
        batch(Some("JZ"), SqlError::new("", Some("23505"), 0)),
        "DuplicateKeyException",
    );
    assert_translation(
        batch(None, SqlError::new("", Some("23505"), 0)),
        "DuplicateKeyException",
    );
}

#[test]
fn s_q_l_exception_subclass_translator_tests__fallback_state_translation() {
    // 07xxx: bad grammar from the fallback SQLState translator.
    assert_translation(
        SqlError::new("", Some("07xxx"), 666666666),
        "BadSqlGrammarException",
    );
    // 08xxx: non-transient data resource failure from the fallback SQLState translator.
    assert_translation(
        SqlError::new("", Some("08xxx"), 666666666),
        "DataAccessResourceFailureException",
    );
}

#[tokio::test]
async fn s_q_l_exception_subclass_translator_tests__exception_class_translation() {
    // The JDBC subclasses Spring maps, produced by a real PostgreSQL where one exists.
    let jt = JdbcTemplate::new(common::fresh("ufb_jdbc", 2).await.0);
    jt.execute(
        "create table t (id int primary key, v text not null, n int check (n > 0));
         insert into t values (1, 'x', 1);",
    )
    .await
    .unwrap();
    // SQLIntegrityConstraintViolationException 23505 -> DuplicateKeyException
    let e = jt
        .update("insert into t values (?, 'y', 1)", &args![1])
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DuplicateKeyException", "{e}");
    // SQLIntegrityConstraintViolationException (not null / check) -> DataIntegrityViolation
    let e = jt
        .update("insert into t values (?, null, 1)", &args![2])
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DataIntegrityViolationException", "{e}");
    let e = jt
        .update("insert into t values (?, 'z', -1)", &args![3])
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DataIntegrityViolationException", "{e}");
    // SQLDataException (22xxx) -> DataIntegrityViolationException
    let e = jt
        .query_for_value::<i32>("select 1 / 0", &[])
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DataIntegrityViolationException", "{e}");
    // SQLSyntaxErrorException (42xxx) -> BadSqlGrammarException
    let e = jt.execute("selec 1").await.unwrap_err();
    assert_eq!(e.spring_name(), "BadSqlGrammarException", "{e}");
    // SQLTimeoutException (57014) -> QueryTimeoutException
    let e = jt
        .execute("set statement_timeout = 50; select pg_sleep(1)")
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "QueryTimeoutException", "{e}");
    // SQLTransactionRollbackException 40001 -> CannotAcquireLockException; 40xxx ->
    // PessimisticLockingFailureException.
    assert_translation(
        SqlError::new("", Some("40001"), 0),
        "CannotAcquireLockException",
    );
    assert_translation(
        SqlError::new("", Some("40P01"), 0),
        "PessimisticLockingFailureException",
    );
    // SQLNonTransientConnectionException (08xxx) -> DataAccessResourceFailureException
    assert_translation(
        SqlError::new("", Some("08006"), 0),
        "DataAccessResourceFailureException",
    );
}
