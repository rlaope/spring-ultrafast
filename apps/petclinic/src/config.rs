//! Infrastructure beans. Spring Boot auto-configures these for the PetClinic
//! (`DataSourceAutoConfiguration`, `DataSourceTransactionManagerAutoConfiguration`,
//! `JdbcTemplateAutoConfiguration`, `SqlInitializationAutoConfiguration`,
//! `WebMvcAutoConfiguration` for `/webjars/**` and `/resources/**`); spring-ultrafast declares
//! them in an explicit `#[configuration]`.

use std::path::PathBuf;
use std::sync::Arc;

use ultrafast::context::StandardEnvironment;
use ultrafast::jdbc::{DataAccessError, DataSource, DataSourceTransactionManager, JdbcTemplate};
use ultrafast::tx::PlatformTransactionManager;
use ultrafast::{component, configuration};
use ultrafast_webmvc::resource::ResourceHandler;
use ultrafast_webmvc::web::{PathContainer, PathPatternParser};
use ultrafast_webmvc::{HandlerError, Reply, Request, controller};

/// `db/postgres/schema.sql` (idempotent, `CREATE TABLE IF NOT EXISTS`).
pub const SCHEMA_SQL: &str = include_str!("../resources/db/postgres/schema.sql");
/// `db/postgres/data.sql` (idempotent inserts).
pub const DATA_SQL: &str = include_str!("../resources/db/postgres/data.sql");

/// Spring Boot's data-access auto-configuration, written out.
#[configuration]
pub struct DataConfig;

#[configuration]
impl DataConfig {
    /// Spring Boot: `DataSource` from `spring.datasource.*`.
    #[bean]
    fn data_source(&self, env: Arc<StandardEnvironment>) -> Result<DataSource, DataAccessError> {
        DataSource::from_environment(&env)
    }

    /// Spring Boot: `DataSourceTransactionManager` (used by `#[transactional]`).
    #[bean("transactionManager", provides(dyn PlatformTransactionManager))]
    fn transaction_manager(&self, data_source: Arc<DataSource>) -> DataSourceTransactionManager {
        DataSourceTransactionManager::new((*data_source).clone())
    }

    /// Spring Boot: `JdbcTemplate`.
    #[bean]
    fn jdbc_template(&self, data_source: Arc<DataSource>) -> JdbcTemplate {
        JdbcTemplate::new((*data_source).clone())
    }
}

/// Spring Boot: `DataSourceScriptDatabaseInitializer` with `spring.sql.init.mode=always`
/// (the `postgres` profile): runs `schema.sql` then `data.sql` at startup. Turned off with
/// `spring.sql.init.mode=never`.
#[component]
pub struct SqlInitializer {
    jdbc: Arc<JdbcTemplate>,
    #[value("${spring.sql.init.mode:always}")]
    mode: String,
}

#[component]
impl SqlInitializer {
    #[post_construct]
    async fn initialize(&self) -> Result<(), DataAccessError> {
        if self.mode.trim().eq_ignore_ascii_case("never") {
            return Ok(());
        }
        self.jdbc.execute(SCHEMA_SQL).await?;
        self.jdbc.execute(DATA_SQL).await
    }
}

/// Spring Boot: the `/webjars/**` (from the webjar jars) and `/resources/**` (`static/`)
/// resource handlers with `spring.web.resources.cache.cachecontrol.max-age=12h`. The
/// PetClinic's assets live under `static/resources`, and the two webjars it uses (Bootstrap,
/// Font Awesome) are copied under `static/webjars`.
#[controller]
pub struct ResourceController {
    #[value("${spring.web.resources.static-locations:static}")]
    static_location: String,
    #[value("${spring.web.resources.cache.cachecontrol.max-age:12h}")]
    max_age: String,
}

/// Spring Boot `DurationStyle.SIMPLE` for the values `max-age` takes (`12h`, `30m`, `60s`,
/// `3600`), in seconds.
pub fn parse_duration_seconds(value: &str) -> Option<u64> {
    let v = value.trim();
    let split = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
    let (n, unit) = v.split_at(split);
    let n: u64 = n.parse().ok()?;
    Some(match unit.trim().to_ascii_lowercase().as_str() {
        "" | "s" => n,
        "ms" => n / 1000,
        "m" => n * 60,
        "h" => n * 3600,
        "d" => n * 86_400,
        _ => return None,
    })
}

#[controller]
impl ResourceController {
    fn serve(&self, req: &Request, pattern: &str, dir: &str) -> Result<Reply, HandlerError> {
        let base = PathBuf::from(self.static_location.trim().trim_start_matches("file:"));
        let pattern = PathPatternParser::new()
            .parse(pattern)
            .map_err(|e| -> HandlerError { e.to_string().into() })?;
        let handler = ResourceHandler::new(pattern, vec![base.join(dir)]);
        let reply = handler.handle(req, &PathContainer::parse_path(req.path()))?;
        let ok = reply.status.is_none_or(|s| s.value() == 200);
        Ok(match parse_duration_seconds(&self.max_age) {
            Some(secs) if ok => reply.with_header("Cache-Control", format!("max-age={secs}")),
            _ => reply,
        })
    }

    /// `GET /resources/**`.
    #[get_mapping("/resources/**")]
    #[response_body]
    fn resources(&self, req: &Request) -> Result<Reply, HandlerError> {
        self.serve(req, "/resources/**", "resources")
    }

    /// `GET /webjars/**`.
    #[get_mapping("/webjars/**")]
    #[response_body]
    fn webjars(&self, req: &Request) -> Result<Reply, HandlerError> {
        self.serve(req, "/webjars/**", "webjars")
    }
}
