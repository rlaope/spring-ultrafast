use ultrafast_test::{SqlError, SqlScript, run_sql};

#[tokio::test]
async fn scripts_run_in_order_and_failure_rolls_back_prior_statements() {
    let url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| ultrafast_jdbc::DEFAULT_URL.to_owned());
    // One connection owns PostgreSQL's isolated, automatically removed pg_temp schema.
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sql/setup.sql");
    run_sql(
        &pool,
        &[
            SqlScript::File(&file),
            SqlScript::Inline("INSERT INTO pg_temp.fixtures VALUES ('after');"),
        ],
    )
    .await
    .unwrap();
    let err = run_sql(
        &pool,
        &[
            SqlScript::Inline("INSERT INTO pg_temp.fixtures VALUES ('rolled back');"),
            SqlScript::Inline("INSERT INTO pg_temp.fixtures VALUES ('conflict'), ('after');"),
        ],
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SqlError::Execute { index: 1, .. }));
    let rows: Vec<String> = sqlx::query_scalar("SELECT name FROM pg_temp.fixtures ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows, ["after", "semicolon; in a literal"]);
    pool.close().await;
}
