#![allow(non_snake_case)]
//! Ports of Spring's `NamedParameterQueryTests` (spring-jdbc), run against a real PostgreSQL
//! (own `ufb_jdbc` database). Spring verifies the SQL handed to `prepareStatement`; here the
//! rewritten SQL is checked through `NamedParameterJdbcTemplate::prepare` and the query is run.

mod common;

use std::collections::HashMap;

use ultrafast_jdbc::{MapSqlParameterSource, NamedParameterJdbcTemplate, Row, SqlValue};

async fn template() -> NamedParameterJdbcTemplate {
    let t = NamedParameterJdbcTemplate::new(common::fresh("ufb_jdbc", 2).await.0);
    t.jdbc_operations()
        .execute(
            "create table custmr (id int primary key, name text, age int);
             insert into custmr values (1, 'Gary', 11), (2, 'Ann', 12), (3, 'Rod', 22);",
        )
        .await
        .unwrap();
    t
}

fn id3() -> MapSqlParameterSource {
    MapSqlParameterSource::new().add_value("id", 3)
}

fn assert_prepared(
    t: &NamedParameterJdbcTemplate,
    sql: &str,
    p: &MapSqlParameterSource,
    expected: &str,
) {
    let (s, args) = t.prepare(sql, p).unwrap();
    assert_eq!(s, expected);
    assert_eq!(args[0], SqlValue::I32(3), "setObject(1, 3)");
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_list_with_param_map() {
    let t = template().await;
    let sql = "SELECT AGE FROM CUSTMR WHERE ID < :id";
    let li = t.query_for_maps(sql, &id3()).await.unwrap();
    assert_eq!(li.len(), 2, "All rows returned");
    assert_eq!(
        li[0].get("age"),
        Some(&SqlValue::I32(11)),
        "First row is Integer"
    );
    assert_eq!(
        li[1].get("age"),
        Some(&SqlValue::I32(12)),
        "Second row is Integer"
    );
    assert_prepared(&t, sql, &id3(), "SELECT AGE FROM CUSTMR WHERE ID < ?");
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_list_with_param_map_and_empty_result() {
    let t = template().await;
    let p = MapSqlParameterSource::new().add_value("id", 0);
    let li = t
        .query_for_maps("SELECT AGE FROM CUSTMR WHERE ID < :id", &p)
        .await
        .unwrap();
    assert_eq!(li.len(), 0, "All rows returned");
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_list_with_param_map_and_single_row_and_column() {
    let t = template().await;
    let p = MapSqlParameterSource::new().add_value("id", 2);
    let li = t
        .query_for_maps("SELECT AGE FROM CUSTMR WHERE ID < :id", &p)
        .await
        .unwrap();
    assert_eq!(li.len(), 1, "All rows returned");
    assert_eq!(
        li[0].get("age"),
        Some(&SqlValue::I32(11)),
        "First row is Integer"
    );
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_list_with_param_map_and_integer_element_and_single_row_and_column()
 {
    let t = template().await;
    let p = MapSqlParameterSource::new().add_value("id", 2);
    let li: Vec<i32> = t
        .query_for_list("SELECT AGE FROM CUSTMR WHERE ID < :id", &p)
        .await
        .unwrap();
    assert_eq!(li, [11]);
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_map_with_param_map_and_single_row_and_column() {
    let t = template().await;
    let p = MapSqlParameterSource::new().add_value("id", 2);
    let map = t
        .query_for_map("SELECT AGE FROM CUSTMR WHERE ID < :id", &p)
        .await
        .unwrap();
    assert_eq!(map.get("age"), Some(&SqlValue::I32(11)), "Row is Integer");
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_object_with_param_map_and_row_mapper() {
    let t = template().await;
    let sql = "SELECT AGE FROM CUSTMR WHERE ID = :id";
    let value = t
        .query_for_object(sql, &id3(), &|r: &Row<'_>, _| r.get::<i32>(0))
        .await
        .unwrap();
    assert_eq!(value, 22);
    assert_prepared(&t, sql, &id3(), "SELECT AGE FROM CUSTMR WHERE ID = ?");
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_object_with_map_and_integer() {
    let t = template().await;
    let mut params: HashMap<&str, i32> = HashMap::new();
    params.insert("id", 3);
    let src = MapSqlParameterSource::from(&params);
    let value: i32 = t
        .query_for_value("SELECT AGE FROM CUSTMR WHERE ID = :id", &src)
        .await
        .unwrap();
    assert_eq!(value, 22);
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_object_with_param_map_and_integer() {
    let t = template().await;
    let value: i32 = t
        .query_for_value("SELECT AGE FROM CUSTMR WHERE ID = :id", &id3())
        .await
        .unwrap();
    assert_eq!(value, 22);
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_object_with_param_map_and_list() {
    let t = template().await;
    let sql = "SELECT AGE FROM CUSTMR WHERE ID IN (:ids)";
    let p = MapSqlParameterSource::new().add_list("ids", [3, 4]);
    let value: i32 = t.query_for_value(sql, &p).await.unwrap();
    assert_eq!(value, 22);
    let (s, args) = t.prepare(sql, &p).unwrap();
    assert_eq!(s, "SELECT AGE FROM CUSTMR WHERE ID IN (?, ?)");
    assert_eq!(args, [SqlValue::I32(3), SqlValue::I32(4)]);
}

#[tokio::test]
async fn named_parameter_query_tests__query_for_int_with_param_map() {
    let t = template().await;
    let i: i32 = t
        .query_for_value("SELECT AGE FROM CUSTMR WHERE ID = :id", &id3())
        .await
        .unwrap();
    assert_eq!(i, 22, "Return of an int");
}
