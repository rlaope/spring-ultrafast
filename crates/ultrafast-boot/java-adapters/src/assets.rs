//! The servlet static-resource handlers over the translated classpath.
use std::{collections::BTreeMap, sync::Arc, time::Duration};

use ultrafast_boot::{unsupported, web::mvc::dispatcher::DispatcherBuilder};
use ultrafast_context::StandardEnvironment;
use ultrafast_translate::runtime::AppMetadata;

const ROOTS: [&str; 4] = ["META-INF/resources/", "resources/", "static/", "public/"];
const WEBJARS: &str = "META-INF/resources/webjars/";
const LOCATOR: &str = "org.webjars.WebJarVersionLocator";
const MAX_AGE: &str = "spring.web.resources.cache.cachecontrol.max-age";

type Files = BTreeMap<String, &'static [u8]>;

#[derive(Default)]
pub(super) struct Assets {
    files: Files,
    webjars: Files,
    pub(super) urls: BTreeMap<String, String>,
}

impl Assets {
    pub(super) fn new(meta: &AppMetadata) -> Self {
        let mut assets = Self::default();
        let locator = meta
            .classpath
            .iter()
            .any(|class| class.binary_name == LOCATOR);
        for root in ROOTS {
            for resource in meta.resources {
                if let Some(name) = resource.path.strip_prefix(WEBJARS) {
                    if root == ROOTS[0] {
                        assets.webjars.entry(name.into()).or_insert(resource.bytes);
                        if locator
                            && let Some((library, versioned)) = name.split_once('/')
                            && let Some((_, tail)) = versioned.split_once('/')
                        {
                            let alias = format!("{library}/{tail}");
                            if !meta
                                .resources
                                .iter()
                                .any(|r| r.path.strip_prefix(WEBJARS) == Some(&alias))
                            {
                                assets
                                    .urls
                                    .entry(format!("/webjars/{alias}"))
                                    .or_insert_with(|| format!("/webjars/{name}"));
                                assets.webjars.entry(alias).or_insert(resource.bytes);
                            }
                        }
                    }
                } else if let Some(name) = resource.path.strip_prefix(root) {
                    assets.files.entry(name.into()).or_insert(resource.bytes);
                }
            }
        }
        assets
    }

    pub(super) fn cache_control(
        meta: &AppMetadata,
        env: &StandardEnvironment,
    ) -> Result<Option<Arc<str>>, String> {
        let invalid = |key: &str| {
            let origin = meta
                .resources
                .iter()
                .find_map(|resource| {
                    if !(resource.path.starts_with("application")
                        && resource.path.ends_with(".properties"))
                    {
                        return None;
                    }
                    let (line, _) = std::str::from_utf8(resource.bytes)
                        .ok()?
                        .lines()
                        .enumerate()
                        .find(|(_, line)| {
                            line.split_once('=').is_some_and(|(k, _)| k.trim() == key)
                        })?;
                    Some((resource.origin, line + 1))
                })
                .unwrap_or(("application.properties", 1));
            unsupported("UF0100", key, origin.0, origin.1)
        };
        for key in [
            "spring.mvc.static-path-pattern",
            "spring.mvc.webjars-path-pattern",
            "spring.web.resources.static-locations",
            "spring.web.resources.add-mappings",
            "spring.web.resources.cache.period",
            "spring.web.resources.cache.use-last-modified",
            "spring.web.resources.chain.enabled",
        ] {
            if env.contains_property(key) {
                return Err(invalid(key));
            }
        }
        env.get_property_as::<Duration>(MAX_AGE)
            .map_err(|_| invalid(MAX_AGE))
            .map(|value| value.map(|value| Arc::from(format!("max-age={}", value.as_secs()))))
    }

    pub(super) fn mount(
        self,
        builder: DispatcherBuilder,
        cache: Option<Arc<str>>,
    ) -> Result<DispatcherBuilder, String> {
        let builder = if self.webjars.is_empty() {
            builder
        } else {
            builder.packed_resources("/webjars/**", self.webjars, cache.clone())?
        };
        builder.packed_resources("/**", self.files, cache)
    }
}
