mod common;
use ultrafast_data_jpa::jpql::{self, Association, Entity, Parameter};
use ultrafast_orm::Pageable;
use ultrafast_orm::jdbc::SqlValue;

const ENTITIES: &[Entity<'_>] = &[
    Entity {
        name: "Employee",
        table: "employees",
        id: "id",
        columns: &[
            ("id", "employee_id"),
            ("name", "full_name"),
            ("modified_date", "modified_at"),
        ],
        joins: &[],
    },
    Entity {
        name: "Media",
        table: "media",
        id: "id",
        columns: &[("id", "id"), ("genre", "genre"), ("user", "user_id")],
        joins: &[],
    },
    Entity {
        name: "Owner",
        table: "owners",
        id: "id",
        columns: &[("id", "id"), ("lastName", "last_name")],
        joins: &[Association {
            property: "pets",
            target: "Pet",
            source_column: "id",
            target_column: "owner_id",
            collection: true,
        }],
    },
    Entity {
        name: "Pet",
        table: "pets",
        id: "id",
        columns: &[("id", "id"), ("name", "name"), ("ownerId", "owner_id")],
        joins: &[],
    },
];

#[test]
fn removes_order_by_from_count_query() {
    let query = jpql::compile(
        "SELECT e FROM Employee e where e.name = :name ORDER BY e.modified_date",
        ENTITIES,
    )
    .unwrap();
    assert!(
        query
            .select
            .sql
            .ends_with("ORDER BY t0.\"modified_at\" ASC")
    );
    let count = query.count.unwrap();
    assert_eq!(
        count.sql,
        "SELECT COUNT(t0.\"employee_id\") FROM \"employees\" t0 WHERE (t0.\"full_name\" = $1)"
    );
    assert_eq!(count.parameters, [Parameter::Named("name".into())]);
    let query = jpql::compile(
        "select distinct m.genre from Media m where m.user = ?1 OrDer  By   m.genre ASC",
        ENTITIES,
    )
    .unwrap();
    let count = query.count.unwrap();
    assert_eq!(
        count.sql,
        "SELECT COUNT(DISTINCT t0.\"genre\") FROM \"media\" t0 WHERE (t0.\"user_id\" = $1)"
    );
    assert_eq!(count.parameters, [Parameter::Positional(1)]);
}

#[test]
fn groups_on_mapped_columns_and_reuses_named_bind() {
    let query = jpql::compile("select o.lastName as surname, count(p.id) as n from Owner o left join o.pets p on p.name <> :skip where o.lastName <> :skip group by o.lastName having count(p.id) >= :min order by n desc", ENTITIES).unwrap();
    assert_eq!(
        query.select.sql,
        "SELECT t0.\"last_name\" AS \"surname\", COUNT(t1.\"id\") AS \"n\" FROM \"owners\" t0 LEFT JOIN \"pets\" t1 ON t0.\"id\" = t1.\"owner_id\" AND (t1.\"name\" <> $1) WHERE (t0.\"last_name\" <> $1) GROUP BY t0.\"last_name\" HAVING (COUNT(t1.\"id\") >= $2) ORDER BY \"n\" DESC"
    );
    assert_eq!(
        query.select.parameters,
        [
            Parameter::Named("skip".into()),
            Parameter::Named("min".into())
        ]
    );
    assert!(
        query.count.is_none(),
        "grouped pages require an explicit count query"
    );
}

#[test]
fn mysql_projection_and_count_bind_in_sql_occurrence_order() {
    use ultrafast_orm::{dialect::Dialect, jdbc::DatabaseDriver};
    let query = jpql::compile_for_dialect(
        "select coalesce(:projection, o.lastName) from Owner o where o.lastName <> :skip and o.lastName <> :projection",
        ENTITIES,
        Dialect(DatabaseDriver::MySql),
    ).unwrap();
    assert_eq!(
        query.select.sql,
        "SELECT COALESCE(?, t0.`last_name`) FROM `owners` t0 WHERE ((t0.`last_name` <> ?) AND (t0.`last_name` <> ?))"
    );
    let values = [
        (Parameter::Named("projection".into()), "P".into()),
        (Parameter::Named("skip".into()), "S".into()),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        query.select.bind(&values).unwrap(),
        ["P".into(), "S".into(), "P".into()]
    );
    assert_eq!(
        query.count.unwrap().bind(&values).unwrap(),
        ["S".into(), "P".into()]
    );
}

#[test]
fn rejects_unknown_properties_and_unlowered_grammar_at_source() {
    for invalid in [
        "from Owner o where o.unknown = :value",
        "select o from Owner o union select o from Owner o",
        "select o from Owner o left join fetch o.pets",
        "from Owner o where o.id = ?0",
        "from Owner o where o.id = ?1 and o.lastName = :name",
        "from Owner o where o.id = 1; delete from owners",
    ] {
        let diagnostic = jpql::compile(invalid, ENTITIES)
            .unwrap_err()
            .at("OwnerRepository.java", 23);
        assert!(
            diagnostic.starts_with("UF0200 unsupported "),
            "{diagnostic}"
        );
        assert!(
            diagnostic.contains(" at OwnerRepository.java:23"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("/issues/new?template=unsupported-api.yml&title="));
        assert!(
            diagnostic
                .ends_with("&fqn=org.springframework.data.jpa.repository.Query&uf-code=UF0200")
        );
    }
}

#[test]
fn rejects_fetch_shapes_that_would_drop_or_duplicate_entities() {
    let direct = "select o from Owner o join o.pets p order by o.id";
    let error = jpql::compile(direct, ENTITIES).unwrap_err();
    assert!(error.to_string().contains("de-duplication"));
    for invalid in [
        "select o.lastName from Owner o left join fetch o.pets",
        "select o from Owner o left join fetch o.pets p",
        "select o from Owner o left join fetch o.pets on o.id = 1",
        "select o from Owner o left join fetch o.pets left join o.pets p",
    ] {
        assert!(jpql::compile_fetch(invalid, ENTITIES).is_err(), "{invalid}");
    }
}

#[tokio::test]
async fn matches_hibernate_results() -> Result<(), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = common::open().await?;
    // MySQL does not support foreign keys on temporary tables; no constraint is tested here.
    let scripts = include_str!("hibernate/fixture.sql")
        .replace("CREATE TEMP TABLE", "CREATE TEMPORARY TABLE");
    let scripts = if dialect.is_mysql() {
        scripts.replace(" REFERENCES owners(id)", "")
    } else {
        scripts
    };
    jdbc.execute(&scripts).await?;
    let mut results = Vec::new();
    let mut genres_count = None;
    for line in include_str!("hibernate/queries.txt").lines() {
        let (case, text) = line.split_once('|').expect("case|JPQL");
        if case == "fetch" {
            let query = jpql::compile_fetch_for_dialect(text, ENTITIES, dialect)?;
            assert_eq!(query.association(), "pets");
            let rows = query.load(&jdbc, &Default::default()).await?;
            let mut capped = jdbc.clone();
            capped.set_max_rows(1);
            assert!(matches!(
                query.load(&capped, &Default::default()).await,
                Err(ultrafast_orm::jdbc::DataAccessError::InvalidDataAccessApiUsage(_))
            ));
            let rows = rows
                .into_iter()
                .map(|row| {
                    use ultrafast_orm::jdbc::FromSql;
                    let id = i32::from_sql(row.root[0].clone())?;
                    let name = String::from_sql(row.root[1].clone())?;
                    let mut pets = row
                        .related
                        .into_iter()
                        .map(|pet| String::from_sql(pet[1].clone()))
                        .collect::<Result<Vec<_>, _>>()?;
                    pets.sort();
                    Ok(format!("{id},{name}:{}", pets.join(",")))
                })
                .collect::<Result<Vec<_>, ultrafast_orm::jdbc::DataAccessError>>()?;
            results.push(format!("{case}={}", rows.join(";")));
            continue;
        }
        let query = jpql::compile_for_dialect(text, ENTITIES, dialect)?;
        let actual = match case {
            "owners" => {
                let args = query
                    .select
                    .bind(&[(Parameter::Named("pattern".into()), SqlValue::from("O'%"))].into())?;
                jdbc.query(
                    &query.select.sql,
                    &|row: &ultrafast_orm::jdbc::Row<'_>, _| {
                        Ok(format!("{},{}", row.get::<i32>(0)?, row.get::<String>(1)?))
                    },
                    &args,
                )
                .await?
                .join(";")
            }
            "groups" => {
                let args = query.select.bind(
                    &[
                        (Parameter::Named("min".into()), 0_i64.into()),
                        (Parameter::Named("skip".into()), "Milo".into()),
                    ]
                    .into(),
                )?;
                jdbc.query(
                    &query.select.sql,
                    &|row: &ultrafast_orm::jdbc::Row<'_>, _| {
                        Ok(format!("{},{}", row.get::<String>(0)?, row.get::<i64>(1)?))
                    },
                    &args,
                )
                .await?
                .join(";")
            }
            "genres-page" => {
                genres_count = query.count;
                let page = query.select.with_page(Pageable::new(1, 1)?);
                let args = page.bind(&[(Parameter::Positional(1), 1_i32.into())].into())?;
                jdbc.query_for_list::<String>(&page.sql, &args)
                    .await?
                    .join(";")
            }
            "genres-count" => {
                let count = genres_count
                    .take()
                    .expect("derived count from the preceding paged query");
                let args = count.bind(&[(Parameter::Positional(1), 1_i32.into())].into())?;
                let derived = jdbc.query_for_i64(&count.sql, &args).await?;
                let explicit = jdbc.query_for_i64(&query.select.sql, &args).await?;
                assert_eq!(derived, explicit);
                derived.to_string()
            }
            _ => panic!("unknown Hibernate case {case}"),
        };
        results.push(format!("{case}={actual}"));
    }
    let actual = results.join("\n") + "\n";
    print!("{actual}");
    assert_eq!(actual, include_str!("hibernate/results.txt"));
    Ok(())
}
