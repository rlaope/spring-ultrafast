use sqlx::postgres::PgPoolOptions;
use ultrafast_orm::{
    dialect::Dialect,
    jdbc::{
        DEFAULT_URL, DataSource, DatabaseDriver, DatabaseUrl, JdbcTemplate, mysql::MySqlDataSource,
    },
};

pub(crate) async fn open() -> Result<(JdbcTemplate, Dialect), Box<dyn std::error::Error>> {
    let url: DatabaseUrl = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_URL.into())
        .parse()?;
    let ds = match url.driver() {
        DatabaseDriver::PostgreSql => DataSource::from_pool(
            PgPoolOptions::new()
                .max_connections(1)
                .connect_with(url.postgres_options()?)
                .await?,
        ),
        DatabaseDriver::MySql | DatabaseDriver::MariaDb => {
            DataSource::from_mysql(MySqlDataSource::connect(&url, None, None, 1).await?)
        }
        DatabaseDriver::H2 => {
            return Err("Repository server contracts require PostgreSQL, MySQL or MariaDB".into());
        }
    };
    let dialect = Dialect(ds.driver());
    let jdbc = JdbcTemplate::new(ds);
    let version: String = jdbc.query_for_value("SELECT VERSION()", &[]).await?;
    match url.driver() {
        DatabaseDriver::PostgreSql => assert!(version.starts_with("PostgreSQL 17."), "{version}"),
        DatabaseDriver::MySql => assert!(version.starts_with("8.4."), "{version}"),
        DatabaseDriver::MariaDb => assert!(
            version.starts_with("11.4.") && version.contains("MariaDB"),
            "{version}"
        ),
        DatabaseDriver::H2 => unreachable!(),
    }
    println!("Repository contract engine: {version}");
    Ok((jdbc, dialect))
}
