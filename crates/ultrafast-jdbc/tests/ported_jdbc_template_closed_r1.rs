#![allow(non_snake_case)]
//! R1 port (spring-jdbc): `JdbcTemplateTests#staticResultSetClosed` against a real PostgreSQL
//! (own `ufb_jdbc` database). Spring verifies `ResultSet`/`Statement`/`Connection.close()` on
//! mocks after a `ResultSetExtractor` throws; here the extractor is the `query_each` handler,
//! and the release is observed on a one-connection pool: the next query only gets a
//! connection if the failed one was given back.

mod common;

use std::time::Duration;

use ultrafast_jdbc::{DataAccessError, JdbcTemplate, args};

const DB: &str = "ufb_jdbc";

#[tokio::test]
async fn jdbc_template_tests__static_result_set_closed() {
    let (ds, _) = common::fresh(DB, 1).await;
    let jt = JdbcTemplate::new(ds);
    jt.execute("create table custmr (id int primary key); insert into custmr values (1), (2);")
        .await
        .unwrap();

    // Spring: `query("my query", (ResultSetExtractor) rs -> throw new
    // InvalidDataAccessApiUsageException(""))` (a static statement).
    let e = jt
        .query_each("select id from custmr", &[], |_| {
            Err(DataAccessError::InvalidDataAccessApiUsage(String::new()))
        })
        .await
        .unwrap_err();
    assert!(e.is_a("InvalidDataAccessApiUsageException"), "{e}");

    // Spring: the same through a `PreparedStatementCreator`; here a statement with bound
    // arguments (a prepared statement).
    let e = jt
        .query_each("select id from custmr where id > ?", &args![0], |_| {
            Err(DataAccessError::InvalidDataAccessApiUsage(String::new()))
        })
        .await
        .unwrap_err();
    assert!(e.is_a("InvalidDataAccessApiUsageException"), "{e}");

    // Connection closed (released): the single pooled connection is available again.
    let n = tokio::time::timeout(
        Duration::from_secs(10),
        jt.query_for_i64("select count(*) from custmr", &[]),
    )
    .await
    .expect("connection was released after the extractor failed")
    .unwrap();
    assert_eq!(n, 2);
}
