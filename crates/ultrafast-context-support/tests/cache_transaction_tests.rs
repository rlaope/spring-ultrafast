#![allow(non_snake_case)]
//! `#[cacheable]` composed with `#[transactional]` on the same method (spec T16), and
//! transaction-aware caches (Spring: `TransactionAwareCacheDecoratorTests` transactional cases,
//! `AbstractTransactionSupportingCacheManagerTests#getTransactionalOn*`).

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context_support::{
    Cache, CacheManager, MokaCache, MokaCacheManager, NullValue, cacheable, get_as,
    with_cache_manager,
};
use ultrafast_tx::{
    BoxFuture, ManagerFlags, ManagerSettings, SharedTransactionManager, TransactionDefinition,
    TransactionError, TransactionManagerSpi, TransactionObject, TransactionStatus, TxObject,
    transactional, with_transaction_manager,
};

struct Plain;
impl TransactionObject for Plain {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Default)]
struct CountingManager {
    settings: ManagerSettings,
    begins: AtomicUsize,
    commits: AtomicUsize,
    rollbacks: AtomicUsize,
}

impl CountingManager {
    fn new() -> Self {
        CountingManager {
            settings: ManagerSettings::with_flags(ManagerFlags::default()),
            ..Default::default()
        }
    }
    fn counts(&self) -> (usize, usize, usize) {
        (
            self.begins.load(Ordering::SeqCst),
            self.commits.load(Ordering::SeqCst),
            self.rollbacks.load(Ordering::SeqCst),
        )
    }
}

impl TransactionManagerSpi for CountingManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        Ok(Arc::new(Plain))
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a TxObject,
        _def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.begins.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            self.rollbacks.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

#[derive(Debug)]
#[allow(dead_code)]
enum AppError {
    Failed,
    Tx(TransactionError),
}
impl From<TransactionError> for AppError {
    fn from(e: TransactionError) -> Self {
        AppError::Tx(e)
    }
}

#[derive(Default)]
struct Svc {
    calls: AtomicUsize,
}

impl Svc {
    // Each macro rewrites the body in place, so the attribute listed LAST is outermost:
    // here the transaction wraps the cache lookup.
    #[cacheable("c", key = "#id")]
    #[transactional]
    async fn tx_outside_cache(&self, id: i32) -> i32 {
        self.calls.fetch_add(1, Ordering::SeqCst);
        id + 1
    }

    // Cache outermost: a hit never opens a transaction.
    #[transactional]
    #[cacheable("c", key = "#id")]
    async fn cache_outside_tx(&self, id: i32) -> i32 {
        self.calls.fetch_add(1, Ordering::SeqCst);
        id + 1
    }

    // Writes a cache entry inside the transaction and reports whether the target already
    // holds it while the transaction is still open.
    #[transactional]
    async fn put_inside_tx(&self, cache: Arc<dyn Cache>, target: Arc<dyn Cache>) -> bool {
        cache.put("k", Arc::new(7_i32)).unwrap();
        target.get("k").is_some()
    }

    #[transactional]
    async fn put_then_fail(&self, cache: Arc<dyn Cache>) -> Result<(), AppError> {
        cache.put("k", Arc::new(7_i32)).unwrap();
        Err(AppError::Failed)
    }
}

fn tm() -> (Arc<CountingManager>, SharedTransactionManager) {
    let t = Arc::new(CountingManager::new());
    let s: SharedTransactionManager = t.clone();
    (t, s)
}

fn cm() -> Arc<dyn CacheManager> {
    Arc::new(MokaCacheManager::new())
}

#[tokio::test]
async fn cache_and_transaction_tests__cache_listed_last_is_outermost_and_a_hit_skips_the_transaction()
 {
    let (t, shared) = tm();
    let s = Svc::default();
    with_transaction_manager(
        shared,
        with_cache_manager(cm(), async {
            assert_eq!(s.cache_outside_tx(1).await, 2);
            assert_eq!(s.cache_outside_tx(1).await, 2);
        }),
    )
    .await;
    assert_eq!(s.calls.load(Ordering::SeqCst), 1);
    assert_eq!(t.counts(), (1, 1, 0));
}

#[tokio::test]
async fn cache_and_transaction_tests__transactional_listed_last_is_outermost_and_opens_a_transaction_per_call()
 {
    let (t, shared) = tm();
    let s = Svc::default();
    with_transaction_manager(
        shared,
        with_cache_manager(cm(), async {
            assert_eq!(s.tx_outside_cache(1).await, 2);
            assert_eq!(s.tx_outside_cache(1).await, 2);
        }),
    )
    .await;
    assert_eq!(s.calls.load(Ordering::SeqCst), 1);
    assert_eq!(t.counts(), (2, 2, 0));
}

#[tokio::test]
async fn cache_and_transaction_tests__transactional_cache_put_waits_for_commit() {
    let (_t, shared) = tm();
    let s = Svc::default();
    let m = MokaCacheManager::new();
    m.set_transaction_aware(true);
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("tx"));
    m.register_custom_cache("tx", target.clone());
    let cache = m.get_cache("tx").unwrap();
    let visible_inside =
        with_transaction_manager(shared, s.put_inside_tx(cache, target.clone())).await;
    assert!(
        !visible_inside,
        "the put must not reach the target before commit"
    );
    assert_eq!(get_as::<i32>(target.as_ref(), "k"), Some(7));
}

#[tokio::test]
async fn cache_and_transaction_tests__transactional_cache_put_is_dropped_on_rollback() {
    let (t, shared) = tm();
    let s = Svc::default();
    let m = MokaCacheManager::new();
    m.set_transaction_aware(true);
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("tx"));
    m.register_custom_cache("tx", target.clone());
    let cache = m.get_cache("tx").unwrap();
    let r = with_transaction_manager(shared, s.put_then_fail(cache)).await;
    assert!(r.is_err());
    assert_eq!(t.counts().2, 1);
    assert!(target.get("k").is_none());
}

#[tokio::test]
async fn cache_and_transaction_tests__non_transactional_context_writes_through() {
    let m = MokaCacheManager::new();
    m.set_transaction_aware(true);
    let target: Arc<dyn Cache> = Arc::new(MokaCache::new("tx"));
    m.register_custom_cache("tx", target.clone());
    m.get_cache("tx")
        .unwrap()
        .put("k", NullValue::value())
        .unwrap();
    assert!(target.get("k").is_some());
}
