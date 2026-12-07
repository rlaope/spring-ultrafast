#![allow(non_snake_case)]
//! Ports of Spring's `JdbcTemplateTests`, `JdbcTemplateQueryTests`,
//! `NamedParameterJdbcTemplateTests` and `SimpleJdbcInsertIntegrationTests` (spring-jdbc),
//! run against a real PostgreSQL instead of Mockito JDBC mocks. Each test asserts the
//! behaviour the Spring test asserts (results, counts, exception types).

mod common;

use std::collections::BTreeMap;

use ultrafast_jdbc::{
    DataAccessError, FromRow, JdbcTemplate, KeyHolder, MapSqlParameterSource,
    NamedParameterJdbcTemplate, Row, SimpleJdbcInsert, SqlValue, args, row_mapper,
};

async fn template() -> JdbcTemplate {
    let jt = JdbcTemplate::new(common::ds().await);
    jt.execute(
        "create table custmr (id int primary key, forename text, age int);
         insert into custmr values (1, 'rod', 11), (2, 'gary', 12), (3, ' portia', 13);",
    )
    .await
    .unwrap();
    jt
}

// ------------------------------------------------------------------------ JdbcTemplateTests

#[tokio::test]
async fn jdbc_template_tests__update_count() {
    let jt = template().await;
    let n = jt
        .update(
            "update custmr set forename = ? where id = ?",
            &args!["x", 2],
        )
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn jdbc_template_tests__bogus_update() {
    let jt = template().await;
    let e = jt
        .update("update nosuchtable set x = ? where id = ?", &args![1, 2])
        .await
        .unwrap_err();
    assert!(e.is_a("BadSqlGrammarException"), "{e}");
    assert!(e.is_a("DataAccessException"));
}

#[tokio::test]
async fn jdbc_template_tests__strings_with_static_sql() {
    let jt = template().await;
    let mut names = Vec::new();
    jt.query_each("select forename from custmr order by id", &[], |r| {
        names.push(r.get::<String>(0)?);
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(names, ["rod", "gary", " portia"]);
}

#[tokio::test]
async fn jdbc_template_tests__strings_with_prepared_statement_args() {
    let jt = template().await;
    let names: Vec<String> = jt
        .query_for_list(
            "select forename from custmr where id > ? order by id",
            &args![1],
        )
        .await
        .unwrap();
    assert_eq!(names, ["gary", " portia"]);
}

#[tokio::test]
async fn jdbc_template_tests__strings_with_empty_prepared_statement_args() {
    let jt = template().await;
    let names: Vec<String> = jt
        .query_for_list("select forename from custmr order by id", &args![])
        .await
        .unwrap();
    assert_eq!(names.len(), 3);
}

#[tokio::test]
async fn jdbc_template_tests__sql_update() {
    let jt = template().await;
    let n = jt
        .update("delete from custmr where id = 1", &[])
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn jdbc_template_tests__sql_update_with_arguments() {
    let jt = template().await;
    let n = jt
        .update(
            "update custmr set age = ? where forename = ? and id < ?",
            &args![99, "rod", 10],
        )
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(
        jt.query_for_value::<i32>("select age from custmr where id = 1", &[])
            .await
            .unwrap(),
        99
    );
}

#[tokio::test]
async fn jdbc_template_tests__sql_update_encounters_sql_exception() {
    let jt = template().await;
    let e = jt
        .update(
            "insert into custmr (id, forename) values (?, ?)",
            &args![1, "dup"],
        )
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DuplicateKeyException");
    assert!(e.is_a("DataIntegrityViolationException"));
}

#[tokio::test]
async fn jdbc_template_tests__batch_update() {
    let jt = template().await;
    let counts = jt
        .batch_update_static(&[
            "update custmr set age = 1 where id = 1",
            "update custmr set age = 1 where id > 1",
        ])
        .await
        .unwrap();
    assert_eq!(counts, [1, 2]);
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_with_list_of_object_arrays() {
    let jt = template().await;
    let counts = jt
        .batch_update(
            "update custmr set age = ? where id = ?",
            &[args![100, 1], args![200, 2]],
        )
        .await
        .unwrap();
    assert_eq!(counts, [1, 1]);
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_with_empty_list() {
    let jt = template().await;
    let counts = jt
        .batch_update("update custmr set age = ? where id = ?", &[])
        .await
        .unwrap();
    assert!(counts.is_empty());
}

#[tokio::test]
async fn jdbc_template_tests__batch_update_fails() {
    let jt = template().await;
    let e = jt
        .batch_update(
            "insert into custmr (id, forename) values (?, ?)",
            &[args![10, "a"], args![1, "dup"]],
        )
        .await
        .unwrap_err();
    assert_eq!(e.spring_name(), "DuplicateKeyException");
}

#[tokio::test]
async fn jdbc_template_tests__could_not_get_connection_for_operation_or_exception_translator() {
    // Spring: CannotGetJdbcConnectionException when the DataSource fails.
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(300))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
        .unwrap();
    let jt = JdbcTemplate::new(ultrafast_jdbc::DataSource::from_pool(pool));
    let e = jt.query_for_i64("select 1", &[]).await.unwrap_err();
    assert!(e.is_a("CannotGetJdbcConnectionException"), "{e}");
    assert!(e.is_a("DataAccessResourceFailureException"));
}

#[tokio::test]
async fn jdbc_template_tests__equally_named_column() {
    let jt = template().await;
    let m = jt
        .query_for_map("select 'first value' as x, 'second value' as \"X\"", &[])
        .await
        .unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m.get("x"), Some(&SqlValue::from("first value")));
}

#[tokio::test]
async fn jdbc_template_tests__skip_further_rows_once_max_rows_has_been_reached_for_row_mapper() {
    let mut jt = template().await;
    jt.set_max_rows(2);
    let r: Vec<String> = jt
        .query(
            "select forename from custmr order by id",
            &|r: &Row<'_>, _| r.get::<String>(0),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(r, ["rod", "gary"]);
}

#[tokio::test]
async fn jdbc_template_tests__discard_further_rows_once_max_rows_has_been_reached_for_row_callback_handler()
 {
    let mut jt = template().await;
    jt.set_max_rows(2);
    let mut list = Vec::new();
    jt.query_each("select forename from custmr order by id", &[], |r| {
        list.push(r.get::<String>(0)?);
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(list, ["rod", "gary"]);
}

#[tokio::test]
async fn jdbc_template_tests__discard_further_rows_once_max_rows_has_been_reached_for_stream() {
    let mut jt = template().await;
    jt.set_max_rows(2);
    let list: Vec<String> = jt
        .query_for_stream(
            "select forename from custmr order by id",
            &|r: &Row<'_>, _| r.get::<String>(0),
            &[],
        )
        .await
        .unwrap()
        .collect();
    assert_eq!(list, ["rod", "gary"]);
}

// ------------------------------------------------------------------- JdbcTemplateQueryTests

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list() {
    let jt = template().await;
    let li = jt
        .query_for_maps("select age from custmr where id < 3 order by id", &[])
        .await
        .unwrap();
    assert_eq!(li.len(), 2, "All rows returned");
    assert_eq!(li[0].get("age"), Some(&SqlValue::I32(11)));
    assert_eq!(li[1].get("AGE"), Some(&SqlValue::I32(12)));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_empty_result() {
    let jt = template().await;
    let li = jt
        .query_for_maps("select age from custmr where id > 100", &[])
        .await
        .unwrap();
    assert!(li.is_empty());
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_single_row_and_column() {
    let jt = template().await;
    let li = jt
        .query_for_maps("select age from custmr where id = 1", &[])
        .await
        .unwrap();
    assert_eq!(li.len(), 1);
    assert_eq!(li[0].get("age"), Some(&SqlValue::I32(11)));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_integer_element() {
    let jt = template().await;
    let li: Vec<i32> = jt
        .query_for_list("select age from custmr where id = 1", &[])
        .await
        .unwrap();
    assert_eq!(li, [11]);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_map_with_single_row_and_column() {
    let jt = template().await;
    let m = jt
        .query_for_map("select age from custmr where id = 1", &[])
        .await
        .unwrap();
    assert_eq!(m.get("age"), Some(&SqlValue::I32(11)));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_throws_incorrect_result_size_for_more_than_one_row()
 {
    let jt = template().await;
    let e = jt
        .query_for_value::<String>("select forename from custmr", &[])
        .await
        .unwrap_err();
    assert!(e.is_a("IncorrectResultSizeDataAccessException"));
    assert_eq!(e.expected_size(), Some(1));
    assert_eq!(e.actual_size(), Some(3));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_row_mapper() {
    let jt = template().await;
    let v = jt
        .query_for_object(
            "select age from custmr where id = 1",
            &|r: &Row<'_>, _| r.get::<i32>(0),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(v, 11);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_stream_with_row_mapper() {
    let jt = template().await;
    let v: Vec<i32> = jt
        .query_for_stream(
            "select age from custmr where id = 1",
            &|r: &Row<'_>, _| r.get::<i32>(0),
            &[],
        )
        .await
        .unwrap()
        .collect();
    assert_eq!(v, [11]);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_string() {
    let jt = template().await;
    let s: String = jt
        .query_for_value("select forename from custmr where id = 3", &[])
        .await
        .unwrap();
    assert_eq!(s, " portia");
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_integer() {
    let jt = template().await;
    let v: i32 = jt
        .query_for_value("select age from custmr where id = 3", &[])
        .await
        .unwrap();
    assert_eq!(v, 13);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_integer_and_null() {
    let jt = template().await;
    let v: Option<i32> = jt.query_for_value("select null::int", &[]).await.unwrap();
    assert_eq!(v, None);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_int() {
    let jt = template().await;
    let v: i32 = jt
        .query_for_value("select count(*) from custmr", &[])
        .await
        .unwrap();
    assert_eq!(v, 3);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_long() {
    let jt = template().await;
    let v: i64 = jt
        .query_for_value("select count(*) from custmr", &[])
        .await
        .unwrap();
    assert_eq!(v, 3);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_args() {
    let jt = template().await;
    let li = jt
        .query_for_maps("select age from custmr where id < ? order by id", &args![3])
        .await
        .unwrap();
    assert_eq!(li.len(), 2);
    assert_eq!(li[0].get("age"), Some(&SqlValue::I32(11)));
    assert_eq!(li[1].get("age"), Some(&SqlValue::I32(12)));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_is_not_confused_by_named_parameter_prefix() {
    let jt = template().await;
    jt.execute(r#"create table "PREFIX:CUSTMR" (id int, age int); insert into "PREFIX:CUSTMR" values (1, 11), (2, 12);"#)
        .await
        .unwrap();
    let li = jt
        .query_for_maps(
            r#"SELECT AGE FROM "PREFIX:CUSTMR" WHERE ID < ? order by id"#,
            &args![3],
        )
        .await
        .unwrap();
    assert_eq!(li.len(), 2);
    assert_eq!(li[0].get("age"), Some(&SqlValue::I32(11)));
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_list_with_args_and_empty_result() {
    let jt = template().await;
    let li = jt
        .query_for_maps("select age from custmr where id > ?", &args![100])
        .await
        .unwrap();
    assert!(li.is_empty());
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_args_and_row_mapper() {
    let jt = template().await;
    let v = jt
        .query_for_object(
            "select age from custmr where id = ?",
            &|r: &Row<'_>, _| r.get::<i32>(0),
            &args![3],
        )
        .await
        .unwrap();
    assert_eq!(v, 13);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_object_with_args_and_integer() {
    let jt = template().await;
    let v: i32 = jt
        .query_for_value("select age from custmr where id = ?", &args![3])
        .await
        .unwrap();
    assert_eq!(v, 13);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_int_with_args() {
    let jt = template().await;
    let v: i32 = jt
        .query_for_value("select count(*) from custmr where id > ?", &args![1])
        .await
        .unwrap();
    assert_eq!(v, 2);
}

#[tokio::test]
async fn jdbc_template_query_tests__query_for_long_with_args() {
    let jt = template().await;
    let v: i64 = jt
        .query_for_value("select count(*) from custmr where id > ?", &args![1])
        .await
        .unwrap();
    assert_eq!(v, 2);
}

// --------------------------------------------------------- NamedParameterJdbcTemplateTests

#[derive(Debug, PartialEq)]
struct Customer {
    id: i32,
    forename: String,
}

impl FromRow for Customer {
    fn from_row(r: &Row<'_>) -> Result<Self, DataAccessError> {
        Ok(Customer {
            id: r.get_by_name("id")?,
            forename: r.get_by_name("forename")?,
        })
    }
}

async fn named() -> NamedParameterJdbcTemplate {
    NamedParameterJdbcTemplate::from_jdbc_template(template().await)
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__execute() {
    let t = named().await;
    let src = MapSqlParameterSource::new()
        .add_value("perfId", 1)
        .add_value("priceId", 1);
    let n = t
        .update("update custmr set age = :priceId where id = :perfId", &src)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__execute_array() {
    let t = named().await;
    let src = MapSqlParameterSource::new().add_list("ids", [1, 2]);
    let n = t
        .update("update custmr set age = 0 where id in (:ids)", &src)
        .await
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__execute_no_parameters() {
    let t = named().await;
    let n = t
        .update("update custmr set age = 0", &MapSqlParameterSource::new())
        .await
        .unwrap();
    assert_eq!(n, 3);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_with_row_callback_handler() {
    let t = named().await;
    let mut out = Vec::new();
    t.query_each(
        "select id, forename from custmr where id = :id",
        &MapSqlParameterSource::new().add_value("id", 1),
        |r| {
            out.push(Customer::from_row(r)?);
            Ok(())
        },
    )
    .await
    .unwrap();
    assert_eq!(
        out,
        [Customer {
            id: 1,
            forename: "rod".into()
        }]
    );
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_with_row_mapper() {
    let t = named().await;
    let out = t
        .query(
            "select id, forename from custmr where id = :id",
            &MapSqlParameterSource::new().add_value("id", 1),
            &row_mapper::<Customer>(),
        )
        .await
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].forename, "rod");
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_with_row_mapper_no_parameters() {
    let t = named().await;
    let out = t
        .query(
            "select id, forename from custmr order by id",
            &MapSqlParameterSource::new(),
            &row_mapper::<Customer>(),
        )
        .await
        .unwrap();
    assert_eq!(out.len(), 3);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__query_for_object_with_row_mapper() {
    let t = named().await;
    let c = t
        .query_for_object(
            "select id, forename from custmr where id = :id",
            &MapSqlParameterSource::new().add_value("id", 2),
            &row_mapper::<Customer>(),
        )
        .await
        .unwrap();
    assert_eq!(
        c,
        Customer {
            id: 2,
            forename: "gary".into()
        }
    );
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__update() {
    let t = named().await;
    let n = t
        .update(
            "update custmr set forename = :name where id = :id",
            &MapSqlParameterSource::new()
                .add_value("name", "x")
                .add_value("id", 3),
        )
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__batch_update_with_plain_map() {
    let t = named().await;
    let counts = t
        .batch_update(
            "update custmr set age = :age where id = :id",
            &[
                MapSqlParameterSource::new()
                    .add_value("id", 1)
                    .add_value("age", 50),
                MapSqlParameterSource::new()
                    .add_value("id", 2)
                    .add_value("age", 60),
            ],
        )
        .await
        .unwrap();
    assert_eq!(counts, [1, 1]);
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__batch_update_with_empty_map() {
    let t = named().await;
    let counts = t
        .batch_update("update custmr set age = :age where id = :id", &[])
        .await
        .unwrap();
    assert!(counts.is_empty());
}

#[tokio::test]
async fn named_parameter_jdbc_template_tests__batch_update_with_in_clause() {
    let t = named().await;
    let counts = t
        .batch_update(
            "delete from custmr where id = :id or id in (:ids)",
            &[
                MapSqlParameterSource::new()
                    .add_value("id", 1)
                    .add_list("ids", [2, 3]),
                MapSqlParameterSource::new()
                    .add_value("id", 4)
                    .add_list("ids", [5, 6]),
            ],
        )
        .await
        .unwrap();
    assert_eq!(counts, [3, 0]);
}

// --------------------------------------------------------- SimpleJdbcInsertIntegrationTests

async fn users_table(jt: &JdbcTemplate) {
    jt.execute(
        "create table users (id serial primary key, first_name text not null, last_name text not null)",
    )
    .await
    .unwrap();
}

fn jane() -> BTreeMap<String, SqlValue> {
    BTreeMap::from([
        ("first_name".to_string(), SqlValue::from("Jane")),
        ("last_name".to_string(), SqlValue::from("Smith")),
    ])
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__default_schema_tests__unquoted_identifiers_in_schema_tests__retrieve_column_names_from_metadata()
 {
    let jt = template().await;
    users_table(&jt).await;
    let insert = SimpleJdbcInsert::new(jt.data_source().clone())
        .with_table_name("users")
        .using_generated_key_columns(&["id"]);
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO users (first_name, last_name) VALUES(?, ?)"
    );
    let key = insert.execute_and_return_key(&jane()).await.unwrap();
    assert_eq!(key, 1);
    let n: i64 = jt
        .query_for_value("select count(*) from users", &[])
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__default_schema_tests__unquoted_identifiers_in_schema_tests__using_columns()
 {
    let jt = template().await;
    users_table(&jt).await;
    let insert = SimpleJdbcInsert::new(jt.data_source().clone())
        .with_table_name("users")
        .using_columns(&["first_name", "last_name"]);
    assert_eq!(insert.execute(&jane()).await.unwrap(), 1);
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__default_schema_tests__unquoted_identifiers_in_schema_tests__using_columns_and_quoted_identifiers()
 {
    let jt = template().await;
    users_table(&jt).await;
    let insert = SimpleJdbcInsert::new(jt.data_source().clone())
        .with_table_name("users")
        .using_columns(&["first_name", "last_name"])
        .using_quoted_identifiers();
    assert_eq!(
        insert.insert_string().await.unwrap(),
        "INSERT INTO \"users\" (\"first_name\", \"last_name\") VALUES(?, ?)"
    );
    assert_eq!(insert.execute(&jane()).await.unwrap(), 1);
}

#[tokio::test]
async fn simple_jdbc_insert_integration_tests__custom_schema_tests__unquoted_identifiers_in_schema_tests__using_columns_with_schema_name()
 {
    let (ds, schema) = common::fresh(common::DB_NAME, 2).await;
    let jt = JdbcTemplate::new(ds.clone());
    users_table(&jt).await;
    let insert = SimpleJdbcInsert::new(ds)
        .with_schema_name(&schema)
        .with_table_name("users")
        .using_columns(&["first_name", "last_name"]);
    assert_eq!(
        insert.insert_string().await.unwrap(),
        format!("INSERT INTO {schema}.users (first_name, last_name) VALUES(?, ?)")
    );
    assert_eq!(insert.execute(&jane()).await.unwrap(), 1);
}

#[tokio::test]
async fn key_holder_with_update_returning() {
    let jt = template().await;
    users_table(&jt).await;
    let mut kh = KeyHolder::new();
    jt.update_with_keys(
        "insert into users (first_name, last_name) values (?, ?)",
        &args!["a", "b"],
        &["id"],
        &mut kh,
    )
    .await
    .unwrap();
    assert_eq!(kh.key().unwrap(), Some(1));
}
