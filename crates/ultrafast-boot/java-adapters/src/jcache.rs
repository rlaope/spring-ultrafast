//! The supported Caffeine JCache configuration subset on the application's heap.
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::{Arc, Mutex},
};
use ultrafast_context_support::{Cache, CacheManager, CacheSpec, MokaCache};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const OBJECT: &str = "java.lang.Object";
const MANAGER: &str = "javax.cache.CacheManager";
const CACHE: &str = "javax.cache.Cache";
const CONFIGURATION: &str = "javax.cache.configuration.Configuration";
const COMPLETE: &str = "javax.cache.configuration.CompleteConfiguration";
const MUTABLE: &str = "javax.cache.configuration.MutableConfiguration";
const SNAPSHOT: &str = "com.github.benmanes.caffeine.jcache.configuration.CaffeineConfiguration";
const CACHE_EXCEPTION: &str = "javax.cache.CacheException";
const CUSTOMIZER: &str = "org.springframework.boot.cache.autoconfigure.JCacheManagerCustomizer";
pub(super) const CUSTOMIZER_DESCRIPTOR: &str =
    "Lorg/springframework/boot/cache/autoconfigure/JCacheManagerCustomizer;";
pub(super) const PROVIDER: &str = "com.github.benmanes.caffeine.jcache.spi.CaffeineCachingProvider";
pub(super) const CAFFEINE: &str = "com.github.benmanes.caffeine.cache.Caffeine";

pub fn manager_type(heap: &mut Heap) {
    heap.set_parents(MANAGER, &[OBJECT, "java.io.Closeable"]);
}

pub fn cache_type(heap: &mut Heap) {
    heap.set_parents(CACHE, &[OBJECT, "java.lang.Iterable", "java.io.Closeable"]);
}

pub fn exception_type(heap: &mut Heap) {
    heap.set_parents(CACHE_EXCEPTION, &["java.lang.RuntimeException"]);
}

pub fn configuration_type(heap: &mut Heap) {
    heap.set_parents(CONFIGURATION, &[OBJECT, "java.io.Serializable"]);
}

pub fn complete_configuration_type(heap: &mut Heap) {
    heap.set_parents(COMPLETE, &[CONFIGURATION]);
}

pub fn mutable_configuration_type(heap: &mut Heap) {
    heap.set_parents(MUTABLE, &[OBJECT, COMPLETE]);
}

pub fn customizer_type(heap: &mut Heap) {
    heap.set_parents(CUSTOMIZER, &[OBJECT]);
}

#[derive(Clone, Copy, Default)]
struct Configuration {
    statistics_enabled: bool,
}

pub fn configuration_init(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    // The configuration stores only the statistics flag.
    heap.set_native_leaf(receiver, Configuration::default())?;
    Ok(Value::Void)
}

pub fn set_statistics_enabled(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Boolean(enabled)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<Configuration>(receiver)?
        .statistics_enabled = enabled;
    Ok(receiver)
}

pub fn is_statistics_enabled(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    Ok(Value::Boolean(
        heap.native_mut::<Configuration>(receiver)?
            .statistics_enabled,
    ))
}

#[derive(Default)]
pub(super) struct Manager(Mutex<BTreeMap<String, Arc<MokaCache>>>);

impl Manager {
    fn insert(&self, name: String) -> bool {
        let mut stores = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        match stores.entry(name) {
            Entry::Occupied(_) => false,
            Entry::Vacant(entry) => {
                let name = entry.key().clone();
                entry.insert(Arc::new(MokaCache::with_spec(
                    name,
                    &CacheSpec::default(),
                    false,
                )));
                true
            }
        }
    }

    pub(super) fn new(heap: &mut Heap, names: Vec<String>) -> JavaResult<(Arc<Self>, Value)> {
        let manager = Arc::new(Self::default());
        for name in names {
            if !manager.insert(name) {
                return Err(heap
                    .throw_with_message(CACHE_EXCEPTION, "A cache with that name already exists"));
            }
        }
        manager_type(heap);
        cache_type(heap);
        exception_type(heap);
        let reference = heap.object(MANAGER, &[]);
        // The manager owns native caches; Java cache values use RootedValue handles.
        heap.set_native_leaf(reference, Arc::clone(&manager))?;
        Ok((manager, reference))
    }
}

impl CacheManager for Manager {
    fn get_cache(&self, name: &str) -> Option<Arc<dyn Cache>> {
        self.0
            .lock()
            .ok()?
            .get(name)
            .cloned()
            .map(|v| v as Arc<dyn Cache>)
    }

    fn get_cache_names(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|caches| caches.keys().cloned().collect())
            .unwrap_or_default()
    }
}

pub fn create_cache(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, configuration] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if matches!(name, Value::Null) || matches!(configuration, Value::Null) {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let Some(name) = heap.string_units(name) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name =
        String::from_utf16(name).map_err(|_| heap.throw("java.lang.IllegalArgumentException"))?;
    let configuration = *heap.native_mut::<Configuration>(configuration)?;
    if !heap
        .native_mut::<Arc<Manager>>(receiver)?
        .insert(name.clone())
    {
        return Err(heap.throw_with_message(
            CACHE_EXCEPTION,
            &format!("A cache named {name} already exists"),
        ));
    }
    let value = heap.object(CACHE, &[]);
    // The wrapper stores only a copy of the statistics flag.
    heap.set_native_leaf(value, configuration)?;
    Ok(value)
}

pub fn get_configuration(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [ty] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if ty == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    if !matches!(
        heap.represented_class(ty),
        Some(CONFIGURATION | COMPLETE | SNAPSHOT)
    ) {
        return Err(heap.throw("java.lang.IllegalArgumentException"));
    }
    let configuration = *heap.native_mut::<Configuration>(receiver)?;
    heap.set_parents(SNAPSHOT, &[OBJECT, COMPLETE]);
    let value = heap.object(SNAPSHOT, &[]);
    // The snapshot stores only a copy of the statistics flag.
    heap.set_native_leaf(value, configuration)?;
    Ok(value)
}

pub(super) fn customize(heap: &mut Heap, callback: Value, manager: Value) -> JavaResult<()> {
    heap.invoke_virtual(callback, "customize(javax.cache.CacheManager)", &[manager])?;
    Ok(())
}
