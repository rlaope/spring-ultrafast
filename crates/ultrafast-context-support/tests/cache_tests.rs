#![allow(non_snake_case)]
//! Ports of Spring's `CaffeineCacheTests`, `CaffeineCacheManagerTests`,
//! `TransactionAwareCacheDecoratorTests`, `AbstractTransactionSupportingCacheManagerTests`,
//! `AbstractValueAdaptingCacheTests`, and `CacheResolver` semantics.

use std::sync::Arc;

use ultrafast_context_support::{
    Cache, CacheError, CacheManager, CacheResolver, CacheSpec, MokaCache, MokaCacheManager,
    NamedCacheResolver, NullValue, SimpleCacheManager, SimpleCacheResolver,
    TransactionAwareCacheDecorator, get_as,
};

fn val<T: Send + Sync + 'static>(v: T) -> Arc<dyn std::any::Any + Send + Sync> {
    Arc::new(v)
}

// ---- CaffeineCacheTests / AbstractCacheTests / AbstractValueAdaptingCacheTests

#[test]
fn caffeine_cache_tests__loading_cache_get() {
    let c = MokaCache::new("test");
    let v = c.get_or_load("k", &|| Ok(val("v".to_string()))).unwrap();
    assert_eq!(v.downcast_ref::<String>().unwrap(), "v");
    // loaded once, now cached
    let again = c
        .get_or_load("k", &|| panic!("loader must not run"))
        .unwrap();
    assert_eq!(again.downcast_ref::<String>().unwrap(), "v");
}

#[test]
fn caffeine_cache_tests__loading_cache_get_with_type() {
    let c = MokaCache::new("test");
    c.put("k", val(42_i32)).unwrap();
    assert_eq!(get_as::<i32>(&c, "k"), Some(42));
}

#[test]
fn caffeine_cache_tests__loading_cache_get_with_wrong_type() {
    let c = MokaCache::new("test");
    c.put("k", val(42_i32)).unwrap();
    assert_eq!(get_as::<String>(&c, "k"), None);
}

#[test]
fn caffeine_cache_tests__put_if_absent_null_value() {
    let c = MokaCache::new("test");
    assert!(c.put_if_absent("k", NullValue::value()).unwrap().is_none());
    let existing = c.put_if_absent("k", val("x".to_string())).unwrap().unwrap();
    assert!(NullValue::is(&existing));
}

#[test]
fn abstract_value_adapting_cache_tests__cache_put_null_value_allow_null_false() {
    let c = MokaCache::with_spec("testCacheNoNull", &CacheSpec::default(), false);
    let err = c.put("k", NullValue::value()).unwrap_err();
    let CacheError::IllegalArgument(m) = err else {
        panic!("{err:?}")
    };
    assert!(m.contains("testCacheNoNull"));
    assert!(m.contains("is configured to not allow null values but null was provided"));
}

#[test]
fn abstract_cache_tests__put_get_and_overwrite() {
    let c = MokaCache::new("c");
    assert!(c.get("a").is_none());
    c.put("a", val(1_i32)).unwrap();
    c.put("a", val(2_i32)).unwrap();
    assert_eq!(get_as::<i32>(&c, "a"), Some(2));
}

#[test]
fn abstract_cache_tests__evict_and_evict_if_present_and_clear() {
    let c = MokaCache::new("c");
    c.put("a", val(1_i32)).unwrap();
    c.put("b", val(2_i32)).unwrap();
    c.evict("a");
    assert!(c.get("a").is_none());
    assert!(c.evict_if_present("b"));
    assert!(!c.evict_if_present("b"));
    c.put("z", val(0_i32)).unwrap();
    c.clear();
    assert!(c.get("z").is_none());
}

#[test]
fn abstract_cache_tests__invalidate_reports_whether_entries_existed() {
    let c = MokaCache::new("c");
    assert!(!c.invalidate());
    c.put("a", val(1_i32)).unwrap();
    assert!(c.invalidate());
    assert!(c.get("a").is_none());
}

#[test]
fn abstract_cache_tests__put_if_absent_keeps_first_value() {
    let c = MokaCache::new("c");
    assert!(c.put_if_absent("k", val(1_i32)).unwrap().is_none());
    let prev = c.put_if_absent("k", val(2_i32)).unwrap().unwrap();
    assert_eq!(*prev.downcast_ref::<i32>().unwrap(), 1);
    assert_eq!(get_as::<i32>(&c, "k"), Some(1));
}

#[test]
fn abstract_cache_tests__loader_failure_is_not_cached() {
    let c = MokaCache::new("c");
    let err = c
        .get_or_load("k", &|| Err(CacheError::IllegalState("boom".into())))
        .unwrap_err();
    assert_eq!(err, CacheError::IllegalState("boom".into()));
    assert!(c.get("k").is_none());
}

// ---- CaffeineCacheManagerTests

#[test]
fn caffeine_cache_manager_tests__dynamic_mode() {
    let m = MokaCacheManager::new();
    let c1 = m.get_cache("c1").unwrap();
    assert_eq!(c1.get_name(), "c1");
    let c1b = m.get_cache("c1").unwrap();
    assert!(Arc::ptr_eq(&c1, &c1b));
    assert!(m.get_cache("c2").is_some());
    assert!(m.is_dynamic());
    c1.put("k", val(1_i32)).unwrap();
    m.set_allow_null_values(false);
    // rebuilt without the null allowance
    let c1c = m.get_cache("c1").unwrap();
    assert!(c1c.put("n", NullValue::value()).is_err());
}

#[test]
fn caffeine_cache_manager_tests__static_mode() {
    let m = MokaCacheManager::with_names(&["c1", "c2"]);
    assert!(!m.is_dynamic());
    assert!(m.get_cache("c1").is_some());
    assert!(m.get_cache("c2").is_some());
    assert!(m.get_cache("c3").is_none());
    let mut names = m.get_cache_names();
    names.sort();
    assert_eq!(names, ["c1", "c2"]);
}

#[test]
fn caffeine_cache_manager_tests__set_cache_name_null_restore_dynamic_mode() {
    let m = MokaCacheManager::with_names(&["c1"]);
    assert!(m.get_cache("c2").is_none());
    m.set_cache_names(None);
    assert!(m.is_dynamic());
    assert!(m.get_cache("c2").is_some());
}

#[test]
fn caffeine_cache_manager_tests__change_caffeine_spec_recreate_cache() {
    let m = MokaCacheManager::with_names(&["c1"]);
    let before = m.get_cache("c1").unwrap();
    m.set_specification("maximumSize=10").unwrap();
    let after = m.get_cache("c1").unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    // same spec again: no rebuild
    m.set_specification("maximumSize=10").unwrap();
    assert!(Arc::ptr_eq(&after, &m.get_cache("c1").unwrap()));
}

#[test]
fn caffeine_cache_manager_tests__change_cache_specification_recreate_cache() {
    let m = MokaCacheManager::with_names(&["c1"]);
    let before = m.get_cache("c1").unwrap();
    m.set_spec(CacheSpec::parse("expireAfterWrite=10m,initialCapacity=4").unwrap());
    assert!(!Arc::ptr_eq(&before, &m.get_cache("c1").unwrap()));
}

#[test]
fn caffeine_cache_manager_tests__bad_specification_is_rejected() {
    let m = MokaCacheManager::new();
    assert!(m.set_specification("bogus=1").is_err());
    assert!(m.set_specification("maximumSize=abc").is_err());
}

#[test]
fn caffeine_cache_manager_tests__custom_cache_registration() {
    let m = MokaCacheManager::with_names(&["c1"]);
    let custom: Arc<dyn Cache> = Arc::new(MokaCache::new("custom"));
    m.register_custom_cache("custom", custom.clone());
    assert!(Arc::ptr_eq(&m.get_cache("custom").unwrap(), &custom));
    // a spec change rebuilds regular caches but leaves the custom cache alone
    m.set_specification("maximumSize=1").unwrap();
    assert!(Arc::ptr_eq(&m.get_cache("custom").unwrap(), &custom));
    m.remove_cache("custom");
    assert!(m.get_cache("custom").is_none());
}

#[test]
fn caffeine_cache_manager_tests__reset_caches_clears_entries() {
    let m = MokaCacheManager::new();
    let c = m.get_cache("c").unwrap();
    c.put("k", val(1_i32)).unwrap();
    m.reset_caches();
    assert!(m.get_cache("c").unwrap().get("k").is_none());
}

// ---- CacheResolver semantics

#[test]
fn cache_resolver_tests__simple_resolver_uses_operation_names() {
    let m: Arc<dyn CacheManager> = Arc::new(MokaCacheManager::new());
    let r = SimpleCacheResolver::new(m);
    let caches = r.resolve_caches(&["a", "b"]).unwrap();
    assert_eq!(caches.len(), 2);
    assert_eq!(caches[1].get_name(), "b");
}

#[test]
fn cache_resolver_tests__simple_resolver_unknown_cache_fails() {
    let m: Arc<dyn CacheManager> = Arc::new(MokaCacheManager::with_names(&["a"]));
    let r = SimpleCacheResolver::new(m);
    let Err(err) = r.resolve_caches(&["nope"]) else {
        panic!("expected an error")
    };
    assert!(err.to_string().contains("Cannot find cache named 'nope'"));
}

#[test]
fn cache_resolver_tests__named_resolver_ignores_operation_names() {
    let m: Arc<dyn CacheManager> = Arc::new(MokaCacheManager::new());
    let r = NamedCacheResolver::new(m, &["fixed"]);
    let caches = r.resolve_caches(&["whatever"]).unwrap();
    assert_eq!(caches.len(), 1);
    assert_eq!(caches[0].get_name(), "fixed");
}

#[test]
fn simple_cache_manager_tests__lookup_by_name() {
    let a: Arc<dyn Cache> = Arc::new(MokaCache::new("a"));
    let m = SimpleCacheManager::new(vec![a.clone()]);
    assert!(Arc::ptr_eq(&m.get_cache("a").unwrap(), &a));
    assert!(m.get_cache("b").is_none());
    assert_eq!(m.get_cache_names(), ["a"]);
}

// ---- TransactionAwareCacheDecoratorTests (outside a transaction)

#[test]
fn transaction_aware_cache_decorator_tests__get_target_cache() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    assert!(Arc::ptr_eq(d.get_target_cache(), &target));
    assert_eq!(d.get_name(), "t");
}

#[test]
fn transaction_aware_cache_decorator_tests__regular_operations_on_target() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    target.put("a", val(1_i32)).unwrap();
    assert_eq!(get_as::<i32>(&d, "a"), Some(1));
}

#[test]
fn transaction_aware_cache_decorator_tests__put_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    d.put("a", val(1_i32)).unwrap();
    assert_eq!(get_as::<i32>(target.as_ref(), "a"), Some(1));
}

#[test]
fn transaction_aware_cache_decorator_tests__put_if_absent_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    assert!(d.put_if_absent("a", val(1_i32)).unwrap().is_none());
    assert!(d.put_if_absent("a", val(2_i32)).unwrap().is_some());
    assert_eq!(get_as::<i32>(target.as_ref(), "a"), Some(1));
}

#[test]
fn transaction_aware_cache_decorator_tests__evict_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    target.put("a", val(1_i32)).unwrap();
    d.evict("a");
    assert!(target.get("a").is_none());
}

#[test]
fn transaction_aware_cache_decorator_tests__evict_if_present_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    target.put("a", val(1_i32)).unwrap();
    assert!(d.evict_if_present("a"));
    assert!(target.get("a").is_none());
}

#[test]
fn transaction_aware_cache_decorator_tests__clear_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    target.put("a", val(1_i32)).unwrap();
    d.clear();
    assert!(target.get("a").is_none());
}

#[test]
fn transaction_aware_cache_decorator_tests__invalidate_non_transactional() {
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("t"));
    let d = TransactionAwareCacheDecorator::new(target.clone());
    target.put("a", val(1_i32)).unwrap();
    assert!(d.invalidate());
    assert!(target.get("a").is_none());
}

// ---- AbstractTransactionSupportingCacheManagerTests (outside a transaction)

#[test]
fn abstract_transaction_supporting_cache_manager_tests__get_on_existing_cache() {
    let m = MokaCacheManager::with_names(&["existing"]);
    m.set_transaction_aware(true);
    assert_eq!(m.get_cache("existing").unwrap().get_name(), "existing");
}

#[test]
fn abstract_transaction_supporting_cache_manager_tests__get_on_new_cache() {
    let m = MokaCacheManager::new();
    m.set_transaction_aware(true);
    assert_eq!(m.get_cache("fresh").unwrap().get_name(), "fresh");
}

#[test]
fn abstract_transaction_supporting_cache_manager_tests__get_on_unknown_cache() {
    let m = MokaCacheManager::with_names(&["a"]);
    m.set_transaction_aware(true);
    assert!(m.get_cache("unknown").is_none());
}
