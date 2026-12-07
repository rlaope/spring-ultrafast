#![allow(non_snake_case)]
//! Ports of `AbstractDatabaseClientIntegrationTests` (Spring v7.0.11) on real PostgreSQL.

mod common;

use ultrafast_r2dbc::{DatabaseClient, Parameter, Properties};

const INSERT: &str = "INSERT INTO legoset (id, name, manual) VALUES(:id, :name, :manual)";

async fn ids(c: &DatabaseClient) -> Vec<i32> {
    c.sql("SELECT id FROM legoset")
        .map(|r| r.get::<i32>("id"))
        .all()
        .await
        .unwrap()
}

#[tokio::test]
async fn abstract_database_client_integration_tests__execute_insert() {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql(INSERT)
        .bind_name("id", 42055)
        .bind_name("name", "SCHAUFELRADBAGGER")
        .bind_null_name::<i32>("manual")
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(ids(&c).await, vec![42055]);
}

#[tokio::test]
async fn abstract_database_client_integration_tests__execute_insert_with_list() {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql(INSERT)
        .bind_values(vec![
            Parameter::of(42055),
            Parameter::of("SCHAUFELRADBAGGER"),
            Parameter::null::<i32>(),
        ])
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(ids(&c).await, vec![42055]);
}

#[tokio::test]
async fn abstract_database_client_integration_tests__execute_insert_with_map() {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql(INSERT)
        .bind_map(vec![
            ("id", Parameter::of(42055)),
            ("name", Parameter::of("SCHAUFELRADBAGGER")),
            ("manual", Parameter::null::<i32>()),
        ])
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(ids(&c).await, vec![42055]);
}

struct Rec {
    id: i32,
    name: String,
}

impl Properties for Rec {
    fn properties(&self) -> Vec<(String, Parameter)> {
        vec![
            ("id".into(), Parameter::of(self.id)),
            ("name".into(), Parameter::of(self.name.as_str())),
            ("manual".into(), Parameter::null::<i32>()),
        ]
    }
}

#[tokio::test]
async fn abstract_database_client_integration_tests__execute_insert_with_records() {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql(INSERT)
        .bind_properties(&Rec {
            id: 42055,
            name: "SCHAUFELRADBAGGER".into(),
        })
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(ids(&c).await, vec![42055]);
}

#[tokio::test]
async fn abstract_database_client_integration_tests__should_translate_duplicate_key_exception() {
    let (_cf, c) = common::fresh(2).await;
    for i in 0..2 {
        let r = c
            .sql(INSERT)
            .bind_name("id", 42055)
            .bind_name("name", "X")
            .bind_null_name::<i32>("manual")
            .fetch()
            .rows_updated()
            .await;
        if i == 1 {
            let e = r.unwrap_err();
            assert!(
                matches!(e, ultrafast_r2dbc::DataAccessError::DuplicateKey(_)),
                "{e:?}"
            );
            assert!(
                e.to_string().contains("execute; SQL [INSERT INTO legoset"),
                "{e}"
            );
        } else {
            r.unwrap();
        }
    }
}

#[tokio::test]
async fn abstract_database_client_integration_tests__execute_deferred() {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql_supplier(|| INSERT.to_string())
        .bind_name("id", 42055)
        .bind_name("name", "SCHAUFELRADBAGGER")
        .bind_null_name::<i32>("manual")
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(ids(&c).await, vec![42055]);
}

#[tokio::test]
async fn abstract_database_client_integration_tests__reused_named_parameter_tests__execute_insert_with_reused_named_parameter()
 {
    let (_cf, c) = common::fresh(2).await;
    let n = c
        .sql("INSERT INTO legoset (id, version, name, manual) VALUES(:id, :number, :name, :number)")
        .bind_name("id", 1)
        .bind_name("name", "Star Wars")
        .bind_name("number", 42)
        .fetch()
        .rows_updated()
        .await
        .unwrap();
    assert_eq!(n, 1);
    let row = c
        .sql("SELECT version, manual FROM legoset")
        .map(|r| Ok((r.get::<i32>("version")?, r.get::<i32>("manual")?)))
        .one()
        .await
        .unwrap();
    assert_eq!(row, Some((42, 42)));
}

async fn seed_lego(c: &DatabaseClient) {
    c.sql("INSERT INTO legoset (id, version, name, manual) VALUES(:id, :version, :name, :manual)")
        .bind_name("id", 1)
        .bind_name("version", 42)
        .bind_name("name", "Star Wars")
        .bind_name("manual", 99)
        .fetch()
        .rows_updated()
        .await
        .unwrap();
}

const SELECT_REUSED: &str =
    "SELECT id FROM legoset WHERE version IN (:numbers) OR manual IN (:numbers)";

#[tokio::test]
async fn abstract_database_client_integration_tests__reused_named_parameter_tests__execute_select_with_reused_named_parameter_list()
 {
    let (_cf, c) = common::fresh(2).await;
    seed_lego(&c).await;
    for hit in [42, 99] {
        let found = c
            .sql(SELECT_REUSED)
            .bind_parameter(0, Parameter::list([2, 3, hit, 4]))
            .map(|r| r.get::<i32>("id"))
            .first()
            .await
            .unwrap();
        assert_eq!(found, Some(1));
    }
}

struct LegoRequest(Vec<i32>);

impl Properties for LegoRequest {
    fn properties(&self) -> Vec<(String, Parameter)> {
        vec![("numbers".into(), Parameter::list(self.0.clone()))]
    }
}

#[tokio::test]
async fn abstract_database_client_integration_tests__reused_named_parameter_tests__execute_select_with_reused_named_parameter_list_from_bean_properties()
 {
    let (_cf, c) = common::fresh(2).await;
    seed_lego(&c).await;
    for hit in [42, 99] {
        let found = c
            .sql(SELECT_REUSED)
            .bind_properties(&LegoRequest(vec![hit]))
            .map(|r| r.get::<i32>("id"))
            .first()
            .await
            .unwrap();
        assert_eq!(found, Some(1));
    }
}
