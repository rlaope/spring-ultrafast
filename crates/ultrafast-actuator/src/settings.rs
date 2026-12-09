use std::{collections::BTreeSet, net::IpAddr, path::PathBuf};
use ultrafast_boot::BootError;
use ultrafast_context::StandardEnvironment;

pub(crate) const IDS: &[&str] = &[
    "health",
    "info",
    "metrics",
    "prometheus",
    "env",
    "configprops",
    "beans",
    "mappings",
    "sbom",
    "scheduledtasks",
    "caches",
    "conditions",
    "loggers",
    "threaddump",
];

#[derive(Debug)]
pub(crate) struct Settings {
    pub base: String,
    pub context: String,
    pub exposed: BTreeSet<String>,
    pub port: Option<u16>,
    pub address: IpAddr,
    pub details: bool,
    pub components: bool,
    pub probes: bool,
    pub disk: Option<PathBuf>,
    pub threshold: u64,
    pub db: bool,
    pub info_env: bool,
}

impl Settings {
    pub fn read(
        env: &StandardEnvironment,
        java_endpoints: Option<&BTreeSet<String>>,
        translated: bool,
        complete_inventory: bool,
    ) -> Result<Self, BootError> {
        const SUPPORTED: &[&str] = &[
            "management.endpoints.web.base-path",
            "management.endpoints.web.discovery.enabled",
            "management.endpoints.web.exposure.include",
            "management.endpoints.web.exposure.exclude",
            "management.server.address",
            "management.server.port",
            "management.server.base-path",
            "management.endpoint.health.show-details",
            "management.endpoint.health.show-components",
            "management.endpoint.health.probes.enabled",
            "management.health.diskspace.enabled",
            "management.health.diskspace.path",
            "management.health.diskspace.threshold",
            "management.health.db.enabled",
            "management.endpoint.env.show-values",
            "management.endpoint.configprops.show-values",
            "management.info.env.enabled",
            "management.prometheus.metrics.export.enabled",
        ];
        for name in env.property_names() {
            let key = name.to_ascii_lowercase().replace('_', ".");
            let normalized = |value: &str| value.replace(['-', '.'], "");
            let indexed = key.split_once('[').map_or(key.as_str(), |(key, _)| key);
            if key.starts_with("management.")
                && !SUPPORTED
                    .iter()
                    .any(|known| normalized(known) == normalized(indexed))
            {
                return Err(BootError::Config(format!(
                    "unsupported Actuator option {name}"
                )));
            }
        }
        let include = list(env, "management.endpoints.web.exposure.include")?
            .unwrap_or_else(|| vec!["health".into()]);
        let exclude = list(env, "management.endpoints.web.exposure.exclude")?.unwrap_or_default();
        let has = |items: &[String], id: &str| {
            items
                .iter()
                .any(|item| item == "*" || item.eq_ignore_ascii_case(id))
        };
        let prometheus =
            env.get_property_as_or("management.prometheus.metrics.export.enabled", true)?;
        let port = env.get_property_as::<i32>("management.server.port")?;
        let selected = |id: &str| {
            port != Some(-1)
                && (id != "prometheus" || prometheus)
                && has(&include, id)
                && !has(&exclude, id)
        };
        let exposed_ids: BTreeSet<_> = if let Some(java_endpoints) = java_endpoints {
            java_endpoints
                .iter()
                .filter(|id| selected(id))
                .cloned()
                .collect()
        } else {
            for id in include.iter().chain(&exclude) {
                if !id.is_empty()
                    && id != "*"
                    && !IDS.iter().any(|known| known.eq_ignore_ascii_case(id))
                {
                    return Err(BootError::Config(format!("Actuator endpoint {id}")));
                }
            }
            IDS.iter()
                .filter(|&&id| selected(id))
                .map(|id| (*id).to_owned())
                .collect()
        };
        let unknown = include.iter().find(|id| {
            !id.is_empty()
                && *id != "*"
                && selected(id)
                && !IDS.iter().any(|known| known.eq_ignore_ascii_case(id))
                && java_endpoints
                    .is_none_or(|known| !known.iter().any(|name| name.eq_ignore_ascii_case(id)))
        });
        if translated && let Some(id) = unknown {
            return Err(BootError::Config(format!("Actuator endpoint {id}")));
        }
        let unsupported: Vec<_> = exposed_ids
            .iter()
            .filter(|id| !IDS.contains(&id.as_str()))
            .map(String::as_str)
            .collect();
        if !unsupported.is_empty() {
            return Err(BootError::Config(format!(
                "Actuator endpoint {}",
                unsupported.join(", ")
            )));
        }
        if translated && port != Some(-1) && has(&include, "*") && !has(&exclude, "*") {
            if !complete_inventory {
                return Err(BootError::Config(
                    "Actuator wildcard requires the complete Java endpoint inventory".into(),
                ));
            }
            if selected("logfile")
                && ["logging.file.name", "logging.file.path"]
                    .into_iter()
                    .any(|key| env.contains_property(key))
            {
                return Err(BootError::Config("Actuator endpoint logfile".into()));
            }
        }
        let mut exposed = exposed_ids;
        let app_port = env.get_property_as_or("server.port", 8080_u16)?;
        let port = match port {
            Some(-1) => {
                exposed.clear();
                None
            }
            Some(port) => {
                let port = u16::try_from(port).map_err(|_| {
                    BootError::Config("management.server.port must be -1 or 0..65535".into())
                })?;
                (port == 0 || port != app_port).then_some(port)
            }
            None => None,
        };
        if translated && port.is_some() {
            return Err(BootError::Config(
                "translated Actuator requires the application servlet port".into(),
            ));
        }
        let address = env.get_property("management.server.address")?;
        if address.is_some() && port.is_none() {
            return Err(BootError::Config(
                "management.server.address requires a separate management port".into(),
            ));
        }
        let address = address
            .unwrap_or(env.get_property_or("server.address", "0.0.0.0")?)
            .parse()
            .map_err(|_| {
                BootError::Config("management.server.address must be an IP address".into())
            })?;
        let base = path(env.get_property_or("management.endpoints.web.base-path", "/actuator")?)?;
        let context = path(if port.is_some() {
            env.get_property_or("management.server.base-path", "")?
        } else {
            env.get_property_or("server.servlet.context-path", "")?
        })?;
        if env.get_property_as_or("management.endpoints.web.discovery.enabled", true)?
            && !base.is_empty()
            && !exposed.is_empty()
        {
            exposed.insert(String::new());
        }
        let visibility = |key, default| -> Result<_, BootError> {
            match env.get_property_or(key, default)?.as_str() {
                "always" => Ok(Some(true)),
                "never" => Ok(Some(false)),
                _ => Err(BootError::Config(format!(
                    "unsupported visibility for {key}"
                ))),
            }
        };
        for key in [
            "management.endpoint.env.show-values",
            "management.endpoint.configprops.show-values",
        ] {
            if visibility(key, "never")? != Some(false) {
                return Err(BootError::Config(format!("unsupported unsanitized {key}")));
            }
        }
        let details =
            visibility("management.endpoint.health.show-details", "never")?.unwrap_or(false);
        let components = if env.contains_property("management.endpoint.health.show-components") {
            visibility("management.endpoint.health.show-components", "never")?.unwrap_or(false)
        } else {
            details
        };
        let probes = env.get_property_as_or(
            "management.endpoint.health.probes.enabled",
            translated || env.contains_property("KUBERNETES_SERVICE_HOST"),
        )?;
        let disk = env
            .get_property_as_or("management.health.diskspace.enabled", true)?
            .then(|| {
                env.get_property_or("management.health.diskspace.path", ".")
                    .map(PathBuf::from)
            })
            .transpose()?;
        let threshold =
            data_size(&env.get_property_or("management.health.diskspace.threshold", "10MB")?)?;
        Ok(Self {
            base,
            context,
            exposed,
            port,
            address,
            details,
            components,
            probes,
            disk,
            threshold,
            db: env.get_property_as_or("management.health.db.enabled", true)?,
            info_env: env.get_property_as_or("management.info.env.enabled", false)?,
        })
    }
}

fn list(env: &StandardEnvironment, key: &str) -> Result<Option<Vec<String>>, BootError> {
    for source in env.property_sources().iter() {
        if let Some(value) = source.get_property(key) {
            return Ok(Some(
                env.resolve_placeholders(&value)?
                    .split(',')
                    .map(|item| item.trim().to_owned())
                    .collect(),
            ));
        }
        let mut items = Vec::new();
        for index in 0.. {
            let Some(value) = source.get_property(&format!("{key}[{index}]")) else {
                break;
            };
            items.push(env.resolve_placeholders(&value)?.trim().to_owned());
        }
        if !items.is_empty() {
            return Ok(Some(items));
        }
    }
    Ok(None)
}

fn path(path: String) -> Result<String, BootError> {
    if path.is_empty() || path == "/" {
        return Ok(String::new());
    }
    if path.starts_with('/')
        && !path.ends_with('/')
        && path[1..].split('/').all(|s| {
            !s.is_empty()
                && s != "."
                && s != ".."
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
    {
        Ok(path)
    } else {
        Err(BootError::Config(
            "unsupported Actuator base or context path".into(),
        ))
    }
}

fn data_size(raw: &str) -> Result<u64, BootError> {
    let split = raw.find(|c: char| !c.is_ascii_digit()).unwrap_or(raw.len());
    let factor = match &raw[split..] {
        "" | "B" => 1,
        "KB" => 1024,
        "MB" => 1024_u64.pow(2),
        "GB" => 1024_u64.pow(3),
        "TB" => 1024_u64.pow(4),
        _ => 0,
    };
    raw[..split]
        .parse::<u64>()
        .ok()
        .and_then(|n| (factor != 0).then(|| n.checked_mul(factor)).flatten())
        .ok_or_else(|| BootError::Config("invalid management.health.diskspace.threshold".into()))
}
