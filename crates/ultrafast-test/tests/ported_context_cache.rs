//! Spring: `LruContextCacheTests.PutWithLoadFunctionUnitTests`, v7.0.11.
#![allow(non_snake_case)]

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context::{ApplicationContext, BeanDefinition};
use ultrafast_test::ContextCache;

async fn load(cache: &ContextCache, name: &str) -> Arc<ApplicationContext> {
    cache
        .get_or_load(name, || ApplicationContext::builder().refresh_async())
        .await
        .unwrap()
}

#[tokio::test]
async fn lru_context_cache_tests__put_with_load_function_unit_tests__max_cache_size_one() {
    let cache = ContextCache::new(NonZeroUsize::MIN);
    let foo = load(&cache, "Foo").await;
    assert!(Arc::ptr_eq(&foo, &load(&cache, "Foo").await));
    let bar = load(&cache, "Bar").await;
    assert!(foo.is_closed());
    assert!(Arc::ptr_eq(&bar, &load(&cache, "Bar").await));
    assert!(!Arc::ptr_eq(&foo, &load(&cache, "Foo").await));
    assert!(bar.is_closed());
    cache.clear().await;
}

#[tokio::test]
async fn lru_context_cache_tests__put_with_load_function_unit_tests__max_cache_size_three() {
    let cache = ContextCache::new(NonZeroUsize::new(3).unwrap());
    let foo = load(&cache, "Foo").await;
    assert!(Arc::ptr_eq(&foo, &load(&cache, "Foo").await));
    let bar = load(&cache, "Bar").await;
    let baz = load(&cache, "Baz").await;
    let abc = load(&cache, "Abc").await;
    assert!(foo.is_closed());
    assert!(Arc::ptr_eq(&bar, &load(&cache, "Bar").await));
    assert!(Arc::ptr_eq(&baz, &load(&cache, "Baz").await));
    assert!(Arc::ptr_eq(&abc, &load(&cache, "Abc").await));
    cache.clear().await;
}

#[tokio::test]
async fn lru_context_cache_tests__put_with_load_function_unit_tests__ensure_lru_ordering_is_updated()
 {
    let cache = ContextCache::new(NonZeroUsize::new(3).unwrap());
    let foo = load(&cache, "Foo").await;
    let bar = load(&cache, "Bar").await;
    let baz = load(&cache, "Baz").await;
    for (name, ctx) in [("Foo", &foo), ("Bar", &bar), ("Baz", &baz), ("Bar", &bar)] {
        assert!(Arc::ptr_eq(ctx, &load(&cache, name).await));
    }
    let abc = load(&cache, "Abc").await;
    assert!(foo.is_closed());
    assert!(!bar.is_closed());
    assert!(!baz.is_closed());
    let _fourth = load(&cache, "Extra").await;
    assert!(baz.is_closed());
    assert!(!bar.is_closed() && !abc.is_closed());
    cache.clear().await;
}

#[tokio::test]
async fn lru_context_cache_tests__put_with_load_function_unit_tests__ensure_evicted_contexts_are_closed()
 {
    let cache = ContextCache::new(NonZeroUsize::new(2).unwrap());
    let mut counters = Vec::new();
    for name in ["Foo", "Bar", "Baz", "Abc"] {
        let counter = Arc::new(AtomicUsize::new(0));
        counters.push(counter.clone());
        let definition = BeanDefinition::builder::<()>("closeProbe")
            .supplier(|| Arc::new(()))
            .destroy_fn(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .build();
        cache
            .get_or_load(name, || {
                ApplicationContext::builder()
                    .register_definition(definition)
                    .refresh_async()
            })
            .await
            .unwrap();
    }
    assert_eq!(
        counters
            .iter()
            .map(|c| c.load(Ordering::SeqCst))
            .collect::<Vec<_>>(),
        [1, 1, 0, 0]
    );
    cache.clear().await;
    assert_eq!(
        counters
            .iter()
            .map(|c| c.load(Ordering::SeqCst))
            .collect::<Vec<_>>(),
        [1, 1, 1, 1]
    );
}
