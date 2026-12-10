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

// Port the Spring Data JPA 4.2.0 UserRepositoryTests cases against real SQL. The
// row values are from setUp(); these tests run on the PostgreSQL and MySQL paths.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct UpstreamUser {
    id: i32,
    firstname: String,
    lastname: String,
    email: String,
    age: i32,
}

const UPSTREAM_ROWS: [(i32, &str, &str, &str, i32); 4] = [
    (1, "Oliver", "Gierke", "gierke@synyx.de", 28),
    (2, "Joachim", "Arrasz", "arrasz@synyx.de", 35),
    (3, "Dave", "Matthews", "no@email.com", 43),
    (4, "kevin", "raymond", "no@gmail.com", 31),
];

const UPSTREAM_USER: Entity<'_> = Entity {
    name: "User",
    table: "uf_upstream_user",
    id: "id",
    columns: &[
        ("id", "id"),
        ("firstname", "firstname"),
        ("lastname", "lastname"),
        ("emailAddress", "email"),
        ("age", "age"),
    ],
    joins: &[],
};

fn upstream_user(index: usize) -> UpstreamUser {
    let (id, firstname, lastname, email, age) = UPSTREAM_ROWS[index];
    UpstreamUser {
        id,
        firstname: firstname.into(),
        lastname: lastname.into(),
        email: email.into(),
        age,
    }
}

struct UpstreamRepository(JdbcTemplate, Dialect);

impl UpstreamRepository {
    async fn seed() -> Result<Self, Box<dyn std::error::Error>> {
        let (jdbc, dialect) = common::open().await?;
        // Preserve the upstream H2 fixture's case-sensitive LIKE and sort across engines.
        let text = if dialect.is_mysql() {
            "VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin"
        } else {
            "TEXT COLLATE \"C\""
        };
        jdbc.execute(&format!("CREATE TEMPORARY TABLE uf_upstream_user (id INT PRIMARY KEY, firstname {text}, lastname {text}, email {text}, age INT)")).await?;
        let markers = if dialect.is_mysql() {
            "?, ?, ?, ?, ?"
        } else {
            "$1, $2, $3, $4, $5"
        };
        for (id, firstname, lastname, email, age) in UPSTREAM_ROWS {
            jdbc.update(
                &format!("INSERT INTO uf_upstream_user VALUES ({markers})"),
                &[
                    id.into(),
                    firstname.into(),
                    lastname.into(),
                    email.into(),
                    age.into(),
                ],
            )
            .await?;
        }
        Ok(Self(jdbc, dialect))
    }

    fn statement(
        &self,
        method: &str,
        argument: Option<&str>,
        page: Option<Pageable>,
    ) -> Result<ultrafast_data_jpa::derived::Statement, ultrafast_data_jpa::derived::Error> {
        let fields: Vec<_> = UPSTREAM_USER
            .columns
            .iter()
            .map(|&(property, _)| Field {
                property,
                kind: if matches!(property, "id" | "age") {
                    FieldKind::Scalar
                } else {
                    FieldKind::Text
                },
            })
            .collect();
        DerivedQuery::compile_for_dialect(method, &UPSTREAM_USER, &fields, self.1)?.bind(
            &argument
                .map(|value| Argument::Scalar(value.into()))
                .into_iter()
                .collect::<Vec<_>>(),
            page,
        )
    }

    async fn users(
        &self,
        statement: &ultrafast_data_jpa::derived::Statement,
    ) -> Result<Vec<UpstreamUser>, ultrafast_orm::jdbc::DataAccessError> {
        self.0
            .query(
                &statement.sql,
                &|row: &ultrafast_orm::jdbc::Row<'_>, _| {
                    Ok(UpstreamUser {
                        id: row.get(0)?,
                        firstname: row.get(1)?,
                        lastname: row.get(2)?,
                        email: row.get(3)?,
                        age: row.get(4)?,
                    })
                },
                &statement.args,
            )
            .await
    }
}

#[tokio::test]
async fn test_find_by_lastname() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    assert_eq!(
        repository
            .users(&repository.statement("findByLastname", Some("Gierke"), None)?)
            .await?,
        [upstream_user(0)]
    );
    Ok(())
}

#[tokio::test]
async fn executes_like_and_order_by_correctly() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    assert_eq!(
        repository
            .users(&repository.statement(
                "findByLastnameLikeOrderByFirstnameDesc",
                Some("%r%"),
                None
            )?)
            .await?,
        [upstream_user(3), upstream_user(0), upstream_user(1)]
    );
    Ok(())
}

#[tokio::test]
async fn executes_not_like_correctly() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    let mut actual = repository
        .users(&repository.statement("findByLastnameNotLike", Some("%er%"), None)?)
        .await?;
    actual.sort_unstable();
    assert_eq!(
        actual,
        [upstream_user(1), upstream_user(2), upstream_user(3)]
    );
    Ok(())
}

#[tokio::test]
async fn executes_simple_not_correctly() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    let mut actual = repository
        .users(&repository.statement("findByLastnameNot", Some("Gierke"), None)?)
        .await?;
    actual.sort_unstable();
    assert_eq!(
        actual,
        [upstream_user(1), upstream_user(2), upstream_user(3)]
    );
    Ok(())
}

#[tokio::test]
async fn executes_derived_count_query_to_long() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    let statement = repository.statement("countByLastname", Some("Matthews"), None)?;
    assert_eq!(
        repository
            .0
            .query_for_i64(&statement.sql, &statement.args)
            .await?,
        1
    );
    Ok(())
}

#[tokio::test]
async fn executes_derived_count_query_to_int() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    let statement = repository.statement("countUsersByFirstname", Some("Dave"), None)?;
    let count: i32 = repository
        .0
        .query_for_i64(&statement.sql, &statement.args)
        .await?
        .try_into()?;
    assert_eq!(count, 1);
    Ok(())
}

#[tokio::test]
async fn executes_derived_exists_query() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    for (lastname, exists) in [("Matthews", true), ("Hans Peter", false)] {
        let statement = repository.statement("existsByLastname", Some(lastname), None)?;
        let found: bool = repository
            .0
            .query_for_value(&statement.sql, &statement.args)
            .await?;
        assert_eq!(found, exists);
    }
    Ok(())
}

#[tokio::test]
async fn pageable_query_reports_total_from_count() -> Result<(), Box<dyn std::error::Error>> {
    let repository = UpstreamRepository::seed().await?;
    for (index, size, rows) in [(0, 4, 4), (10, 10, 0)] {
        let request = Pageable::new(index, size)?;
        let statement = repository.statement("findAllBy", None, Some(request))?;
        let users = repository.users(&statement).await?;
        let count_query = statement.count_sql.as_deref().unwrap();
        let page = ultrafast_orm::Page::from_content(
            users,
            request,
            repository.0.query_for_i64(count_query, &statement.args),
        )
        .await?;
        assert_eq!(page.content.len(), rows);
        assert_eq!(page.total_elements, 4);
    }
    Ok(())
}

async fn fixture() -> Result<(JdbcTemplate, Dialect), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = common::open().await?;
    jdbc.execute("CREATE TEMPORARY TABLE uf_data_jpa_user (id INT PRIMARY KEY, surname TEXT, active BOOL NOT NULL)").await?;
    jdbc.execute("INSERT INTO uf_data_jpa_user VALUES (1, 'O%Neil', TRUE), (2, 'Smith', TRUE), (3, 'OCasey', TRUE), (4, 'O%Connor', FALSE), (5, NULL, FALSE)").await?;
    Ok((jdbc, dialect))
}
