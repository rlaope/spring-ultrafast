//! Boot `MessageSource` with build-resolved properties bundles.
use crate::{AutoConfiguration, BeanSelector, BootError, Condition, Plan};
use std::{collections::BTreeMap, sync::Arc};
use ultrafast_context::{
    BeanDefinition, BeansError, StandardEnvironment, core::env::parse_properties,
};

/// The basename and locale variants packaged with the app.
#[derive(Default)]
pub struct MessageResources(BTreeMap<String, BTreeMap<String, String>>);

impl MessageResources {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn packaged(mut self, path: impl Into<String>, content: &str) -> Self {
        self.0
            .insert(path.into(), parse_properties(content).into_iter().collect());
        self
    }
}

pub trait MessageSource: Send + Sync {
    fn message(
        &self,
        code: &str,
        locale: &str,
        args: &[&str],
        fallback: Option<&str>,
    ) -> Result<String, BootError>;
}

struct BundleSource {
    resources: Arc<MessageResources>,
    basenames: Vec<String>,
    system_locale: Option<String>,
    use_code: bool,
    always_format: bool,
}

pub fn register(plan: Plan, resources: MessageResources, system_locale: impl Into<String>) -> Plan {
    let resources = Arc::new(resources);
    let system_locale = system_locale.into();
    plan.configuration(
        AutoConfiguration::new(
            "org.springframework.boot.autoconfigure.context.MessageSourceAutoConfiguration",
            move || {
                let resources = Arc::clone(&resources);
                let system_locale = system_locale.clone();
                vec![
                    BeanDefinition::builder::<BundleSource>("messageSource")
                        .factory(move |bf| {
                            let environment = bf.inject::<StandardEnvironment>(None, None)?;
                            BundleSource::load(&environment, Arc::clone(&resources), &system_locale)
                                .map(Arc::new)
                                .map_err(|e| BeansError::User(Box::new(e)))
                        })
                        .provides::<dyn MessageSource>(|v| v)
                        .build(),
                ]
            },
        )
        .when(Condition::MissingBeans(vec![BeanSelector::Name(
            "messageSource".into(),
        )])),
    )
}

impl BundleSource {
    fn load(
        env: &StandardEnvironment,
        resources: Arc<MessageResources>,
        system_locale: &str,
    ) -> Result<Self, BootError> {
        let encoding = env.get_property_or("spring.messages.encoding", "UTF-8")?;
        if !encoding.eq_ignore_ascii_case("UTF-8")
            || env.contains_property("spring.messages.common-messages")
        {
            return Err(BootError::Config(
                "unsupported spring.messages option: non-UTF-8 encoding or common messages".into(),
            ));
        }
        let basenames = env
            .get_property_vec::<String>("spring.messages.basename")?
            .unwrap_or_else(|| vec!["messages".into()]);
        let basenames: Vec<_> = basenames
            .into_iter()
            .map(|n| n.trim().replace('.', "/"))
            .collect();
        let base_bundle_exists = basenames
            .iter()
            .any(|basename| resources.0.contains_key(&format!("{basename}.properties")));
        Ok(Self {
            resources,
            basenames: if base_bundle_exists {
                basenames
            } else {
                Vec::new()
            },
            system_locale: env
                .get_property_as_or("spring.messages.fallback-to-system-locale", true)?
                .then(|| system_locale.into()),
            use_code: base_bundle_exists
                && env.get_property_as_or("spring.messages.use-code-as-default-message", false)?,
            always_format: base_bundle_exists
                && env.get_property_as_or("spring.messages.always-use-message-format", false)?,
        })
    }

    fn lookup(&self, code: &str, locale: &str) -> Option<&str> {
        let candidates = locale_suffixes(locale);
        let system = self
            .system_locale
            .as_ref()
            .map(|locale| locale_suffixes(locale))
            .unwrap_or_default();
        for name in &self.basenames {
            for suffix in candidates
                .iter()
                .chain(&system)
                .map(String::as_str)
                .chain(std::iter::once(""))
            {
                if let Some(message) = self
                    .resources
                    .0
                    .get(&format!("{name}{suffix}.properties"))
                    .and_then(|bundle| bundle.get(code))
                {
                    return Some(message);
                }
            }
        }
        None
    }
}

fn locale_suffixes(locale: &str) -> Vec<String> {
    let mut parts = locale.split(['-', '_']).filter(|p| !p.is_empty()).take(3);
    let Some(language) = parts.next() else {
        return Vec::new();
    };
    let lang = format!("_{}", language.to_ascii_lowercase());
    let Some(region) = parts.next() else {
        return vec![lang];
    };
    let country = format!("{lang}_{}", region.to_ascii_uppercase());
    let mut result = Vec::new();
    if let Some(variant) = parts.next() {
        result.push(format!("{country}_{variant}"));
    }
    result.extend([country, lang]);
    result
}

impl MessageSource for BundleSource {
    fn message(
        &self,
        code: &str,
        locale: &str,
        args: &[&str],
        fallback: Option<&str>,
    ) -> Result<String, BootError> {
        let message = self
            .lookup(code, locale)
            .or(fallback)
            .or_else(|| self.use_code.then_some(code))
            .ok_or_else(|| {
                BootError::Config(format!(
                    "no message for code {code:?} and locale {locale:?}"
                ))
            })?;
        if self.always_format || !args.is_empty() {
            format_message(message, args)
        } else {
            Ok(message.into())
        }
    }
}

fn format_message(message: &str, args: &[&str]) -> Result<String, BootError> {
    let mut out = String::new();
    let mut chars = message.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                out.push('\'');
            } else {
                quoted = !quoted;
            }
        } else if ch == '{' && !quoted {
            let mut parameter = String::new();
            loop {
                match chars.next() {
                    Some('}') => break,
                    Some(ch) => parameter.push(ch),
                    None => {
                        return Err(BootError::Config(
                            "unclosed message format placeholder".into(),
                        ));
                    }
                }
            }
            let i = parameter.trim().parse::<usize>().map_err(|_| BootError::Config("unsupported message format placeholder (only positional string arguments are supported)".into()))?;
            if let Some(value) = args.get(i) {
                out.push_str(value);
            } else {
                out.push('{');
                out.push_str(&parameter);
                out.push('}');
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}
