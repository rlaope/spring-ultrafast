#![allow(non_snake_case)]
//! Ports of the remaining methods of Spring's `JdbcTemplateQueryTests` (spring-jdbc), run
//! against a real PostgreSQL (own `ufb_jdbc` database) instead of Mockito JDBC mocks.

mod common;

use ultrafast_jdbc::{JdbcTemplate, Row, SqlValue, args};

async fn template() -> JdbcTemplate {
    let jt = JdbcTemplate::new(common::fresh("ufb_jdbc", 2).await.0);
    jt.execute(
        "create table custmr (id int primary key, age int);
         insert into custmr values (1, 11), (3, 22), (4, 87);",
    )
    .await
    .unwrap();
    jt
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_int_primitive() {
    let jt = template().await;
    let i: i32 = jt
        .query_for_value("SELECT AGE FROM CUSTMR WHERE ID = 3", &[])
        .await
        .unwrap();
    assert_eq!(i, 22, "Return of an int");
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_long_primitive() {
    let jt = template().await;
    let l: i64 = jt
        .query_for_value("SELECT AGE FROM CUSTMR WHERE ID = 4", &[])
        .await
        .unwrap();
    assert_eq!(l, 87, "Return of a long");
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_args_and_single_row_and_column() {
    let jt = template().await;
    let li = jt
        .query_for_maps("SELECT AGE FROM CUSTMR WHERE ID < ?", &args![3])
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
async fn jdbc_template_query_tests__query_for_list_with_args_and_integer_element_and_single_row_and_column()
 {
    let jt = template().await;
    let li: Vec<i32> = jt
        .query_for_list("SELECT AGE FROM CUSTMR WHERE ID < ?", &args![3])
        .await
        .unwrap();
    assert_eq!(li, [11]);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_map_with_args_and_single_row_and_column() {
    let jt = template().await;
    let map = jt
        .query_for_map("SELECT AGE FROM CUSTMR WHERE ID < ?", &args![3])
        .await
        .unwrap();
    assert_eq!(map.get("age"), Some(&SqlValue::I32(11)), "Row is Integer");
    assert_eq!(
        map.get("AGE"),
        Some(&SqlValue::I32(11)),
        "case-insensitive map"
    );
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_stream_with_args_and_row_mapper() {
    let jt = template().await;
    let mut count = 0;
    let s = jt
        .query_for_stream(
            "SELECT AGE FROM CUSTMR WHERE ID = ?",
            &|r: &Row<'_>, _| r.get::<i32>(0),
            &args![3],
        )
        .await
        .unwrap();
    for val in s {
        count += 1;
        assert_eq!(val, 22);
    }
    assert_eq!(count, 1);
}
