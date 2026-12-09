//! Cache abstraction and the moka backend.
//!
//! Spring: `org.springframework.cache.Cache`, `CacheManager`, `CacheResolver`,
//! `org.springframework.cache.caffeine.CaffeineCache` / `CaffeineCacheManager` (moka is the
//! Rust Caffeine), `cache.transaction.TransactionAwareCacheDecorator`.

use std::any::Any;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ultrafast_tx::sync;
use ultrafast_tx::{CompletionStatus, TransactionError, TransactionSynchronization};

/// Cache key. Spring: `Object` (default `SimpleKey`); here the key's text form.
pub type CacheKey = String;

/// A cached value, type-erased.
pub type CacheValue = Arc<dyn Any + Send + Sync>;

/// Spring: `org.springframework.cache.support.NullValue`: a cached `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NullValue;

impl NullValue {
    /// The stored form of `null`.
    pub fn value() -> CacheValue {
        Arc::new(NullValue)
    }
    /// Whether `v` is the stored `null`.
    pub fn is(v: &CacheValue) -> bool {
        v.is::<NullValue>()
    }
}

/// Cache failures.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CacheError {
    /// Spring: `IllegalArgumentException`.
    #[error("{0}")]
    IllegalArgument(String),
    /// Spring: `IllegalStateException`.
    #[error("{0}")]
    IllegalState(String),
    /// Spring: `NoSuchBeanDefinitionException` for a `CacheManager`.
    #[error("{0}")]
    NoSuchManager(String),
}

/// Spring: `org.springframework.cache.Cache`.
pub trait Cache: Send + Sync {
    /// Spring: `getName`.
    fn get_name(&self) -> &str;
    /// Spring: `get(key)`; `Some(NullValue)` is a cached `null`.
    fn get(&self, key: &str) -> Option<CacheValue>;
    /// Spring: `put`.
    fn put(&self, key: &str, value: CacheValue) -> Result<(), CacheError>;
    /// Spring: `putIfAbsent`: the existing value, or `None` when `value` was stored.
    fn put_if_absent(&self, key: &str, value: CacheValue)
    -> Result<Option<CacheValue>, CacheError>;
    /// Spring: `evict`.
    fn evict(&self, key: &str);
    /// Spring: `evictIfPresent`.
    fn evict_if_present(&self, key: &str) -> bool {
        let had = self.get(key).is_some();
        self.evict(key);
        had
    }
    /// Spring: `clear`.
    fn clear(&self);
    /// Spring: `invalidate`: true when the cache held entries.
    fn invalidate(&self) -> bool {
        self.clear();
        true
    }
    /// Spring: `get(key, Callable)`: the cached value, or the loaded one (stored).
    fn get_or_load(
        &self,
        key: &str,
        loader: &dyn Fn() -> Result<CacheValue, CacheError>,
    ) -> Result<CacheValue, CacheError> {
        if let Some(v) = self.get(key) {
            return Ok(v);
        }
        let v = loader()?;
        self.put(key, v.clone())?;
        Ok(v)
    }
    /// The actual native backing cache type, for runtime diagnostics.
    fn target_type(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
    /// Downcast support.
    fn as_any(&self) -> &dyn Any;
}

/// Typed read (Spring: `Cache#get(key, Class)`); `None` on a miss, a cached null or a type
/// mismatch.
pub fn get_as<T: Clone + 'static>(cache: &dyn Cache, key: &str) -> Option<T> {
    cache.get(key)?.downcast_ref::<T>().cloned()
}

/// Spring: `org.springframework.cache.CacheManager`.
pub trait CacheManager: Send + Sync {
    /// Spring: `getCache`.
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>>;
    /// Spring: `getCacheNames`.
    fn get_cache_names(&self) -> Vec<String>;
}

/// Spring: `org.springframework.cache.interceptor.CacheResolver`.
pub trait CacheResolver: Send + Sync {
    /// Spring: `resolveCaches`.
    fn resolve_caches(&self, names: &[&str]) -> Result<Vec<Arc<dyn Cache>>, CacheError>;
}

/// Spring: `SimpleCacheResolver`: looks every name up in a manager.
pub struct SimpleCacheResolver {
    manager: Arc<dyn CacheManager>,
}

impl SimpleCacheResolver {
    /// Spring: `new SimpleCacheResolver(cacheManager)`.
    pub fn new(manager: Arc<dyn CacheManager>) -> Self {
        SimpleCacheResolver { manager }
    }
}

impl CacheResolver for SimpleCacheResolver {
    fn resolve_caches(&self, names: &[&str]) -> Result<Vec<Arc<dyn Cache>>, CacheError> {
        names
            .iter()
            .map(|n| {
                self.manager.get_cache(n).ok_or_else(|| {
                    CacheError::IllegalArgument(format!(
                        "Cannot find cache named '{n}' for the cacheable operation"
                    ))
                })
            })
            .collect()
    }
}

/// Spring: `NamedCacheResolver`: always the configured cache names, whatever the operation says.
pub struct NamedCacheResolver {
    manager: Arc<dyn CacheManager>,
    names: Vec<String>,
}

impl NamedCacheResolver {
    /// Spring: `new NamedCacheResolver(cacheManager, cacheNames)`.
    pub fn new(manager: Arc<dyn CacheManager>, names: &[&str]) -> Self {
        NamedCacheResolver {
            manager,
            names: names.iter().map(|s| s.to_string()).collect(),
        }
    }
}

impl CacheResolver for NamedCacheResolver {
    fn resolve_caches(&self, _names: &[&str]) -> Result<Vec<Arc<dyn Cache>>, CacheError> {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        SimpleCacheResolver::new(self.manager.clone()).resolve_caches(&names)
    }
}

// ------------------------------------------------------------------ moka cache

/// Caffeine-style cache settings (Spring: `CaffeineSpec` / `Caffeine`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheSpec {
    /// `maximumSize=`.
    pub maximum_size: Option<u64>,
    /// `expireAfterWrite=`.
    pub expire_after_write: Option<Duration>,
    /// `expireAfterAccess=`.
    pub expire_after_access: Option<Duration>,
    /// `initialCapacity=`.
    pub initial_capacity: Option<usize>,
}

impl CacheSpec {
    /// Spring: `CaffeineSpec.parse`: `maximumSize=500,expireAfterWrite=10m,initialCapacity=10`.
    /// Durations take `d`, `h`, `m` or `s` suffixes.
    pub fn parse(text: &str) -> Result<CacheSpec, CacheError> {
        let mut spec = CacheSpec::default();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=').ok_or_else(|| {
                CacheError::IllegalArgument(format!("cache spec key '{part}' needs a value"))
            })?;
            let num = |v: &str| {
                v.trim().parse::<u64>().map_err(|_| {
                    CacheError::IllegalArgument(format!("invalid cache spec value '{v}' for '{k}'"))
                })
            };
            let dur = |v: &str| -> Result<Duration, CacheError> {
                let v = v.trim();
                let (digits, unit) = v.split_at(v.len().saturating_sub(1));
                let n = num(digits)?;
                match unit {
                    "d" => Ok(Duration::from_secs(n * 86_400)),
                    "h" => Ok(Duration::from_secs(n * 3_600)),
                    "m" => Ok(Duration::from_secs(n * 60)),
                    "s" => Ok(Duration::from_secs(n)),
                    _ => Err(CacheError::IllegalArgument(format!(
                        "invalid duration '{v}' for '{k}' (use d, h, m or s)"
                    ))),
                }
            };
            match k.trim() {
                "maximumSize" => spec.maximum_size = Some(num(v)?),
                "initialCapacity" => spec.initial_capacity = Some(num(v)? as usize),
                "expireAfterWrite" => spec.expire_after_write = Some(dur(v)?),
                "expireAfterAccess" => spec.expire_after_access = Some(dur(v)?),
                other => {
                    return Err(CacheError::IllegalArgument(format!(
                        "unknown cache spec key '{other}'"
                    )));
                }
            }
        }
        Ok(spec)
    }
}

/// Spring: `CaffeineCache` (backed by moka).
pub struct MokaCache {
    name: String,
    store: moka::sync::Cache<String, CacheValue>,
    allow_null: bool,
}

impl MokaCache {
    /// Unbounded cache that allows nulls.
    pub fn new(name: impl Into<String>) -> Self {
        Self::with_spec(name, &CacheSpec::default(), true)
    }

    /// Spring: `new CaffeineCache(name, caffeine.build(), allowNullValues)`.
    pub fn with_spec(name: impl Into<String>, spec: &CacheSpec, allow_null: bool) -> Self {
        let mut b = moka::sync::Cache::builder();
        if let Some(n) = spec.maximum_size {
            b = b.max_capacity(n);
        }
        if let Some(n) = spec.initial_capacity {
            b = b.initial_capacity(n);
        }
        if let Some(d) = spec.expire_after_write {
            b = b.time_to_live(d);
        }
        if let Some(d) = spec.expire_after_access {
            b = b.time_to_idle(d);
        }
        MokaCache {
            name: name.into(),
            store: b.build(),
            allow_null,
        }
    }

    /// Spring: `isAllowNullValues`.
    pub fn is_allow_null_values(&self) -> bool {
        self.allow_null
    }

    /// Spring: `getNativeCache().estimatedSize()` after pending maintenance.
    pub fn estimated_size(&self) -> u64 {
        self.store.run_pending_tasks();
        self.store.entry_count()
    }

    fn check(&self, v: &CacheValue) -> Result<(), CacheError> {
        if !self.allow_null && NullValue::is(v) {
            return Err(CacheError::IllegalArgument(format!(
                "Cache '{}' is configured to not allow null values but null was provided",
                self.name
            )));
        }
        Ok(())
    }
}

impl Cache for MokaCache {
    fn get_name(&self) -> &str {
        &self.name
    }
    fn get(&self, key: &str) -> Option<CacheValue> {
        self.store.get(key)
    }
    fn put(&self, key: &str, value: CacheValue) -> Result<(), CacheError> {
        self.check(&value)?;
        self.store.insert(key.to_string(), value);
        Ok(())
    }
    fn put_if_absent(
        &self,
        key: &str,
        value: CacheValue,
    ) -> Result<Option<CacheValue>, CacheError> {
        self.check(&value)?;
        let entry = self.store.entry(key.to_string()).or_insert(value);
        Ok(if entry.is_fresh() {
            None
        } else {
            Some(entry.into_value())
        })
    }
    fn evict(&self, key: &str) {
        self.store.invalidate(key);
    }
    fn evict_if_present(&self, key: &str) -> bool {
        self.store.remove(key).is_some()
    }
    fn clear(&self) {
        self.store.invalidate_all();
    }
    fn invalidate(&self) -> bool {
        let had = self.estimated_size() > 0;
        self.store.invalidate_all();
        had
    }
    fn get_or_load(
        &self,
        key: &str,
        loader: &dyn Fn() -> Result<CacheValue, CacheError>,
    ) -> Result<CacheValue, CacheError> {
        match self.store.try_get_with(key.to_string(), || {
            let v = loader()?;
            self.check(&v)?;
            Ok::<_, CacheError>(v)
        }) {
            Ok(v) => Ok(v),
            Err(e) => Err((*e).clone()),
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

// ------------------------------------------------------------------ managers

struct ManagerState {
    caches: BTreeMap<String, Arc<dyn Cache>>,
    custom: HashSet<String>,
    dynamic: bool,
    spec: CacheSpec,
    allow_null: bool,
    transaction_aware: bool,
}

/// Spring: `CaffeineCacheManager` (moka backend), including
/// `AbstractTransactionSupportingCacheManager#setTransactionAware`.
pub struct MokaCacheManager {
    state: Mutex<ManagerState>,
}

impl Default for MokaCacheManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MokaCacheManager {
    /// Spring: `new CaffeineCacheManager()`: dynamic mode, null values allowed.
    pub fn new() -> Self {
        MokaCacheManager {
            state: Mutex::new(ManagerState {
                caches: BTreeMap::new(),
                custom: HashSet::new(),
                dynamic: true,
                spec: CacheSpec::default(),
                allow_null: true,
                transaction_aware: false,
            }),
        }
    }

    /// Spring: `new CaffeineCacheManager(String...)`: static mode.
    pub fn with_names(names: &[&str]) -> Self {
        let m = Self::new();
        m.set_cache_names(Some(names));
        m
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ManagerState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn create(st: &ManagerState, name: &str) -> Arc<dyn Cache> {
        let c: Arc<dyn Cache> = Arc::new(MokaCache::with_spec(name, &st.spec, st.allow_null));
        Self::decorate(st, c)
    }

    fn decorate(st: &ManagerState, c: Arc<dyn Cache>) -> Arc<dyn Cache> {
        if st.transaction_aware {
            Arc::new(TransactionAwareCacheDecorator::new(c))
        } else {
            c
        }
    }

    fn refresh(st: &mut ManagerState) {
        let names: Vec<String> = st
            .caches
            .keys()
            .filter(|n| !st.custom.contains(*n))
            .cloned()
            .collect();
        for n in names {
            let c = Self::create(st, &n);
            st.caches.insert(n, c);
        }
    }

    /// Spring: `setCacheNames`: `Some` switches to static mode with exactly these caches;
    /// `None` switches back to dynamic mode.
    pub fn set_cache_names(&self, names: Option<&[&str]>) {
        let mut st = self.lock();
        match names {
            Some(names) => {
                for n in names {
                    let c = Self::create(&st, n);
                    st.caches.insert((*n).to_string(), c);
                }
                st.dynamic = false;
            }
            None => st.dynamic = true,
        }
    }

    /// Spring: `setCaffeineSpec` / `setCacheSpecification`. Rebuilds the non-custom caches.
    pub fn set_spec(&self, spec: CacheSpec) {
        let mut st = self.lock();
        if st.spec != spec {
            st.spec = spec;
            Self::refresh(&mut st);
        }
    }

    /// Spring: `setCacheSpecification(String)`.
    pub fn set_specification(&self, text: &str) -> Result<(), CacheError> {
        self.set_spec(CacheSpec::parse(text)?);
        Ok(())
    }

    /// Spring: `setAllowNullValues`. Rebuilds the non-custom caches when it changes.
    pub fn set_allow_null_values(&self, allow: bool) {
        let mut st = self.lock();
        if st.allow_null != allow {
            st.allow_null = allow;
            Self::refresh(&mut st);
        }
    }

    /// Spring: `isAllowNullValues`.
    pub fn is_allow_null_values(&self) -> bool {
        self.lock().allow_null
    }

    /// Spring: `setTransactionAware`: cache writes wait for the surrounding transaction's commit.
    pub fn set_transaction_aware(&self, aware: bool) {
        let mut st = self.lock();
        st.transaction_aware = aware;
        Self::refresh(&mut st);
    }

    /// Spring: `isDynamic`.
    pub fn is_dynamic(&self) -> bool {
        self.lock().dynamic
    }

    /// Spring: `registerCustomCache`.
    pub fn register_custom_cache(&self, name: &str, cache: Arc<dyn Cache>) {
        let mut st = self.lock();
        st.custom.insert(name.to_string());
        let c = Self::decorate(&st, cache);
        st.caches.insert(name.to_string(), c);
    }

    /// Spring: `removeCache`.
    pub fn remove_cache(&self, name: &str) {
        let mut st = self.lock();
        st.custom.remove(name);
        st.caches.remove(name);
    }

    /// Spring: `resetCaches`: clears every cache; in dynamic mode drops the lazily created ones.
    pub fn reset_caches(&self) {
        let mut st = self.lock();
        for c in st.caches.values() {
            c.clear();
        }
        if st.dynamic {
            let custom = st.custom.clone();
            st.caches.retain(|n, _| custom.contains(n));
        }
    }
}

impl CacheManager for MokaCacheManager {
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>> {
        let mut st = self.lock();
        if let Some(c) = st.caches.get(name) {
            return Some(c.clone());
        }
        if st.dynamic {
            let c = Self::create(&st, name);
            st.caches.insert(name.to_string(), c.clone());
            return Some(c);
        }
        None
    }
    fn get_cache_names(&self) -> Vec<String> {
        self.lock().caches.keys().cloned().collect()
    }
}

/// Spring: `SimpleCacheManager`: a fixed set of caches.
#[derive(Default)]
pub struct SimpleCacheManager {
    caches: BTreeMap<String, Arc<dyn Cache>>,
}

impl SimpleCacheManager {
    /// Spring: `setCaches`.
    pub fn new(caches: Vec<Arc<dyn Cache>>) -> Self {
        SimpleCacheManager {
            caches: caches
                .into_iter()
                .map(|c| (c.get_name().to_string(), c))
                .collect(),
        }
    }
}

impl CacheManager for SimpleCacheManager {
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>> {
        self.caches.get(name).cloned()
    }
    fn get_cache_names(&self) -> Vec<String> {
        self.caches.keys().cloned().collect()
    }
}

/// Spring: `TransactionAwareCacheManagerProxy`: decorates every cache of a manager.
pub struct TransactionAwareCacheManagerProxy {
    target: Arc<dyn CacheManager>,
}

impl TransactionAwareCacheManagerProxy {
    /// Spring: `new TransactionAwareCacheManagerProxy(targetCacheManager)`.
    pub fn new(target: Arc<dyn CacheManager>) -> Self {
        TransactionAwareCacheManagerProxy { target }
    }
}

impl CacheManager for TransactionAwareCacheManagerProxy {
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>> {
        self.target
            .get_cache(name)
            .map(|c| Arc::new(TransactionAwareCacheDecorator::new(c)) as Arc<dyn Cache>)
    }
    fn get_cache_names(&self) -> Vec<String> {
        self.target.get_cache_names()
    }
}

// ------------------------------------------------------------------ tx-aware decorator

/// Spring: `TransactionAwareCacheDecorator`: `put`, `evict` and `clear` made inside a
/// transaction run after it commits (immediately when no synchronization is active).
pub struct TransactionAwareCacheDecorator {
    target: Arc<dyn Cache>,
}

enum Op {
    Put(String, CacheValue),
    Evict(String),
    Clear,
}

struct AfterCommit {
    target: Arc<dyn Cache>,
    op: Mutex<Option<Op>>,
}

impl TransactionSynchronization for AfterCommit {
    fn after_commit(&self) -> Result<(), TransactionError> {
        if let Some(op) = self.op.lock().unwrap_or_else(|p| p.into_inner()).take() {
            match op {
                Op::Put(k, v) => {
                    let _ = self.target.put(&k, v);
                }
                Op::Evict(k) => self.target.evict(&k),
                Op::Clear => self.target.clear(),
            }
        }
        Ok(())
    }
    fn after_completion(&self, _status: CompletionStatus) {}
}

impl TransactionAwareCacheDecorator {
    /// Spring: `new TransactionAwareCacheDecorator(targetCache)`.
    pub fn new(target: Arc<dyn Cache>) -> Self {
        TransactionAwareCacheDecorator { target }
    }

    /// Spring: `getTargetCache`.
    pub fn get_target_cache(&self) -> &Arc<dyn Cache> {
        &self.target
    }

    fn defer(&self, op: Op) -> Result<(), Op> {
        if !sync::is_synchronization_active() {
            return Err(op);
        }
        let s = Arc::new(AfterCommit {
            target: self.target.clone(),
            op: Mutex::new(Some(op)),
        });
        match sync::register_synchronization(s.clone()) {
            Ok(()) => Ok(()),
            Err(_) => Err(s
                .op
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .unwrap_or(Op::Clear)),
        }
    }
}

impl Cache for TransactionAwareCacheDecorator {
    fn get_name(&self) -> &str {
        self.target.get_name()
    }
    fn get(&self, key: &str) -> Option<CacheValue> {
        self.target.get(key)
    }
    fn put(&self, key: &str, value: CacheValue) -> Result<(), CacheError> {
        match self.defer(Op::Put(key.to_string(), value)) {
            Ok(()) => Ok(()),
            Err(Op::Put(k, v)) => self.target.put(&k, v),
            Err(_) => Ok(()),
        }
    }
    fn put_if_absent(
        &self,
        key: &str,
        value: CacheValue,
    ) -> Result<Option<CacheValue>, CacheError> {
        self.target.put_if_absent(key, value)
    }
    fn evict(&self, key: &str) {
        if let Err(Op::Evict(k)) = self.defer(Op::Evict(key.to_string())) {
            self.target.evict(&k);
        }
    }
    fn evict_if_present(&self, key: &str) -> bool {
        self.target.evict_if_present(key)
    }
    fn clear(&self) {
        if let Err(Op::Clear) = self.defer(Op::Clear) {
            self.target.clear();
        }
    }
    fn invalidate(&self) -> bool {
        self.target.invalidate()
    }
    fn get_or_load(
        &self,
        key: &str,
        loader: &dyn Fn() -> Result<CacheValue, CacheError>,
    ) -> Result<CacheValue, CacheError> {
        self.target.get_or_load(key, loader)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}
