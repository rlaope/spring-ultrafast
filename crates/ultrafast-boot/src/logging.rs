//! Boot logging thresholds. Installation is process-wide, matching the native `log` facade.
use crate::BootError;
use std::{collections::BTreeMap, io::Write};
use ultrafast_context::StandardEnvironment;

#[derive(Debug, Clone)]
pub struct LoggingLevels {
    root: log::LevelFilter,
    targets: BTreeMap<String, log::LevelFilter>,
    configured: bool,
}

impl LoggingLevels {
    pub fn from_environment(env: &StandardEnvironment) -> Result<Self, BootError> {
        let mut levels = Self {
            root: log::LevelFilter::Info,
            targets: BTreeMap::new(),
            configured: false,
        };
        for key in env.property_names() {
            let Some(target) = key.strip_prefix("logging.level.") else {
                continue;
            };
            let Some(value) = env.get_property(&key)? else {
                continue;
            };
            let level = match value.trim().to_ascii_uppercase().as_str() {
                "TRACE" => log::LevelFilter::Trace,
                "DEBUG" => log::LevelFilter::Debug,
                "INFO" => log::LevelFilter::Info,
                "WARN" => log::LevelFilter::Warn,
                "ERROR" => log::LevelFilter::Error,
                // The log facade cannot emit FATAL; this threshold filters every native record.
                "FATAL" | "OFF" => log::LevelFilter::Off,
                _ => {
                    return Err(BootError::Config(format!(
                        "{key} is not a supported logging level"
                    )));
                }
            };
            levels.configured = true;
            if target.eq_ignore_ascii_case("root") {
                levels.root = level;
            } else {
                levels.targets.insert(target.into(), level);
            }
        }
        Ok(levels)
    }

    pub fn level(&self, target: &str) -> log::LevelFilter {
        if !target.contains("::") {
            return self.target_level(target);
        }
        self.target_level(&target.replace("::", "."))
    }

    fn target_level(&self, mut target: &str) -> log::LevelFilter {
        loop {
            if let Some(&level) = self.targets.get(target) {
                return level;
            }
            if let Some((parent, _)) = target.rsplit_once('.') {
                target = parent;
            } else {
                return self.root;
            }
        }
    }

    pub(crate) fn initialize(self) -> Result<(), BootError> {
        if !self.configured {
            return Ok(());
        }
        let max = self
            .targets
            .values()
            .copied()
            .fold(self.root, std::cmp::max);
        log::set_boxed_logger(Box::new(self)).map_err(|_| {
            BootError::Config(
                "logging.level.* cannot replace an already installed native logger".into(),
            )
        })?;
        log::set_max_level(max);
        Ok(())
    }
}

impl log::Log for LoggingLevels {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level(metadata.target())
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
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
