//! PostgreSQL DataSource, JDBC template, transaction manager and SQL initialization.

use std::{collections::BTreeMap, fs, path::Path, sync::Arc, time::Duration};

use sqlx::Executor as _;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use ultrafast_context::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, StandardEnvironment, beans::Callback,
};
use ultrafast_jdbc::{
    DataSource, DataSourceTransactionManager, JdbcTemplate, NamedParameterJdbcTemplate,
};
use ultrafast_tx::PlatformTransactionManager;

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
pub struct SqlResources(BTreeMap<String, String>);

impl SqlResources {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn packaged(mut self, path: impl Into<String>, contents: impl Into<String>) -> Self {
        self.0.insert(path.into(), contents.into());
        self
    }

    fn load(&self, location: &str) -> Result<Option<String>, BootError> {
        let (location, optional) = location
            .strip_prefix("optional:")
            .map_or((location, false), |s| (s, true));
        let script = if let Some(path) = location.strip_prefix("file:") {
            match fs::read_to_string(Path::new(path)) {
                Ok(script) => Some(script),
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
            self.0.get(path.trim_start_matches('/')).cloned()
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
    plan.configuration(
        AutoConfiguration::new(DATA_SOURCE, || {
            vec![definition("dataSource", |bf| {
                let env = environment(bf)?;
                new_data_source(&env).map_err(bean_error)
            })]
        })
        .validate_at_build(|env| {
            if env.contains_property("spring.datasource.url")
                || env.contains_property("spring.datasource.hikari.jdbc-url")
            {
                data_source_options(env)?;
            }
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
                        let scripts = scripts(&env, &resources).map_err(bean_error)?;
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
    key: &str,
    default: T,
) -> Result<T, BootError> {
    int(env, &format!("spring.datasource.hikari.{key}"), default)
}

fn new_data_source(env: &StandardEnvironment) -> Result<DataSource, BootError> {
    let (pg, pool) = data_source_options(env)?;
    Ok(DataSource::from_pool(pool.connect_lazy_with(pg)))
}

fn data_source_options(
    env: &StandardEnvironment,
) -> Result<(PgConnectOptions, PgPoolOptions), BootError> {
    let url = env
        .get_property("spring.datasource.hikari.jdbc-url")?
        .or(env.get_property("spring.datasource.url")?)
        .ok_or_else(|| {
            BootError::Config("missing spring.datasource.url; no embedded PostgreSQL driver".into())
        })?;
    let url = url.strip_prefix("jdbc:").unwrap_or(&url);
    if !url.starts_with("postgresql:") && !url.starts_with("postgres:") {
        return Err(BootError::Config(
            "unsupported spring.datasource.url driver for the PostgreSQL auto-configuration".into(),
        ));
    }
    for key in env.property_names() {
        let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
        if let Some(setting) = normalized.strip_prefix("spring.datasource.hikari.")
            && ![
                "jdbcurl",
                "username",
                "password",
                "maximumpoolsize",
                "minimumidle",
                "connectiontimeout",
                "idletimeout",
                "maxlifetime",
                "connectioninitsql",
            ]
            .contains(&setting)
        {
            return Err(BootError::Config(format!(
                "unsupported Hikari property {key}"
            )));
        }
    }
    let mut pg: PgConnectOptions = url
        .parse()
        .map_err(|_| BootError::Config("invalid PostgreSQL datasource URL".into()))?;
    if let Some(user) = env
        .get_property("spring.datasource.hikari.username")?
        .or(env.get_property("spring.datasource.username")?)
    {
        pg = pg.username(&user);
    }
    if let Some(password) = env
        .get_property("spring.datasource.hikari.password")?
        .or(env.get_property("spring.datasource.password")?)
    {
        pg = pg.password(&password);
    }
    let max: u32 = hikari(env, "maximum-pool-size", 10)?;
    let min = hikari(env, "minimum-idle", max)?;
    if max == 0 || min > max {
        return Err(BootError::Config(
            "require 0 <= minimum-idle <= maximum-pool-size and maximum-pool-size > 0".into(),
        ));
    }
    let acquisition = Duration::from_millis(hikari(env, "connection-timeout", 30_000)?);
    let idle = hikari(env, "idle-timeout", 600_000)?;
    let lifetime = hikari(env, "max-lifetime", 1_800_000)?;
    let mut pool = PgPoolOptions::new()
        .max_connections(max)
        .min_connections(min)
        .acquire_timeout(acquisition)
        .idle_timeout((idle > 0 && min < max).then(|| Duration::from_millis(idle)))
        .max_lifetime((lifetime > 0).then(|| Duration::from_millis(lifetime)));
    if let Some(sql) = env.get_property("spring.datasource.hikari.connection-init-sql")? {
        let sql = Arc::new(sql);
        pool = pool.after_connect(move |connection, _| {
            let sql = Arc::clone(&sql);
            Box::pin(async move {
                connection.execute(sql.as_str()).await?;
                Ok(())
            })
        });
    }
    Ok((pg, pool))
}

fn scripts(env: &StandardEnvironment, resources: &SqlResources) -> Result<Vec<String>, BootError> {
    let mode = env.get_property_or("spring.sql.init.mode", "embedded")?;
    match mode.trim().to_ascii_lowercase().as_str() {
        // PostgreSQL is not an embedded database.
        "never" | "embedded" => return Ok(Vec::new()),
        "always" => {}
        _ => {
            return Err(BootError::Config(
                "spring.sql.init.mode must be never, embedded or always".into(),
            ));
        }
    }
    if env.get_property_as_or("spring.sql.init.continue-on-error", false)?
        || env.get_property_or("spring.sql.init.separator", ";")? != ";"
        || !env
            .get_property_or("spring.sql.init.encoding", "UTF-8")?
            .eq_ignore_ascii_case("UTF-8")
    {
        return Err(BootError::Config(
            "unsupported SQL init options: require UTF-8, default separator and fail-fast behavior"
                .into(),
        ));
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
            if let Some(script) = resources.load(loc.trim())? {
                out.push(script);
            }
        }
    }
    Ok(out)
}

/// JDBC SQL initialization lifecycle bean.
pub struct SqlInitializer {
    ds: Arc<DataSource>,
    scripts: Vec<String>,
}

impl SqlInitializer {
    async fn run(&self) -> Result<(), sqlx::Error> {
        for script in &self.scripts {
            sqlx::raw_sql(script).execute(self.ds.pool()).await?;
        }
        Ok(())
    }
}
