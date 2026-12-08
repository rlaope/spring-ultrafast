use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context::{ApplicationContext, BeanDefinition};
use ultrafast_test::{BeanOverrides, ContextCache};

#[derive(Debug, PartialEq)]
struct Message(&'static str);

struct Consumer(Arc<Message>);

fn config() -> ultrafast_context::ApplicationContextBuilder {
    ApplicationContext::builder()
        .register_bean("message", || Arc::new(Message("production")))
        .register_definition(
            BeanDefinition::builder::<Consumer>("consumer")
                .factory(|bf| Ok(Arc::new(Consumer(bf.get_bean()?))))
                .build(),
        )
}

#[tokio::test]
async fn per_test_override_reaches_existing_consumers_without_mutating_shared_context() {
    let cache = ContextCache::new(NonZeroUsize::MIN);
    let normal = cache
        .get_or_load("normal", || config().refresh_async())
        .await
        .unwrap();
    let fake = BeanOverrides::new()
        .replace("message", Arc::new(Message("fake")))
        .apply(config())
        .refresh_async()
        .await
        .unwrap();
    assert_eq!(*fake.get_bean::<Consumer>().unwrap().0, Message("fake"));
    assert_eq!(
        *normal.get_bean::<Consumer>().unwrap().0,
        Message("production")
    );
    cache.clear().await;
    fake.close_async().await;
}

#[tokio::test]
async fn named_replacement_keeps_the_original_priority_for_type_lookup() {
    let builder = config().register_definition(
        BeanDefinition::builder::<Message>("prioritized")
            .supplier(|| Arc::new(Message("original")))
            .priority(1)
            .build(),
    );
    let ctx = BeanOverrides::new()
        .replace("prioritized", Arc::new(Message("replacement")))
        .apply(builder)
        .refresh_async()
        .await
        .unwrap();
    assert_eq!(
        *ctx.get_bean::<Consumer>().unwrap().0,
        Message("replacement")
    );
    assert_eq!(*ctx.get_bean::<Message>().unwrap(), Message("replacement"));
    ctx.close_async().await;
}

#[tokio::test]
async fn concurrent_loads_share_a_context_and_invalidation_closes_it() {
    let cache = ContextCache::new(NonZeroUsize::MIN);
    let loads = AtomicUsize::new(0);
    let load = || async {
        loads.fetch_add(1, Ordering::SeqCst);
        config().refresh_async().await
    };
    let (first, second) = tokio::join!(
        cache.get_or_load("shared", load),
        cache.get_or_load("shared", load)
    );
    let first = first.unwrap();
    assert!(Arc::ptr_eq(&first, &second.unwrap()));
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    assert!(cache.invalidate("shared").await);
    assert!(first.is_closed());
    let next = cache.get_or_load("shared", load).await.unwrap();
    assert!(!Arc::ptr_eq(&first, &next));
    assert_eq!(loads.load(Ordering::SeqCst), 2);
    cache.clear().await;
}
