#![cfg(feature = "jdbc")]

use ultrafast_boot::{
    BootEnvironment, Plan, SpringApplication,
    jdbc::{SqlResources, register},
};
use ultrafast_context::{DefaultListableBeanFactory, core::BoxError};
use ultrafast_jdbc::{DataSource, DatabaseDriver, JdbcTemplate};

#[tokio::test]
async fn uses_an_isolated_embedded_database_and_initializes_schema_before_data()
-> Result<(), BoxError> {
    let resources = SqlResources::new()
        .packaged("schema-h2.sql", "CREATE TABLE parents (id INTEGER PRIMARY KEY);")
        .packaged("schema.sql", "CREATE TABLE children (id INTEGER PRIMARY KEY, parent INTEGER NOT NULL); ALTER TABLE children ADD CONSTRAINT child_parent FOREIGN KEY (parent) REFERENCES parents(id);")
        .packaged("data-h2.sql", "INSERT INTO parents VALUES (3);")
        .packaged("data.sql", "INSERT INTO children VALUES (7, 3);");
    let ctx = SpringApplication::new(register(Plan::new(), resources))
        .environment(BootEnvironment::new().without_system_environment().args([
            "--spring.sql.init.platform=h2",
            "--spring.main.banner-mode=off",
        ]))
        .run()
        .await?;
    let ds = ctx.get_bean_named::<DataSource>("dataSource")?;
    let jdbc = ctx.get_bean_named::<JdbcTemplate>("jdbcTemplate")?;
    assert_eq!(ds.driver(), DatabaseDriver::H2);
    assert_eq!(ds.resource_key(), jdbc.data_source().resource_key());
    assert_eq!(
        jdbc.query_for_i64(
            "SELECT c.id FROM children c JOIN parents p ON p.id = c.parent",
            &[]
        )
        .await?,
        7
    );
    let other = DataSource::connect("jdbc:h2:mem:testdb").await?;
    assert!(
        JdbcTemplate::new(other)
            .query_for_i64("SELECT COUNT(*) FROM parents", &[])
            .await
            .is_err()
    );
    ctx.close_async().await;
    Ok(())
}

#[test]
fn preflight_validates_urls_options_and_sql_at_their_original_locations() -> Result<(), BoxError> {
    let schema = "CREATE TABLE supported (id INTEGER PRIMARY KEY);\nCREATE ALIAS FUNCTION_NAME FOR 'java.lang.Math.abs';";
    let factory = DefaultListableBeanFactory::new();
    let environment = |args: &[&str]| {
        BootEnvironment::new()
            .without_system_environment()
            .args(args.iter().copied())
            .build()
    };
    let plan = register(
        Plan::new(),
        SqlResources::new()
            .packaged_at("schema.sql", "app/sql/migrations.sql", schema)
            .property_origin("spring.datasource.url", "app/application.properties", 4)
            .property_origin(
                "spring.sql.init.separator",
                "app/application.properties",
                12,
            ),
    );
    for (args, headline) in [
        (
            vec!["--spring.datasource.url=jdbc:h2:file:db"],
            "UF0300 unsupported spring.datasource.url: InvalidDataAccessResourceUsageException: Unsupported H2 URL: only jdbc:h2:mem: is supported at app/application.properties:4",
        ),
        (
            vec!["--spring.datasource.url=jdbc:mysql://db/test?unknown=1"],
            "UF0300 unsupported spring.datasource.url: InvalidDataAccessResourceUsageException: Unsupported MySQL connection URL option at app/application.properties:4",
        ),
        (
            vec!["--spring.datasource.url=jdbc:postgresql://db/test?unknown=1"],
            "UF0300 unsupported spring.datasource.url: InvalidDataAccessResourceUsageException: Unsupported PostgreSQL connection URL option at app/application.properties:4",
        ),
        (
            vec!["--spring.sql.init.separator=//"],
            "UF0100 unsupported spring.sql.init.separator: only the default SQL separator is supported at app/application.properties:12",
        ),
    ] {
        let report = plan
            .evaluate_build(&environment(&args)?, &factory)
            .unwrap_err()
            .to_string();
        assert_eq!(report.lines().next(), Some(headline));
        assert!(report.contains("issues/new?template=unsupported-api.yml"));
    }
    let report = plan
        .evaluate_build(&environment(&[])?, &factory)
        .unwrap_err()
        .to_string();
    assert!(report.starts_with("UF0300 unsupported H2 "), "{report}");
    assert!(
        report.contains(" at app/sql/migrations.sql:2\n"),
        "{report}"
    );
    assert_eq!(factory.get_bean_definition_count(), 0);
    for args in [
        [
            "--spring.datasource.url=jdbc:postgresql://db/test",
            "--spring.sql.init.mode=embedded",
        ],
        [
            "--spring.datasource.url=jdbc:mysql://db/test",
            "--spring.sql.init.mode=embedded",
        ],
        [
            "--spring.datasource.url=jdbc:mariadb://db/test",
            "--spring.sql.init.mode=embedded",
        ],
        [
            "--spring.datasource.url=jdbc:h2:mem:test",
            "--spring.sql.init.mode=never",
        ],
    ] {
        let factory = DefaultListableBeanFactory::new();
        assert!(
            plan.evaluate_build(&environment(&args)?, &factory)?
                .iter()
                .any(|name| name == ultrafast_boot::jdbc::DATA_SOURCE)
        );
    }
    Ok(())
}
