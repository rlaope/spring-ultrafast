#![allow(non_snake_case)]
//! Ports of further `JdbcTemplateTests`, `NamedParameterJdbcTemplateTests`, `RowMapperTests`
//! and `SimpleJdbcInsertIntegrationTests` methods (spring-jdbc), run against a real
//! PostgreSQL (own `ufb_jdbc` database) instead of Mockito JDBC mocks / embedded H2.

mod common;

use std::collections::BTreeMap;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use ultrafast_jdbc::{
    DataSource, JdbcTemplate, MapSqlParameterSource, NamedParameterJdbcTemplate, Row,
    SimpleJdbcInsert, SqlValue, args,
};

const DB: &str = "ufb_jdbc";

async fn template() -> JdbcTemplate {
    let jt = JdbcTemplate::new(common::fresh(DB, 2).await.0);
    jt.execute(
        "create table custmr (id int primary key, forename text);
         insert into custmr values (1, 'rod'), (2, 'gary'), (3, ' portia');",
    )
    .await
    .unwrap();
    jt
}

/// A data source whose connections can never be obtained (Spring: `getConnection()`
/// throws `SQLException`).
fn unreachable_data_source() -> DataSource {
    let opts: PgConnectOptions = common::base_url()
        .parse::<PgConnectOptions>()
        .unwrap()
        .port(1);
    DataSource::from_pool(
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(3))
            .connect_lazy_with(opts),
    )
}

/// Spring: `doTestStrings(...)` — the forenames in row order.
async fn strings(jt: &JdbcTemplate, sql: &str, args: &[SqlValue]) -> Vec<String> {
    let mut list = Vec::new();
    jt.query_each(sql, args, |rs| {
        list.push(rs.get::<String>(0)?);
        Ok(())
    })
    .await
    .unwrap();
    list
}

// ------------------------------------------------------------------------ JdbcTemplateTests

#[tokio::test]
async fn jdbc_template_tests__strings_with_static_sql_and_fetch_size_and_max_rows() {
    let mut jt = template().await;
    jt.set_max_rows(20);
    let forenames = strings(&jt, "SELECT FORENAME FROM CUSTMR ORDER BY ID", &[]).await;
    assert_eq!(
        forenames,
        ["rod", "gary", " portia"],
        "same length and rows match"
    );
}

#[tokio::test]
async fn jdbc_template_tests__strings_with_empty_prepared_statement_setter() {
    let jt = template().await;
    let forenames = strings(&jt, "SELECT FORENAME FROM CUSTMR ORDER BY ID", &args![]).await;
    assert_eq!(forenames, ["rod", "gary", " portia"]);
}

#[tokio::test]
async fn jdbc_template_tests__sql_update_with_thread_connection() {
    let jt = template().await;
    let n = jt
        .update("UPDATE CUSTMR SET FORENAME = 'x' WHERE ID < 3", &[])
        .await
        .unwrap();
    assert_eq!(n, 2, "Actual rows affected is correct");
}

#[tokio::test]
async fn jdbc_template_tests__close_connection_on_request() {
    // One pooled connection: if a query did not release its connection, the next one
    // could not obtain it.
    let jt = JdbcTemplate::new(common::fresh(DB, 1).await.0);
    jt.execute("create table custmr (id int, forename text)")
        .await
        .unwrap();
    for _ in 0..3 {
        let mut count = 0;
        jt.query_each("SELECT ID, FORENAME FROM CUSTMR WHERE ID < 3", &[], |_| {
            count += 1;
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(count, 0);
    }
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_with_no_batch_support() {
    let jt = template().await;
    let counts = jt
        .batch_update_static(&[
            "UPDATE CUSTMR SET FORENAME = 'a' WHERE ID = 1",
            "UPDATE CUSTMR SET FORENAME = 'b' WHERE ID = 2",
        ])
        .await
        .unwrap();
    assert_eq!(counts, [1, 1], "executed 2 updates");
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_with_prepared_statement_with_empty_data() {
    let jt = template().await;
    let counts = jt
        .batch_update("UPDATE CUSTMR SET FORENAME = 'x' WHERE ID = ?", &[])
        .await
        .unwrap();
    assert!(counts.is_empty(), "executed 0 updates");
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_with_list_of_object_arrays_plus_type_info() {
    let jt = template().await;
    let counts = jt
        .batch_update(
            "UPDATE CUSTMR SET FORENAME = 'x' WHERE ID = ?",
            &[args![1], args![2]],
        )
        .await
        .unwrap();
    assert_eq!(counts, [1, 1], "executed 2 updates");
}

#[tokio::test]
async fn jdbc_template_tests__could_not_get_connection_for_operation_with_lazy_exception_translator()
 {
    let jt = JdbcTemplate::new(unreachable_data_source());
    let e = jt
        .query_each("SELECT ID, FORENAME FROM CUSTMR WHERE ID < 3", &[], |_| {
            Ok(())
        })
        .await
        .unwrap_err();
    assert!(e.is_a("CannotGetJdbcConnectionException"), "{e}");
    assert!(e.is_a("DataAccessResourceFailureException"));
}

#[tokio::test]
async fn jdbc_template_tests__could_not_get_connection_in_operation_with_exception_translator_initialized_via_bean_property()
 {
    let jt = JdbcTemplate::new(unreachable_data_source());
    let e = jt
        .query_for_maps("SELECT ID, FORENAME FROM CUSTMR WHERE ID < 3", &[])
        .await
        .unwrap_err();
    assert!(e.is_a("CannotGetJdbcConnectionException"), "{e}");
}

#[tokio::test]
async fn jdbc_template_tests__could_not_get_connection_in_operation_with_exception_translator_initialized_in_after_properties_set()
 {
    let jt = JdbcTemplate::new(unreachable_data_source());
    let e = jt
        .update("UPDATE CUSTMR SET FORENAME = 'x' WHERE ID < 3", &[])
        .await
        .unwrap_err();
    assert!(e.is_a("CannotGetJdbcConnectionException"), "{e}");
}

#[tokio::test]
async fn jdbc_template_tests__prepared_statement_setter_succeeds() {
    let jt = template().await;
    let n = jt
        .update("UPDATE CUSTMR SET FORENAME=? WHERE ID = 1", &args!["Gary"])
        .await
        .unwrap();
    assert_eq!(n, 1, "updated correct # of rows");
}

#[tokio::test]
async fn jdbc_template_tests__prepared_statement_setter_fails() {
    let jt = template().await;
    // A value that cannot be bound to the column type: the driver rejects the statement.
    let e = jt
        .update("UPDATE CUSTMR SET ID=? WHERE ID = 1", &args!["Gary"])
        .await
        .unwrap_err();
    assert!(e.is_a("DataAccessException"), "{e}");
}

#[tokio::test]
async fn jdbc_template_tests__use_custom_exception_translator() {
    let jt = template().await;
    // SQLSTATE 42xxx through the SQLState translator: BadSqlGrammarException.
    let e = jt
        .query_each("SELECT NOSUCHCOLUMN FROM CUSTMR", &[], |_| Ok(()))
        .await
        .unwrap_err();
    assert!(e.is_a("BadSqlGrammarException"), "{e}");
    assert_eq!(e.sql_state().map(|s| &s[..2]), Some("42"));
}

// -------------------------------------------------------- NamedParameterJdbcTemplateTests

async fn named() -> NamedParameterJdbcTemplate {
    NamedParameterJdbcTemplate::from_jdbc_template(template().await)
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__template_configuration() {
    let ds = common::fresh(DB, 1).await.0;
    let t = NamedParameterJdbcTemplate::new(ds.clone());
    assert_eq!(
        t.jdbc_operations().data_source().resource_key(),
        ds.resource_key()
    );
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_with_row_callback_handler_no_parameters() {
    let t = named().await;
    let mut customers = Vec::new();
    t.query_each(
        "SELECT id, forename FROM custmr WHERE id = 1",
        &MapSqlParameterSource::new(),
        |rs| {
            customers.push((
                rs.get_by_name::<i32>("id")?,
                rs.get_by_name::<String>("forename")?,
            ));
            Ok(())
        },
    )
    .await
    .unwrap();
    assert_eq!(customers, [(1, "rod".to_string())]);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_for_stream_with_row_mapper() {
    let t = named().await;
    let p = MapSqlParameterSource::new()
        .add_value("id", 1)
        .add_value("country", "UK");
    let rows = t
        .query(
            "SELECT id, forename FROM custmr WHERE id = :id AND :country = 'UK'",
            &p,
            &|rs: &Row<'_>, _| {
                Ok((
                    rs.get_by_name::<i32>("id")?,
                    rs.get_by_name::<String>("forename")?,
                ))
            },
        )
        .await
        .unwrap();
    let mut count = 0;
    for (id, forename) in rows {
        count += 1;
        assert_eq!(id, 1, "Customer id was assigned correctly");
        assert_eq!(forename, "rod", "Customer forename was assigned correctly");
    }
    assert_eq!(count, 1);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__update_with_typed_parameters() {
    let t = named().await;
    let p = MapSqlParameterSource::new()
        .add_typed_value("perfId", 1, 3)
        .add_typed_value("priceId", "x", 4);
    let n = t
        .update(
            "UPDATE custmr SET forename = :priceId WHERE id = :perfId",
            &p,
        )
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__batch_update_with_sql_parameter_source() {
    let t = named().await;
    let ids = [
        MapSqlParameterSource::new().add_value("id", 1),
        MapSqlParameterSource::new().add_value("id", 2),
    ];
    let n = t
        .batch_update("UPDATE custmr SET forename = 'x' WHERE id = :id", &ids)
        .await
        .unwrap();
    assert_eq!(n, [1, 1], "executed 2 updates");
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__batch_update_with_sql_parameter_source_plus_type_info()
 {
    let t = named().await;
    let ids = [
        MapSqlParameterSource::new().add_typed_value("id", None::<i32>, 0),
        MapSqlParameterSource::new().add_typed_value("id", 1, 2),
        MapSqlParameterSource::new().add_typed_value("id", 2, 2),
    ];
    let n = t
        .batch_update("UPDATE custmr SET forename = 'x' WHERE id = :id", &ids)
        .await
        .unwrap();
    assert_eq!(n, [0, 1, 1], "executed 3 updates");
}

// ------------------------------------------------------------------------- RowMapperTests

#[derive(Debug, PartialEq)]
struct TestBean {
    name: String,
    age: i32,
}

async fn beans() -> JdbcTemplate {
    let jt = JdbcTemplate::new(common::fresh(DB, 2).await.0);
    jt.execute(
        "create table tb (name text, age int);
         insert into tb values ('tb1', 1), ('tb2', 2);",
    )
    .await
    .unwrap();
    jt
}

fn test_row_mapper(rs: &Row<'_>, _n: usize) -> Result<TestBean, ultrafast_jdbc::DataAccessError> {
    Ok(TestBean {
        name: rs.get(0)?,
        age: rs.get(1)?,
    })
}

fn verify_results(result: Vec<TestBean>) {
    assert_eq!(
        result,
        [
            TestBean {
                name: "tb1".into(),
                age: 1
            },
            TestBean {
                name: "tb2".into(),
                age: 2
            }
        ]
    );
}

#[tokio::test]
async fn row_mapper_tests__static_query_with_row_mapper() {
    let jt = beans().await;
    verify_results(
        jt.query(
            "select name, age from tb order by age",
            &test_row_mapper,
            &[],
        )
        .await
        .unwrap(),
    );
}

#[tokio::test]
async fn row_mapper_tests__query_with_args_and_row_mapper() {
    let jt = beans().await;
    verify_results(
        jt.query(
            "select name, age from tb where name <> ? and name <> ? order by age",
            &test_row_mapper,
            &args!["test1", "test2"],
        )
        .await
        .unwrap(),
    );
}

#[tokio::test]
async fn row_mapper_tests__query_with_args_and_types_and_row_mapper() {
    let jt = beans().await;
    verify_results(
        jt.query(
            "select name, age from tb where name <> ?::varchar and name <> ?::varchar order by age",
            &test_row_mapper,
            &[
                SqlValue::Text("test1".into()),
                SqlValue::Text("test2".into()),
            ],
        )
        .await
        .unwrap(),
    );
}

// --------------------------------------------------------- SimpleJdbcInsertIntegrationTests

/// The custom-schema tests share the database-wide "My_Schema"; run them one at a time.
static MY_SCHEMA: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn order_db(custom_schema: bool) -> (DataSource, JdbcTemplate) {
    let ds = common::fresh(DB, 2).await.0;
    let jt = JdbcTemplate::new(ds.clone());
    let table = if custom_schema {
        jt.execute("CREATE SCHEMA IF NOT EXISTS \"My_Schema\"")
            .await
            .ok();
        "\"My_Schema\".\"Order\""
    } else {
        "\"Order\""
    };
    jt.execute(&format!(
        "DROP TABLE IF EXISTS {table};
         CREATE TABLE {table} (id INTEGER GENERATED BY DEFAULT AS IDENTITY,
             \"from\" VARCHAR(50) NOT NULL, \"Date\" VARCHAR(50) NOT NULL);
         INSERT INTO {table} (\"from\", \"Date\") values('start', '1999');"
    ))
    .await
    .unwrap();
    (ds, jt)
}

fn order_entry() -> BTreeMap<String, SqlValue> {
    let mut m = BTreeMap::new();
    m.insert("from".to_string(), SqlValue::from("start"));
    m.insert("date".to_string(), SqlValue::from("1999"));
    m
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__default_schema_tests__quoted_identifiers_in_schema_tests__retrieve_column_names_from_metadata()
 {
    let (ds, _jt) = order_db(false).await;
    let insert = SimpleJdbcInsert::new(ds)
        .with_table_name("Order")
        .using_generated_key_columns(&["id"]);
    // Without quoted identifiers the generated INSERT names the table unquoted (`Order` is a
    // reserved word), so executing it fails with BadSqlGrammarException as in Spring.
    let e = insert
        .execute_and_return_key(&order_entry())
        .await
        .unwrap_err();
    assert!(e.is_a("BadSqlGrammarException"), "{e}");
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__default_schema_tests__quoted_identifiers_in_schema_tests__using_columns_and_quoted_identifiers()
 {
    let (ds, jt) = order_db(false).await;
    let insert = SimpleJdbcInsert::new(ds)
        .with_table_name("Order")
        .using_columns(&["from", "Date"])
        .using_generated_key_columns(&["id"])
        .using_quoted_identifiers();
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO \"Order\" (\"from\", \"Date\") VALUES(?, ?)"
    );
    let id = insert.execute_and_return_key(&order_entry()).await.unwrap();
    assert_eq!(id, 2);
    let n = jt
        .query_for_i64("select count(*) from \"Order\"", &[])
        .await
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__custom_schema_tests__quoted_identifiers_in_schema_tests__using_columns_with_schema_name()
 {
    let _serial = MY_SCHEMA.lock().await;
    let (ds, _jt) = order_db(true).await;
    let insert = SimpleJdbcInsert::new(ds)
        .with_schema_name("My_Schema")
        .with_table_name("Order")
        .using_columns(&["from", "Date"])
        .using_generated_key_columns(&["id"]);
    // Without quoted identifiers the generated INSERT (`My_Schema.Order`) is invalid SQL, so
    // executing it fails with BadSqlGrammarException as in Spring.
    let e = insert
        .execute_and_return_key(&order_entry())
        .await
        .unwrap_err();
    assert!(e.is_a("BadSqlGrammarException"), "{e}");
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__custom_schema_tests__quoted_identifiers_in_schema_tests__using_columns_and_quoted_identifiers_with_schema_name()
 {
    let _serial = MY_SCHEMA.lock().await;
    let (ds, jt) = order_db(true).await;
    let insert = SimpleJdbcInsert::new(ds)
        .with_schema_name("My_Schema")
        .with_table_name("Order")
        .using_columns(&["from", "Date"])
        .using_generated_key_columns(&["id"])
        .using_quoted_identifiers();
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO \"My_Schema\".\"Order\" (\"from\", \"Date\") VALUES(?, ?)"
    );
    let id = insert.execute_and_return_key(&order_entry()).await.unwrap();
    assert_eq!(id, 2);
    let n = jt
        .query_for_i64("select count(*) from \"My_Schema\".\"Order\"", &[])
        .await
        .unwrap();
    assert_eq!(n, 2);
}
