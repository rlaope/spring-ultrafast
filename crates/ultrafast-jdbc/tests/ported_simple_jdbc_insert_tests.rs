#![allow(non_snake_case)]
//! Ports of Spring's `SimpleJdbcInsertTests` (spring-jdbc) against a real PostgreSQL (own
//! `ufb_jdbc` database); Spring mocks the `DatabaseMetaData`, here the table metadata comes
//! from `information_schema`.

mod common;

use std::collections::BTreeMap;

use ultrafast_jdbc::{DataSource, JdbcTemplate, SimpleJdbcInsert, SqlValue};

async fn ds() -> DataSource {
    let (ds, _) = common::fresh("ufb_jdbc", 2).await;
    JdbcTemplate::new(ds.clone())
        .execute(
            "create table me (col1 text, col2 text); create table my_table (col1 text, col2 text)",
        )
        .await
        .unwrap();
    ds
}

#[tokio::test]
async fn simple_jdbc_insert_tests__missing_table_name() {
    let insert = SimpleJdbcInsert::new(ds().await);
    let e = insert.insert_string().await.unwrap_err();
    assert!(e.is_a("InvalidDataAccessApiUsageException"), "{e}");
    assert!(e.to_string().contains("Table name is required"), "{e}");
}

#[tokio::test]
async fn simple_jdbc_insert_tests__retrieve_column_names_from_metadata() {
    let insert = SimpleJdbcInsert::new(ds().await).with_table_name("me");
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO me (col1, col2) VALUES(?, ?)"
    );
}

#[tokio::test]
async fn simple_jdbc_insert_tests__using_columns() {
    let insert = SimpleJdbcInsert::new(ds().await)
        .with_table_name("my_table")
        .using_columns(&["col1", "col2"]);
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO my_table (col1, col2) VALUES(?, ?)"
    );
    let mut args = BTreeMap::new();
    args.insert("col1".to_string(), SqlValue::from("a"));
    args.insert("col2".to_string(), SqlValue::from("b"));
    assert_eq!(insert.execute(&args).await.unwrap(), 1);
}

#[tokio::test]
async fn simple_jdbc_insert_tests__using_schema() {
    let insert = SimpleJdbcInsert::new(ds().await)
        .with_table_name("my_table")
        .with_schema_name("my_schema")
        .using_columns(&["col1", "col2"]);
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO my_schema.my_table (col1, col2) VALUES(?, ?)"
    );
}
