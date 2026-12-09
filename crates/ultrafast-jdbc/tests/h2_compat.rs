use std::fmt::Write as _;

use ultrafast_jdbc::DatabaseUrl;
use ultrafast_jdbc::h2::{H2DataSource, H2Script, ScriptSource};

const PETCLINIC: &[ScriptSource<'_>] = &[
    ScriptSource {
        file: "db/h2/schema.sql",
        sql: include_str!("h2-fixtures/petclinic-schema.sql"),
    },
    ScriptSource {
        file: "db/h2/data.sql",
        sql: include_str!("h2-fixtures/petclinic-data.sql"),
    },
];
const REALWORLD: &[ScriptSource<'_>] = &[ScriptSource {
    file: "schema.sql",
    sql: include_str!("h2-fixtures/realworld-schema.sql"),
}];

async fn open(url: &str, scripts: &[ScriptSource<'_>]) -> H2DataSource {
    let url: DatabaseUrl = url.parse().unwrap();
    let ds = H2DataSource::connect(&url).await.unwrap();
    ds.initialize(&H2Script::compile(scripts).unwrap())
        .await
        .unwrap();
    ds
}

#[tokio::test]
async fn petclinic_h2_vet_data_matches_java_h2() {
    let ds = open(
        "jdbc:h2:mem:petclinic;DB_CLOSE_DELAY=-1;DB_CLOSE_ON_EXIT=FALSE",
        PETCLINIC,
    )
    .await;
    // The PetClinic schema can be initialized more than once (DROP TABLE t IF EXISTS).
    ds.initialize(&H2Script::compile(PETCLINIC).unwrap())
        .await
        .unwrap();
    let rows: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT v.id, v.first_name, v.last_name, s.name FROM vets v
         LEFT JOIN vet_specialties vs ON vs.vet_id = v.id
         LEFT JOIN specialties s ON s.id = vs.specialty_id ORDER BY v.id, s.name",
    )
    .fetch_all(ds.clone().pool())
    .await
    .unwrap();
    let mut tsv = String::new();
    for (id, first, last, specialty) in rows {
        writeln!(
            tsv,
            "{id}\t{first}\t{last}\t{}",
            specialty.as_deref().unwrap_or("-")
        )
        .unwrap();
    }
    assert_eq!(tsv, include_str!("h2-fixtures/vets.tsv"));
    // PetClinic adds these constraints with ALTER TABLE. They cannot be dropped during translation.
    let duplicate = sqlx::query("INSERT INTO pets (name, type_id, owner_id) VALUES ('leo', 1, 1)")
        .execute(ds.pool())
        .await
        .unwrap_err();
    assert!(duplicate.as_database_error().unwrap().is_unique_violation());
    let orphan = sqlx::query("INSERT INTO vet_specialties VALUES (999999, 1)")
        .execute(ds.pool())
        .await
        .unwrap_err();
    assert!(
        orphan
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    let other = open("jdbc:h2:mem:petclinic", &[]).await;
    assert!(
        sqlx::query("SELECT id FROM vets")
            .fetch_one(other.pool())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn realworld_h2_schema_preserves_identity_defaults_and_cascade() {
    let ds = open(
        "jdbc:h2:mem:test;DB_CLOSE_DELAY=-1;MODE=PostgreSQL;DATABASE_TO_LOWER=TRUE",
        REALWORLD,
    )
    .await;
    let insert = "INSERT INTO users(name, email, password) VALUES (?, ?, ?) RETURNING id";
    let user: i64 = sqlx::query_scalar(insert)
        .bind("A")
        .bind("a@ex.test")
        .bind("example")
        .fetch_one(ds.pool())
        .await
        .unwrap();
    assert_eq!(user, 1000);
    // CREATE TABLE IF NOT EXISTS must not reset an identity on subsequent initializations.
    ds.initialize(&H2Script::compile(REALWORLD).unwrap())
        .await
        .unwrap();
    let other: i64 = sqlx::query_scalar(insert)
        .bind("B")
        .bind("b@ex.test")
        .bind("example")
        .fetch_one(ds.pool())
        .await
        .unwrap();
    assert_eq!(other, 1001);
    let created: (i64, chrono::NaiveDateTime) = sqlx::query_as(
        "INSERT INTO articles(author_id, title, slug, description, body) VALUES (?, ?, ?, ?, ?) RETURNING id, created_at"
    ).bind(user).bind("Title").bind("title").bind("Description").bind("Body")
        .fetch_one(ds.pool()).await.unwrap();
    assert_eq!(created.0, 1000);
    sqlx::query("INSERT INTO article_favorites VALUES (?, ?)")
        .bind(created.0)
        .bind(other)
        .execute(ds.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(other)
        .execute(ds.pool())
        .await
        .unwrap();
    let favorites: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM article_favorites")
        .fetch_one(ds.pool())
        .await
        .unwrap();
    assert_eq!(favorites, 0);
}

#[tokio::test]
async fn h2_failed_initialization_rolls_back_the_whole_script() {
    let ds = open("jdbc:h2:mem:rollback", &[]).await;
    let script = H2Script::compile(&[ScriptSource {
        file: "db/data.sql",
        sql: "CREATE TABLE t (id INTEGER PRIMARY KEY);\nINSERT INTO t VALUES (1), (1);",
    }])
    .unwrap();
    let error = ds.initialize(&script).await.unwrap_err();
    assert!(error.to_string().contains("db/data.sql:2"));
    let table_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name = 't'")
            .fetch_one(ds.pool())
            .await
            .unwrap();
    assert_eq!(table_count, 0);
}

#[test]
fn rejects_unsupported_initialization_before_opening_a_pool() {
    for bad in [
        "CREATE SEQUENCE sample",
        "SET MODE Oracle",
        "CREATE TABLE t (n SERIAL)",
        "CREATE TABLE t (id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY)",
        "CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (DEFAULT)",
        "CREATE TABLE t (n INTEGER); INSERT INTO t VALUES ('unclosed)",
        "CREATE TABLE t (n INTEGER); INSERT INTO t SELECT * FROM x",
        "CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1); ALTER TABLE t ADD CONSTRAINT uq UNIQUE(n)",
    ] {
        let sql = format!("-- source comment\n\n{bad};");
        let err = H2Script::compile(&[ScriptSource {
            file: "db/test.sql",
            sql: &sql,
        }])
        .unwrap_err();
        assert_eq!((err.file.as_str(), err.line), ("db/test.sql", 3));
        assert!(err.to_string().starts_with("UF0300 unsupported H2"));
        let diagnostic = err.to_string();
        assert!(diagnostic.contains("issues/new?template=unsupported-api.yml"));
        assert!(diagnostic.ends_with("&fqn=org.h2.Driver&uf-code=UF0300"));
    }
}

#[tokio::test]
async fn h2_lexer_preserves_semicolons_and_comment_markers_in_strings() {
    let sql = "/* ; */ CREATE TABLE t (id INTEGER GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, s VARCHAR(50));\n-- ;\nINSERT INTO t (s,id) VALUES ('O''Neil; -- /* 猫 */', DEFAULT);";
    let ds = open(
        "jdbc:h2:mem:quoted",
        &[ScriptSource {
            file: "schema.sql",
            sql,
        }],
    )
    .await;
    let row: (i64, String) = sqlx::query_as("SELECT id, s FROM t")
        .fetch_one(ds.pool())
        .await
        .unwrap();
    assert_eq!(row, (1, "O'Neil; -- /* 猫 */".into()));
}

#[tokio::test]
async fn jdbc_routes_embedded_dates_and_read_only_transactions()
-> Result<(), Box<dyn std::error::Error>> {
    use chrono::NaiveDate;
    use std::sync::Arc;
    use ultrafast_jdbc::{DataSource, DataSourceTransactionManager, JdbcTemplate};
    use ultrafast_tx::{TransactionDefinition, TransactionTemplate};

    let ds = DataSource::from_h2(open("jdbc:h2:mem:jdbc", PETCLINIC).await);
    let jdbc = JdbcTemplate::new(ds.clone());
    let date = jdbc
        .query_for_value::<NaiveDate>("SELECT birth_date FROM pets WHERE id = ?", &[1.into()])
        .await?;
    assert_eq!(date.to_string(), "2010-09-07");
    let tx = TransactionTemplate::with_definition(
        Arc::new(DataSourceTransactionManager::new(ds)),
        TransactionDefinition {
            read_only: true,
            ..Default::default()
        },
    );
    let inside = &jdbc;
    let vets = tx
        .execute(|_| async move {
            let n = inside
                .query_for_i64("SELECT COUNT(*) FROM vets", &[])
                .await?;
            assert!(
                inside
                    .update("DELETE FROM vets WHERE id = ?", &[1.into()])
                    .await
                    .is_err()
            );
            Ok::<_, ultrafast_jdbc::DataAccessError>(n)
        })
        .await?;
    assert_eq!(vets, 6);
    assert_eq!(
        jdbc.update(
            "UPDATE vets SET first_name = ? WHERE id = ?",
            &["Jim".into(), 1.into()]
        )
        .await?,
        1
    );
    assert_eq!(
        jdbc.query_for_value::<String>("SELECT first_name FROM vets WHERE id = ?", &[1.into()])
            .await?,
        "Jim"
    );
    Ok(())
}
