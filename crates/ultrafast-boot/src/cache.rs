//! Cache starter. The native cache manager can also back generated JCache adapters.
use crate::{AutoConfiguration, BeanSelector, BootError, Condition, Plan};
use std::{collections::BTreeSet, sync::Arc};
use ultrafast_context::{BeanDefinition, BeansError, StandardEnvironment};
use ultrafast_context_support::{Cache, CacheError, CacheManager, CacheValue, MokaCacheManager};

pub const NAME: &str = "org.springframework.boot.cache.autoconfigure.CacheAutoConfiguration";

/// Add the cache starter and back off when the app supplies a `CacheManager` or resolver.
pub fn register(plan: Plan) -> Plan {
    plan.configuration(
        AutoConfiguration::new(NAME, || {
            vec![
                BeanDefinition::builder::<ConfiguredCacheManager>("cacheManager")
                    .factory(|bf| {
                        let env = bf.inject::<StandardEnvironment>(None, None)?;
                        ConfiguredCacheManager::new(&env)
                            .map(Arc::new)
                            .map_err(|e| BeansError::User(Box::new(e)))
                    })
                    .provides::<dyn CacheManager>(|v| v)
                    .build(),
            ]
        })
        .when(Condition::MissingBeans(vec![
            BeanSelector::of::<dyn CacheManager>(),
            BeanSelector::Name("cacheResolver".to_owned()),
        ])),
    )
}

/// Native cache selections supported by the starter.
pub enum ConfiguredCacheManager {
    Moka(MokaCacheManager),
    Disabled,
}

impl ConfiguredCacheManager {
    pub fn new(env: &StandardEnvironment) -> Result<Self, BootError> {
        if env.contains_property("spring.cache.jcache.config")
            || env.contains_property("spring.cache.jcache.provider")
        {
            return Err(BootError::Config(
                "a custom JCache provider/configuration is unsupported".into(),
            ));
        }
        let mode = env.get_property_or("spring.cache.type", "simple")?;
        if mode.eq_ignore_ascii_case("none") {
            return Ok(Self::Disabled);
        }
        if !["caffeine", "jcache", "simple"]
            .iter()
            .any(|value| mode.eq_ignore_ascii_case(value))
        {
            return Err(BootError::Config(format!(
                "unsupported spring.cache.type {mode:?}"
            )));
        }
        let manager = MokaCacheManager::new();
        if let Some(spec) = env.get_property("spring.cache.caffeine.spec")? {
            if !mode.eq_ignore_ascii_case("caffeine") {
                return Err(BootError::Config(
                    "spring.cache.caffeine.spec requires cache type caffeine".into(),
                ));
            }
            manager
                .set_specification(&spec)
                .map_err(|e| BootError::Config(e.to_string()))?;
        }
        if let Some(names) = env.get_property_vec::<String>("spring.cache.cache-names")? {
            let names: Vec<_> = names
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
                return Err(BootError::Config(
                    "duplicate names in spring.cache.cache-names".into(),
                ));
            }
            manager.set_cache_names(Some(&names));
        }
        if mode.eq_ignore_ascii_case("jcache") {
            manager.set_allow_null_values(false);
        }
        Ok(Self::Moka(manager))
    }
}

impl CacheManager for ConfiguredCacheManager {
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>> {
        match self {
            Self::Moka(manager) => manager.get_cache(name),
            Self::Disabled => Some(Arc::new(DisabledCache(name.into()))),
        }
    }
    fn get_cache_names(&self) -> Vec<String> {
        match self {
            Self::Moka(manager) => manager.get_cache_names(),
            Self::Disabled => Vec::new(),
        }
    }
}

struct DisabledCache(String);
impl Cache for DisabledCache {
    fn get_name(&self) -> &str {
        &self.0
    }
    fn get(&self, _: &str) -> Option<CacheValue> {
        None
    }
    fn put(&self, _: &str, _: CacheValue) -> Result<(), CacheError> {
        Ok(())
    }
    fn put_if_absent(&self, _: &str, _: CacheValue) -> Result<Option<CacheValue>, CacheError> {
        Ok(None)
    }
    fn evict(&self, _: &str) {}
    fn clear(&self) {}
    fn invalidate(&self) -> bool {
        false
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
