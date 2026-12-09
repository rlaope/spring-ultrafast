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

#[tokio::test]
async fn server_init_applies_separate_credentials_and_runs_only_in_always_mode()
-> Result<(), BoxError> {
    use ultrafast_jdbc::{DEFAULT_URL, DatabaseUrl};

    let target = std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned());
    let driver = target.parse::<DatabaseUrl>()?.driver();
    let (prefix, raw) = target
        .strip_prefix("jdbc:")
        .map_or(("", target.as_str()), |url| ("jdbc:", url));
    let mut url: url::Url = raw.parse()?;
    // These are dedicated test-service accounts; fixtures use plain ASCII credentials.
    let username = url.username().to_owned();
    let password = url
        .password()
        .ok_or("Test URL must have separate username and password")?
        .to_owned();
    assert!(!username.is_empty());
    url.set_username("invalid_fixture_user")
        .map_err(|_| "Test URL requires an authority")?;
    url.set_password(Some("invalid_fixture_password"))
        .map_err(|_| "Test URL requires an authority")?;
    for mode in ["embedded", "always"] {
        let env = BootEnvironment::new().without_system_environment().args([
            format!("--spring.datasource.url={prefix}{url}"),
            format!("--spring.datasource.username={username}"),
            format!("--spring.datasource.password={password}"),
            "--spring.datasource.hikari.maximum-pool-size=1".into(),
            format!("--spring.sql.init.mode={mode}"),
            "--spring.main.banner-mode=off".into(),
        ]);
        let plan = register(
            Plan::new(),
            SqlResources::new()
                .packaged(
                    "schema.sql",
                    "CREATE TEMPORARY TABLE uf_boot_credential_check (id INT PRIMARY KEY);",
                )
                .packaged(
                    "data.sql",
                    "INSERT INTO uf_boot_credential_check VALUES (7);",
                ),
        );
        let ctx = SpringApplication::new(plan).environment(env).run().await?;
        let jdbc = ctx.get_bean_named::<JdbcTemplate>("jdbcTemplate")?;
        assert_eq!(jdbc.data_source().driver(), driver);
        let server: String = jdbc.query_for_value("SELECT VERSION()", &[]).await?;
        println!("Boot JDBC server: {server}");
        let row = jdbc
            .query_for_i64("SELECT id FROM uf_boot_credential_check", &[])
            .await;
        if mode == "always" {
            assert_eq!(row?, 7);
        } else {
            assert!(row.is_err());
        }
        ctx.close_async().await;
    }
    Ok(())
}
