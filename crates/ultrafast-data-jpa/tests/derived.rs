mod common;
use ultrafast_data_jpa::derived::{Argument, DerivedQuery, Field, FieldKind};
use ultrafast_data_jpa::jpql::Entity;
use ultrafast_orm::{
    Pageable,
    dialect::Dialect,
    jdbc::{JdbcTemplate, SqlValue},
};

const USER: Entity<'_> = Entity {
    name: "User",
    table: "uf_data_jpa_user",
    id: "id",
    columns: &[("id", "id"), ("lastname", "surname"), ("active", "active")],
    joins: &[],
};
const FIELDS: &[Field<'_>] = &[
    Field {
        property: "id",
        kind: FieldKind::Scalar,
    },
    Field {
        property: "lastname",
        kind: FieldKind::Text,
    },
    Field {
        property: "active",
        kind: FieldKind::Boolean,
    },
];

#[tokio::test]
async fn renders_case_insensitive_prefix_disjunction_and_literal_wildcards()
-> Result<(), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = fixture().await?;
    let query = DerivedQuery::compile_for_dialect(
        "findByLastnameStartingWithIgnoreCaseAndActiveTrueOrIdOrderByIdDesc",
        &USER,
        FIELDS,
        dialect,
    )?;
    let statement = query.bind(
        &[
            Argument::Scalar("o%".into()),
            Argument::Scalar(2_i32.into()),
        ],
        Some(Pageable::new(0, 2)?),
    )?;
    let ids = jdbc
        .query(
            &statement.sql,
            &|row: &ultrafast_orm::jdbc::Row<'_>, _| row.get::<i32>(0),
            &statement.args,
        )
        .await?;
    assert_eq!(ids, [2, 1]);
    let count = jdbc
        .query_for_i64(statement.count_sql.as_deref().unwrap(), &statement.args)
        .await?;
    assert_eq!(count, 2);
    Ok(())
}

#[tokio::test]
async fn spring_null_parameter_and_collection_binding() -> Result<(), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = fixture().await?;
    let query =
        DerivedQuery::compile_for_dialect("findByLastnameOrderById", &USER, FIELDS, dialect)?;
    let statement = query.bind(&[Argument::Scalar(SqlValue::Null)], None)?;
    assert!(statement.args.is_empty());
    let values = jdbc
        .query(
            &statement.sql,
            &|row: &ultrafast_orm::jdbc::Row<'_>, _| row.get::<i32>(0),
            &statement.args,
        )
        .await?;
    assert_eq!(values, [5]);
    let query =
        DerivedQuery::compile_for_dialect("countDistinctUserByIdIn", &USER, FIELDS, dialect)?;
    let statement = query.bind(
        &[Argument::Collection(vec![
            1_i32.into(),
            1_i32.into(),
            3_i32.into(),
        ])],
        None,
    )?;
    assert_eq!(
        jdbc.query_for_i64(&statement.sql, &statement.args).await?,
        2
    );
    let empty = query.bind(&[Argument::Collection(vec![])], None)?;
    assert_eq!(jdbc.query_for_i64(&empty.sql, &empty.args).await?, 0);
    Ok(())
}

#[test]
fn rejects_unlowered_repository_operations_before_binding() {
    for method in [
        "findByLastnameNear",
        "findByLastnameEmpty",
        "findByActiveIgnoreCase",
        "deleteByLastname",
    ] {
        assert!(
            DerivedQuery::compile(method, &USER, FIELDS).is_err(),
            "unsupported {method}"
        );
    }
}

async fn fixture() -> Result<(JdbcTemplate, Dialect), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = common::open().await?;
    jdbc.execute("CREATE TEMPORARY TABLE uf_data_jpa_user (id INT PRIMARY KEY, surname TEXT, active BOOL NOT NULL)").await?;
    jdbc.execute("INSERT INTO uf_data_jpa_user VALUES (1, 'O%Neil', TRUE), (2, 'Smith', TRUE), (3, 'OCasey', TRUE), (4, 'O%Connor', FALSE), (5, NULL, FALSE)").await?;
    Ok((jdbc, dialect))
}
