//! JDBC DataSource selection, template, transaction manager and SQL initialization.

use std::{collections::BTreeMap, fs, path::Path, sync::Arc, time::Duration};

use sqlx::{Database, Executor, Pool, pool::PoolOptions};
use sqlx::{mysql::MySqlConnectOptions, postgres::PgConnectOptions};
use ultrafast_context::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, StandardEnvironment, beans::Callback,
};
use ultrafast_jdbc::{
    DataSource, DataSourceTransactionManager, DatabaseDriver, DatabaseUrl,
    NamedParameterJdbcTemplate,
    h2::{H2DataSource, H2Script, ScriptSource},
    mysql::MySqlDataSource,
};
use ultrafast_tx::PlatformTransactionManager;

pub use ultrafast_jdbc::JdbcTemplate;

use crate::{AutoConfiguration, BeanSelector, BootError, Condition, Plan};

pub const DATA_SOURCE: &str =
    "org.springframework.boot.jdbc.autoconfigure.DataSourceAutoConfiguration";
pub const JDBC_TEMPLATE: &str =
    "org.springframework.boot.jdbc.autoconfigure.JdbcTemplateAutoConfiguration";
pub const TRANSACTION_MANAGER: &str =
    "org.springframework.boot.jdbc.autoconfigure.DataSourceTransactionManagerAutoConfiguration";
pub const SQL_INIT: &str =
    "org.springframework.boot.sql.autoconfigure.init.SqlInitializationAutoConfiguration";

/// The packaged SQL text resolved from the app's build resources.
#[derive(Default)]
pub struct SqlResources {
    scripts: BTreeMap<String, Script>,
    origins: BTreeMap<String, (String, usize)>,
}

struct Script {
    file: String,
    sql: String,
}

impl Script {
    fn source(&self) -> ScriptSource<'_> {
        ScriptSource {
            file: &self.file,
            sql: &self.sql,
        }
    }
}

impl SqlResources {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn packaged(self, path: impl Into<String>, contents: impl Into<String>) -> Self {
        let path = path.into();
        let file = format!("src/main/resources/{path}");
        self.packaged_at(path, file, contents)
    }

    /// Supply the original resource path when it differs from the classpath key.
    pub fn packaged_at(
        mut self,
        path: impl Into<String>,
        file: impl Into<String>,
        contents: impl Into<String>,
    ) -> Self {
        self.scripts.insert(
            path.into(),
            Script {
                file: file.into(),
                sql: contents.into(),
            },
        );
        self
    }

    /// The build planner supplies the winning property's original file and line.
    pub fn property_origin(
        mut self,
        property: impl Into<String>,
        file: impl Into<String>,
        line: usize,
    ) -> Self {
        self.origins.insert(property.into(), (file.into(), line));
        self
    }

    fn error(&self, code: &str, key: &str, message: impl std::fmt::Display) -> BootError {
        let detail = format!("{key}: {message}");
        BootError::Config(match self.origins.get(key) {
            Some((file, line)) => crate::unsupported(code, &detail, file, *line),
            None => format!("{code} unsupported {detail}"),
        })
    }

    fn load(&self, location: &str) -> Result<Option<Script>, BootError> {
        let (location, optional) = location
            .strip_prefix("optional:")
            .map_or((location, false), |s| (s, true));
        let script = if let Some(path) = location.strip_prefix("file:") {
            match fs::read_to_string(Path::new(path)) {
                Ok(sql) => Some(Script {
                    file: path.into(),
                    sql,
                }),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(BootError::Config(format!(
                        "cannot read SQL resource {location:?}: {error}"
                    )));
                }
            }
        } else {
            let path = location
                .strip_prefix("classpath*:")
                .or_else(|| location.strip_prefix("classpath:"))
                .unwrap_or(location);
            if path.contains(['*', '?', ':']) {
                return Err(BootError::Config(format!(
                    "unsupported SQL resource {location:?}"
                )));
            }
            self.scripts
                .get(path.trim_start_matches('/'))
                .map(|s| Script {
                    file: s.file.clone(),
                    sql: s.sql.clone(),
                })
        };
        if script.is_none() && !optional {
            return Err(BootError::Config(format!(
                "missing SQL resource {location:?}"
            )));
        }
        Ok(script)
    }
}

fn bean_error(error: BootError) -> BeansError {
    BeansError::User(Box::new(error))
}

fn source(bf: &DefaultListableBeanFactory) -> Result<Arc<DataSource>, BeansError> {
    bf.inject::<DataSource>(None, None)
}
fn environment(bf: &DefaultListableBeanFactory) -> Result<Arc<StandardEnvironment>, BeansError> {
    bf.inject::<StandardEnvironment>(None, None)
}

fn definition<T: Send + Sync + 'static>(
    name: &str,
    create: fn(&DefaultListableBeanFactory) -> Result<T, BeansError>,
) -> BeanDefinition {
    BeanDefinition::builder::<T>(name)
        .factory(move |bf| create(bf).map(Arc::new))
        .build()
}

/// Add the JDBC starter to a native plan. Multiple auto-configured beans back off
/// independently so that an application can override just one layer.
pub fn register(plan: Plan, resources: SqlResources) -> Plan {
    let resources = Arc::new(resources);
    let source_resources = Arc::clone(&resources);
    let preflight_resources = Arc::clone(&resources);
    plan.configuration(
        AutoConfiguration::new(DATA_SOURCE, move || {
            let resources = Arc::clone(&source_resources);
            vec![
                BeanDefinition::builder::<DataSource>("dataSource")
                    .factory(move |bf| {
                        let env = environment(bf)?;
                        data_source_options(&env, &resources)
                            .map_err(bean_error)?
                            .connect_lazy()
                            .map(Arc::new)
                            .map_err(bean_error)
                    })
                    .build(),
            ]
        })
        .validate_at_build(move |env| {
            let options = data_source_options(env, &preflight_resources)?;
            scripts(env, &preflight_resources, options.driver())?;
            Ok(())
        })
        .when(Condition::MissingBeans(vec![
            BeanSelector::of::<DataSource>(),
        ])),
    )
    .configuration(
        AutoConfiguration::new(JDBC_TEMPLATE, || {
            vec![definition("jdbcTemplate", |bf| {
                let ds = source(bf)?;
                let env = environment(bf)?;
                let max = int(&env, "spring.jdbc.template.max-rows", -1_i32).map_err(bean_error)?;
                let mut jdbc = JdbcTemplate::new((*ds).clone());
                if max < -1 {
                    return Err(bean_error(BootError::Config(
                        "spring.jdbc.template.max-rows must be -1 or nonnegative".into(),
                    )));
                }
                if max > 0 {
                    jdbc.set_max_rows(max as usize);
                }
                Ok(jdbc)
            })]
        })
        .after(DATA_SOURCE)
        .when(Condition::Beans(vec![BeanSelector::of::<DataSource>()]))
        .when(Condition::MissingBeans(vec![BeanSelector::of::<
            JdbcTemplate,
        >()])),
    )
    .configuration(
        AutoConfiguration::new(
            format!("{JDBC_TEMPLATE}.NamedParameterJdbcTemplate"),
            || {
                vec![definition("namedParameterJdbcTemplate", |bf| {
                    Ok(NamedParameterJdbcTemplate::new((*source(bf)?).clone()))
                })]
            },
        )
        .after(JDBC_TEMPLATE)
        .when(Condition::Beans(vec![BeanSelector::of::<JdbcTemplate>()]))
        .when(Condition::MissingBeans(vec![BeanSelector::of::<
            NamedParameterJdbcTemplate,
        >()])),
    )
    .configuration(
        AutoConfiguration::new(TRANSACTION_MANAGER, || {
            vec![
                BeanDefinition::builder::<DataSourceTransactionManager>("transactionManager")
                    .factory(|bf| {
                        Ok(Arc::new(DataSourceTransactionManager::new(
                            (*source(bf)?).clone(),
                        )))
                    })
                    .provides::<dyn PlatformTransactionManager>(|manager| manager)
                    .build(),
            ]
        })
        .after(DATA_SOURCE)
        .when(Condition::Beans(vec![BeanSelector::of::<DataSource>()]))
        .when(Condition::MissingBeans(vec![BeanSelector::of::<
            dyn PlatformTransactionManager,
        >()])),
    )
    .configuration(
        AutoConfiguration::new(SQL_INIT, move || {
            let resources = Arc::clone(&resources);
            vec![
                BeanDefinition::builder::<SqlInitializer>("dataSourceScriptDatabaseInitializer")
                    .factory(move |bf| {
                        let env = environment(bf)?;
                        let ds = source(bf)?;
                        let scripts = scripts(&env, &resources, ds.driver()).map_err(bean_error)?;
                        Ok(Arc::new(SqlInitializer { ds, scripts }))
                    })
                    .init(Callback::async_fn(|init: Arc<SqlInitializer>| async move {
                        init.run().await.map_err(Into::into)
                    }))
                    .build(),
            ]
        })
        .after(DATA_SOURCE)
        .when(Condition::Beans(vec![BeanSelector::of::<DataSource>()]))
        .when(Condition::MissingBeans(vec![BeanSelector::of::<
            SqlInitializer,
        >()])),
    )
}

fn int<T: std::str::FromStr>(
    env: &StandardEnvironment,
    key: &str,
    default: T,
) -> Result<T, BootError> {
    if let Some(value) = env.get_property(key)? {
        value
            .trim()
            .parse()
            .map_err(|_| BootError::Config(format!("{key} must be an integer")))
    } else {
        Ok(default)
    }
}

fn hikari<T: std::str::FromStr>(
    env: &StandardEnvironment,
    resources: &SqlResources,
    key: &str,
    default: T,
) -> Result<T, BootError> {
    let key = format!("spring.datasource.hikari.{key}");
    int(env, &key, default).map_err(|e| resources.error("UF0100", &key, e))
}

enum ConnectOptions {
    Pg(PgConnectOptions, PoolSettings),
    MySql(DatabaseUrl, MySqlConnectOptions, PoolSettings),
    H2(DatabaseUrl),
}

impl ConnectOptions {
    fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Pg(..) => DatabaseDriver::PostgreSql,
            Self::MySql(url, ..) | Self::H2(url) => url.driver(),
        }
    }

    fn connect_lazy(self) -> Result<DataSource, BootError> {
        match self {
            Self::Pg(options, pool) => Ok(DataSource::from_pool(pool.connect_lazy(options))),
            Self::MySql(url, options, pool) => {
                MySqlDataSource::from_pool(&url, pool.connect_lazy(options))
                    .map(DataSource::from_mysql)
                    .map_err(|e| BootError::Config(e.to_string()))
            }
            Self::H2(url) => H2DataSource::connect_lazy(&url)
                .map(DataSource::from_h2)
                .map_err(|e| BootError::Config(e.to_string())),
        }
    }
}

struct PoolSettings {
    max: u32,
    min: u32,
    acquisition: Duration,
    idle: Option<Duration>,
    lifetime: Option<Duration>,
    init_sql: Option<Arc<String>>,
}

impl PoolSettings {
    fn connect_lazy<DB: Database>(
        self,
        options: <DB::Connection as sqlx::Connection>::Options,
    ) -> Pool<DB>
    where
        for<'c> &'c mut DB::Connection: Executor<'c, Database = DB>,
    {
        let mut pool = PoolOptions::<DB>::new()
            .max_connections(self.max)
            .min_connections(self.min)
            .acquire_timeout(self.acquisition)
            .idle_timeout(self.idle)
            .max_lifetime(self.lifetime);
        if let Some(sql) = self.init_sql {
            pool = pool.after_connect(move |connection, _| {
                let sql = Arc::clone(&sql);
                Box::pin(async move {
                    connection.execute(sql.as_str()).await?;
                    Ok(())
                })
            });
        }
        pool.connect_lazy_with(options)
    }
}

fn select_url(
    env: &StandardEnvironment,
    resources: &SqlResources,
) -> Result<(&'static str, String), BootError> {
    const URL: &str = "spring.datasource.url";
    const HIKARI_URL: &str = "spring.datasource.hikari.jdbc-url";
    const EMBEDDED: &str = "spring.datasource.embedded-database-connection";
    let override_url = env.get_property(HIKARI_URL)?.filter(|url| !url.is_empty());
    let (property, url) = match override_url {
        Some(url) => (HIKARI_URL, Some(url)),
        None => (URL, env.get_property(URL)?.filter(|url| !url.is_empty())),
    };
    let embedded = env.get_property(EMBEDDED)?;
    if let Some(value) = &embedded
        && !["h2", "none"]
            .iter()
            .any(|kind| value.eq_ignore_ascii_case(kind))
    {
        return Err(resources.error("UF0100", EMBEDDED, "only H2 or NONE is supported"));
    }
    if url.is_none()
        && embedded
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("none"))
    {
        return Err(resources.error(
            "UF0100",
            EMBEDDED,
            "a URL is required when embedded databases are disabled",
        ));
    }
    let url =
        url.unwrap_or_else(|| "jdbc:h2:mem:testdb;DB_CLOSE_DELAY=-1;DB_CLOSE_ON_EXIT=FALSE".into());
    Ok((property, url))
}

fn data_source_options(
    env: &StandardEnvironment,
    resources: &SqlResources,
) -> Result<ConnectOptions, BootError> {
    const DRIVER: &str = "spring.datasource.driver-class-name";
    let (property, url) = select_url(env, resources)?;
    let url: DatabaseUrl = url
        .parse()
        .map_err(|e| resources.error("UF0300", property, e))?;
    let driver = url.driver();
    if let Some(name) = env.get_property(DRIVER)?
        && name != driver.jdbc_class_name()
    {
        return Err(resources.error(
            "UF0100",
            DRIVER,
            "driver class does not match the supported URL driver",
        ));
    }
    for key in env.property_names() {
        let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
        if let Some(setting) = normalized.strip_prefix("spring.datasource.hikari.") {
            let connection = ["jdbcurl", "username", "password"].contains(&setting);
            let pool = [
                "maximumpoolsize",
                "minimumidle",
                "connectiontimeout",
                "idletimeout",
                "maxlifetime",
                "connectioninitsql",
            ]
            .contains(&setting);
            if !(connection || driver != DatabaseDriver::H2 && pool) {
                return Err(resources.error(
                    "UF0100",
                    &key,
                    "unsupported Hikari setting for this datasource",
                ));
            }
        } else if let Some(setting) = normalized.strip_prefix("spring.datasource.")
            && ![
                "url",
                "username",
                "password",
                "driverclassname",
                "embeddeddatabaseconnection",
            ]
            .contains(&setting)
        {
            return Err(resources.error("UF0100", &key, "unsupported datasource setting"));
        }
    }
    let credentials = |key: &str| -> Result<_, BootError> {
        let override_key = format!("spring.datasource.hikari.{key}");
        let generic_key = format!("spring.datasource.{key}");
        Ok(match env.get_property(&override_key)? {
            Some(value) => Some((override_key, value)),
            None => env
                .get_property(&generic_key)?
                .map(|value| (generic_key, value)),
        })
    };
    let user = credentials("username")?;
    let password = credentials("password")?;
    if driver == DatabaseDriver::H2 {
        if let Some((key, user)) = user
            && !user.eq_ignore_ascii_case("sa")
        {
            return Err(resources.error(
                "UF0100",
                &key,
                "embedded H2 supports only the default user sa",
            ));
        }
        if let Some((key, password)) = password
            && !password.is_empty()
        {
            return Err(resources.error(
                "UF0100",
                &key,
                "embedded H2 does not emulate authentication",
            ));
        }
        return Ok(ConnectOptions::H2(url));
    }
    let max: u32 = hikari(env, resources, "maximum-pool-size", 10)?;
    let min = hikari(env, resources, "minimum-idle", max)?;
    if max == 0 || min > max {
        return Err(resources.error(
            "UF0100",
            "spring.datasource.hikari.maximum-pool-size",
            "require 0 <= minimum-idle <= maximum-pool-size and maximum-pool-size > 0",
        ));
    }
    let acquisition = Duration::from_millis(hikari(env, resources, "connection-timeout", 30_000)?);
    let idle = hikari(env, resources, "idle-timeout", 600_000)?;
    let lifetime = hikari(env, resources, "max-lifetime", 1_800_000)?;
    let settings = PoolSettings {
        max,
        min,
        acquisition,
        idle: (idle > 0 && min < max).then(|| Duration::from_millis(idle)),
        lifetime: (lifetime > 0).then(|| Duration::from_millis(lifetime)),
        init_sql: env
            .get_property("spring.datasource.hikari.connection-init-sql")?
            .map(Arc::new),
    };
    if driver == DatabaseDriver::PostgreSql {
        let mut options = url
            .postgres_options()
            .map_err(|e| resources.error("UF0300", property, e))?;
        if let Some((_, user)) = user {
            options = options.username(&user);
        }
        if let Some((_, password)) = password {
            options = options.password(&password);
        }
        Ok(ConnectOptions::Pg(options, settings))
    } else {
        let mut options = url
            .mysql_options()
            .map_err(|e| resources.error("UF0300", property, e))?
            .timezone(Some("+00:00".into()));
        if let Some((_, user)) = user {
            options = options.username(&user);
        }
        if let Some((_, password)) = password {
            options = options.password(&password);
        }
        Ok(ConnectOptions::MySql(url, options, settings))
    }
}

fn scripts(
    env: &StandardEnvironment,
    resources: &SqlResources,
    driver: DatabaseDriver,
) -> Result<Initialization, BootError> {
    const MODE: &str = "spring.sql.init.mode";
    let mode = env.get_property_or(MODE, "embedded")?;
    match mode.trim().to_ascii_lowercase().as_str() {
        "never" => return Ok(Initialization::Disabled),
        "embedded" if driver != DatabaseDriver::H2 => return Ok(Initialization::Disabled),
        "always" | "embedded" => {}
        _ => return Err(resources.error("UF0100", MODE, "expected never, embedded or always")),
    }
    for key in env.property_names() {
        let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
        if let Some(setting) = normalized.strip_prefix("spring.sql.init.")
            && ![
                "mode",
                "platform",
                "schemalocations",
                "datalocations",
                "continueonerror",
                "separator",
                "encoding",
            ]
            .contains(&setting)
        {
            return Err(resources.error("UF0100", &key, "unsupported SQL initialization setting"));
        }
    }
    const DEFER: &str = "spring.jpa.defer-datasource-initialization";
    if env.get_property_as_or(DEFER, false)? {
        return Err(resources.error(
            "UF0100",
            DEFER,
            "cannot defer SQL initialization until after JPA",
        ));
    }
    let key = "spring.sql.init.continue-on-error";
    if env.get_property_as_or(key, false)? {
        return Err(resources.error(
            "UF0100",
            key,
            "only fail-fast SQL initialization is supported",
        ));
    }
    let key = "spring.sql.init.separator";
    if env.get_property_or(key, ";")? != ";" {
        return Err(resources.error("UF0100", key, "only the default SQL separator is supported"));
    }
    let key = "spring.sql.init.encoding";
    if !env
        .get_property_or(key, "UTF-8")?
        .eq_ignore_ascii_case("UTF-8")
    {
        return Err(resources.error("UF0100", key, "only UTF-8 SQL scripts are supported"));
    }
    let platform = env.get_property_or("spring.sql.init.platform", "all")?;
    let mut out = Vec::new();
    for phase in ["schema", "data"] {
        let key = format!("spring.sql.init.{phase}-locations");
        let locations = env.get_property_vec::<String>(&key)?.unwrap_or_else(|| {
            vec![
                format!("optional:classpath*:{phase}-{platform}.sql"),
                format!("optional:classpath*:{phase}.sql"),
            ]
        });
        for loc in locations {
            let script = resources
                .load(loc.trim())
                .map_err(|e| resources.error("UF0100", &key, e))?;
            if let Some(script) = script {
                out.push(script);
            }
        }
    }
    if driver == DatabaseDriver::H2 {
        let sources: Vec<_> = out.iter().map(Script::source).collect();
        let script = H2Script::compile(&sources).map_err(|e| BootError::Config(e.to_string()))?;
        Ok(Initialization::H2(script))
    } else {
        Ok(Initialization::Server(out))
    }
}

enum Initialization {
    Disabled,
    Server(Vec<Script>),
    H2(H2Script),
}

/// JDBC SQL initialization lifecycle bean.
pub struct SqlInitializer {
    ds: Arc<DataSource>,
    scripts: Initialization,
}

impl SqlInitializer {
    async fn run(&self) -> Result<(), BootError> {
        match &self.scripts {
            Initialization::Disabled => {}
            Initialization::Server(scripts) => {
                let jdbc = JdbcTemplate::new((*self.ds).clone());
                for script in scripts {
                    jdbc.execute(&script.sql).await.map_err(|e| {
                        BootError::Config(format!("SQL initialization at {}: {e}", script.file))
                    })?;
                }
            }
            Initialization::H2(script) => {
                let source = self.ds.h2().ok_or_else(|| {
                    BootError::Config(
                        "H2 SQL initialization requires an embedded datasource".into(),
                    )
                })?;
                source
                    .initialize(script)
                    .await
                    .map_err(|e| BootError::Config(e.to_string()))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BootEnvironment, Source};

    #[test]
    fn determine_driver_from_mysql_url() -> Result<(), BootError> {
        for (url, driver) in [
            ("jdbc:mysql://mydb", "com.mysql.cj.jdbc.Driver"),
            ("jdbc:mariadb://mydb", "org.mariadb.jdbc.Driver"),
            ("jdbc:h2:mem:testdb", "org.h2.Driver"),
        ] {
            let env = BootEnvironment::new()
                .without_system_environment()
                .source(Source::Defaults, [("spring.datasource.url", url)])
                .build()?;
            assert_eq!(
                env.get_property("spring.datasource.driver-class-name")?,
                None
            );
            let options = data_source_options(&env, &SqlResources::new())?;
            assert_eq!(options.driver().jdbc_class_name(), driver);
        }
        Ok(())
    }

    #[test]
    fn determine_url_with_explicit_mysql_config() -> Result<(), BootError> {
        let url = "jdbc:mysql://mydb";
        let env = BootEnvironment::new()
            .without_system_environment()
            .source(Source::Defaults, [("spring.datasource.url", url)])
            .build()?;
        assert_eq!(
            env.get_property("spring.datasource.url")?.as_deref(),
            Some(url)
        );
        assert_eq!(
            select_url(&env, &SqlResources::new())?,
            ("spring.datasource.url", url.to_string())
        );
        Ok(())
    }
}
