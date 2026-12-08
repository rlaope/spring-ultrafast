//! Runtime half of `#[cacheable]` / `#[cache_put]` / `#[cache_evict]`.
//!
//! Spring: `CacheInterceptor` / `CacheAspectSupport`, `CacheManager` bean lookup.

use std::future::Future;
use std::sync::Arc;

use ultrafast_context::beans::{BeanPostProcessor, Instance};
use ultrafast_context::core::TypeKey;
use ultrafast_context::{ApplicationContextBuilder, BeanDefinition, BeansError, ContextError};
use ultrafast_expression::{EvaluationContext, SpelExpressionParser, Value};

use crate::cache::{Cache, CacheKey, CacheManager, CacheValue};
use crate::registry::NamedRegistry;

static MANAGERS: NamedRegistry<dyn CacheManager> = NamedRegistry::new();

tokio::task_local! {
    static OVERRIDE: Arc<dyn CacheManager>;
}

/// Runs `f` with `manager` as the cache manager for every cache annotation hit by this task
/// (Spring: `CacheAspectSupport#setCacheManager`).
pub async fn with_cache_manager<F: Future>(manager: Arc<dyn CacheManager>, f: F) -> F::Output {
    OVERRIDE.scope(manager, f).await
}

/// Registers `manager` under `name` (weakly).
pub fn register_cache_manager(name: impl AsRef<str>, manager: &Arc<dyn CacheManager>) {
    MANAGERS.register(name.as_ref(), manager);
}

/// Registers every created bean that exposes `dyn CacheManager`.
pub struct CacheManagerPostProcessor;

impl BeanPostProcessor for CacheManagerPostProcessor {
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        name: &str,
        def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        let key = TypeKey::of::<dyn CacheManager>();
        let found = if def.bean_type == key {
            Some(bean.clone())
        } else {
            def.view(key).map(|v| (v.cast)(&bean))
        };
        if let Some(inst) = found {
            if let Some(m) = ultrafast_context::beans::downcast::<dyn CacheManager>(&inst) {
                register_cache_manager(name, &m);
            }
        }
        Ok(bean)
    }
}

pub(crate) fn install(b: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
    let taken = std::mem::take(b);
    *b = taken.bean_post_processor(Arc::new(CacheManagerPostProcessor));
    Ok(())
}

/// Spring: `CacheAspectSupport#getCacheManager` + `getCache`. Panics with Spring's message when
/// no manager or cache is found (Spring throws `IllegalStateException`).
pub fn resolve_caches(names: &[&str], qualifier: Option<&str>) -> Vec<Arc<dyn Cache>> {
    let manager = match OVERRIDE.try_with(Arc::clone) {
        Ok(m) => m,
        Err(_) => MANAGERS
            .determine(qualifier, "cacheManager", "CacheManager")
            .unwrap_or_else(|e| {
                panic!(
                    "No CacheManager: {e} (register a bean that provides dyn CacheManager, or use with_cache_manager)"
                )
            }),
    };
    names
        .iter()
        .map(|n| {
            manager.get_cache(n).unwrap_or_else(|| {
                panic!("IllegalArgumentException: Cannot find cache named '{n}' for the cache operation")
            })
        })
        .collect()
}

/// Spring `SimpleKeyGenerator`: no params -> `SimpleKey []`, one param -> that param, else
/// the params joined by `, `.
pub fn default_key(parts: &[String]) -> CacheKey {
    match parts {
        [] => "SimpleKey []".to_string(),
        [one] => one.clone(),
        many => format!("SimpleKey [{}]", many.join(", ")),
    }
}

/// First hit over `caches` (Spring: `findCachedValue`).
pub fn lookup<T: Clone + 'static>(caches: &[Arc<dyn Cache>], key: &str) -> Option<T> {
    caches
        .iter()
        .find_map(|c| c.get(key).and_then(|v| v.downcast_ref::<T>().cloned()))
}

/// Stores into every cache.
pub fn store<T: Clone + Send + Sync + 'static>(caches: &[Arc<dyn Cache>], key: &str, v: &T) {
    for c in caches {
        let val: CacheValue = Arc::new(v.clone());
        if let Err(e) = c.put(key, val) {
            eprintln!("ultrafast-context-support: cache put failed: {e}");
        }
    }
}

/// Spring `performCacheEvict`.
pub fn evict(caches: &[Arc<dyn Cache>], key: Option<&CacheKey>, all_entries: bool) {
    for c in caches {
        match (all_entries, key) {
            (false, Some(k)) => c.evict(k),
            _ => c.clear(),
        }
    }
}

/// Variables bound for the key/condition/unless expressions.
pub type Vars = Vec<(&'static str, Value)>;

/// Evaluates the SpEL attributes of one cache operation (Spring: `CacheOperationExpressionEvaluator`).
pub struct KeyContext {
    ctx: EvaluationContext,
}

impl KeyContext {
    /// Context with `vars` as `#name` variables.
    pub fn new(vars: &Vars) -> Self {
        let ctx = EvaluationContext::default();
        for (n, v) in vars {
            ctx.set_variable(n, v.clone());
        }
        KeyContext { ctx }
    }

    /// Binds `#result`.
    pub fn with_result(self, result: Option<Value>) -> Self {
        if let Some(r) = result {
            self.ctx.set_variable("result", r);
        }
        self
    }

    fn eval(&self, expr: &str) -> Value {
        let parsed = SpelExpressionParser::new()
            .parse_expression(expr)
            .unwrap_or_else(|e| {
                panic!("IllegalStateException: invalid cache expression '{expr}': {e}")
            });
        parsed.get_value_in(&self.ctx).unwrap_or_else(|e| {
            panic!("IllegalStateException: cache expression '{expr}' failed: {e}")
        })
    }

    /// Key expression -> key text. A null key is an error like Spring's `Null key returned`.
    pub fn eval_key(&self, expr: &str) -> CacheKey {
        let v = self.eval(expr);
        if v.is_null() {
            panic!(
                "IllegalArgumentException: Null key returned for cache operation (key expression '{expr}')"
            );
        }
        v.to_java_string()
    }

    /// `condition` (absent = true).
    pub fn condition(&self, expr: Option<&str>) -> bool {
        match expr {
            None => true,
            Some(e) => matches!(self.eval(e), Value::Bool(true)),
        }
    }

    /// `unless` (absent = false).
    pub fn unless(&self, expr: Option<&str>) -> bool {
        match expr {
            None => false,
            Some(e) => matches!(self.eval(e), Value::Bool(true)),
        }
    }
}

// Specialization by autoref. The probe call `(&&&SpelProbe(x)).to_spel()` tries receiver
// types in the order Self = &&P, &&&P, &P, P, so each tier is implemented on one of them.
/// Probe for argument conversion. Not public API.
pub struct SpelProbe<'a, T: ?Sized>(pub &'a T);

/// `Clone + Into<Value>` (tried first).
pub trait SpelTier1 {
    /// Converts.
    fn to_spel(&self) -> Value;
}
impl<T: Clone + Into<Value>> SpelTier1 for &&SpelProbe<'_, T> {
    fn to_spel(&self) -> Value {
        self.0.clone().into()
    }
}
/// `Display`.
pub trait SpelTier2 {
    /// Converts.
    fn to_spel(&self) -> Value;
}
impl<T: std::fmt::Display + ?Sized> SpelTier2 for &&&SpelProbe<'_, T> {
    fn to_spel(&self) -> Value {
        Value::str(self.0.to_string())
    }
}
/// `Debug`.
pub trait SpelTier3 {
    /// Converts.
    fn to_spel(&self) -> Value;
}
impl<T: std::fmt::Debug + ?Sized> SpelTier3 for &SpelProbe<'_, T> {
    fn to_spel(&self) -> Value {
        Value::str(format!("{:?}", self.0))
    }
}
/// Anything else is `null`.
pub trait SpelTier4 {
    /// Converts.
    fn to_spel(&self) -> Value;
}
impl<T: ?Sized> SpelTier4 for SpelProbe<'_, T> {
    fn to_spel(&self) -> Value {
        Value::Null
    }
}

/// Default key text: `Debug` (tried first), else `?`.
pub trait KeyTier1 {
    /// Text.
    fn key_text(&self) -> String;
}
impl<T: std::fmt::Debug + ?Sized> KeyTier1 for &SpelProbe<'_, T> {
    fn key_text(&self) -> String {
        format!("{:?}", self.0)
    }
}
/// Fallback.
pub trait KeyTier2 {
    /// Text.
    fn key_text(&self) -> String;
}
impl<T: ?Sized> KeyTier2 for &&SpelProbe<'_, T> {
    fn key_text(&self) -> String {
        "?".to_string()
    }
}

/// Converts a `&T` to a SpEL [`Value`] (best effort). Not public API.
#[doc(hidden)]
#[macro_export]
macro_rules! __to_spel {
    ($e:expr) => {{
        #[allow(unused_imports)]
        use $crate::__private::{SpelTier1, SpelTier2, SpelTier3, SpelTier4};
        (&&&$crate::__private::SpelProbe($e)).to_spel()
    }};
}

/// Default key text of a `&T`. Not public API.
#[doc(hidden)]
#[macro_export]
macro_rules! __key_text {
    ($e:expr) => {{
        #[allow(unused_imports)]
        use $crate::__private::{KeyTier1, KeyTier2};
        (&&$crate::__private::SpelProbe($e)).key_text()
    }};
}
