//! Boot logging thresholds. Installation is process-wide, matching the native `log` facade.
use crate::BootError;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::{Arc, OnceLock, RwLock},
};
use ultrafast_context::StandardEnvironment;

#[derive(Debug, Clone)]
pub struct LoggingLevels {
    state: Arc<RwLock<State>>,
    configured: bool,
}

#[derive(Debug)]
struct State {
    targets: BTreeMap<String, log::LevelFilter>,
    seen: BTreeSet<String>,
    groups: BTreeMap<String, Vec<String>>,
}

static ACTIVE: OnceLock<LoggingLevels> = OnceLock::new();

pub const LEVELS: &[&str] = &["OFF", "ERROR", "WARN", "INFO", "DEBUG", "TRACE"];

impl LoggingLevels {
    pub fn from_environment(env: &StandardEnvironment) -> Result<Self, BootError> {
        let strings = |items: &[&str]| items.iter().map(|s| (*s).into()).collect();
        let state = State {
            targets: BTreeMap::from([("ROOT".into(), log::LevelFilter::Info)]),
            seen: BTreeSet::from(["ROOT".into()]),
            groups: BTreeMap::from([
                (
                    "web".into(),
                    strings(&[
                        "org.springframework.core.codec",
                        "org.springframework.http",
                        "org.springframework.web",
                        "org.springframework.boot.actuate.endpoint.web",
                        "org.springframework.boot.web.servlet.ServletContextInitializerBeans",
                    ]),
                ),
                (
                    "sql".into(),
                    strings(&[
                        "org.springframework.jdbc.core",
                        "org.hibernate.SQL",
                        "org.jooq.tools.LoggerListener",
                    ]),
                ),
            ]),
        };
        let mut levels = Self {
            state: Arc::new(RwLock::new(state)),
            configured: false,
        };
        for key in env.property_names() {
            if let Some(group) = key.strip_prefix("logging.group.")
                && let Some(members) = env.get_property_vec::<String>(&key)?
            {
                levels
                    .state
                    .write()
                    .expect("new logger")
                    .groups
                    .insert(group.into(), members);
            }
        }
        for key in env.property_names() {
            let Some(target) = key.strip_prefix("logging.level.") else {
                continue;
            };
            let Some(level) = env.get_property(&key)? else {
                continue;
            };
            levels.configured = true;
            levels.change(target, Some(&level)).map_err(|_| {
                BootError::Config(format!("{key} is not a supported logging level"))
            })?;
        }
        Ok(levels)
    }

    pub fn active() -> Option<&'static Self> {
        ACTIVE.get()
    }

    pub fn level(&self, target: &str) -> log::LevelFilter {
        self.state.read().map_or(log::LevelFilter::Info, |state| {
            state.level(&target.replace("::", "."))
        })
    }

    fn change(&self, target: &str, level: Option<&str>) -> Result<log::LevelFilter, BootError> {
        let level = level
            .map(|text| match text.trim().to_ascii_uppercase().as_str() {
                "TRACE" => Ok(log::LevelFilter::Trace),
                "DEBUG" => Ok(log::LevelFilter::Debug),
                "INFO" => Ok(log::LevelFilter::Info),
                "WARN" => Ok(log::LevelFilter::Warn),
                "ERROR" => Ok(log::LevelFilter::Error),
                "FATAL" | "OFF" => Ok(log::LevelFilter::Off),
                _ => Err(BootError::Config("unsupported logging level".into())),
            })
            .transpose()?;
        let mut state = self
            .state
            .write()
            .map_err(|_| BootError::Config("logger state unavailable".into()))?;
        let target = if target.eq_ignore_ascii_case("root") {
            "ROOT"
        } else {
            target
        };
        if let Some(members) = state.groups.get(target).cloned() {
            for member in members {
                state.set(&member, level);
            }
        }
        state.set(target, level);
        Ok(state
            .targets
            .values()
            .copied()
            .max()
            .unwrap_or(log::LevelFilter::Info))
    }

    pub fn configure(&self, target: &str, level: Option<&str>) -> Result<(), BootError> {
        log::set_max_level(self.change(target, level)?);
        Ok(())
    }

    pub fn report(&self, target: Option<&str>) -> Option<serde_json::Value> {
        use serde_json::json;
        let state = self.state.read().ok()?;
        let level = |level: log::LevelFilter| level.as_str();
        let logger = |name| {
            let mut value = json!({"effectiveLevel": level(state.level(name))});
            if let Some(configured) = state.targets.get(name) {
                value["configuredLevel"] = json!(level(*configured));
            }
            value
        };
        let group = |name, members: &Vec<String>| {
            let mut value = json!({"members": members});
            if let Some(configured) = state.targets.get(name) {
                value["configuredLevel"] = json!(level(*configured));
            }
            value
        };
        if let Some(name) = target {
            if let Some(members) = state.groups.get(name) {
                return Some(group(name, members));
            }
            return state.seen.contains(name).then(|| logger(name));
        }
        let loggers: BTreeMap<_, _> = state.seen.iter().map(|name| (name, logger(name))).collect();
        let groups: BTreeMap<_, _> = state
            .groups
            .iter()
            .map(|(name, members)| (name, group(name, members)))
            .collect();
        Some(json!({"levels": LEVELS, "loggers": loggers, "groups": groups}))
    }

    pub(crate) fn initialize(self, observe: bool) -> Result<(), BootError> {
        if !self.configured && !observe {
            return Ok(());
        }
        let max = self
            .state
            .read()
            .expect("native log state")
            .targets
            .values()
            .copied()
            .max()
            .unwrap_or(log::LevelFilter::Info);
        log::set_boxed_logger(Box::new(self.clone())).map_err(|_| {
            BootError::Config(
                "logging.level.* cannot replace an already installed native logger".into(),
            )
        })?;
        let _ = ACTIVE.set(self);
        log::set_max_level(max);
        Ok(())
    }
}

impl State {
    fn set(&mut self, target: &str, level: Option<log::LevelFilter>) {
        self.seen.insert(target.into());
        if let Some(level) = level.or((target == "ROOT").then_some(log::LevelFilter::Info)) {
            self.targets.insert(target.into(), level);
        } else {
            self.targets.remove(target);
        }
    }

    fn level(&self, mut target: &str) -> log::LevelFilter {
        loop {
            if let Some(&level) = self.targets.get(target) {
                return level;
            }
            if let Some((parent, _)) = target.rsplit_once('.') {
                target = parent;
            } else {
                return self.targets["ROOT"];
            }
        }
    }
}

impl log::Log for LoggingLevels {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level(metadata.target())
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            if let Ok(mut state) = self.state.write() {
                state.seen.insert(record.target().replace("::", "."));
            }
            let _ = writeln!(
                std::io::stderr().lock(),
                "{} {} - {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }
    fn flush(&self) {
        let _ = std::io::stderr().lock().flush();
    }
}
