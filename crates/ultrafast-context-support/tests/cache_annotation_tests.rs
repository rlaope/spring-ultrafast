#![allow(non_snake_case)]
//! `#[cacheable]` / `#[cache_put]` / `#[cache_evict]` weaving (Spring: the `CacheInterceptor`
//! tests in `spring-context`), including composition with `#[transactional]`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context_support::{
    CacheManager, MokaCacheManager, cache_evict, cache_put, cacheable, get_as, with_cache_manager,
};

#[derive(Default)]
struct Books {
    calls: AtomicUsize,
}

impl Books {
    #[cacheable("books", key = "#isbn")]
    async fn find(&self, isbn: &str) -> String {
        self.calls.fetch_add(1, Ordering::SeqCst);
        format!("book-{isbn}")
    }

    #[cacheable("books", key = "#isbn", condition = "#isbn != 'skip'")]
    async fn find_conditional(&self, isbn: &str) -> String {
        self.calls.fetch_add(1, Ordering::SeqCst);
        format!("c-{isbn}")
    }

    #[cacheable("books", key = "#isbn", unless = "#result == 'bad'")]
    async fn find_unless(&self, isbn: &str) -> String {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if isbn == "x" {
            "bad".into()
        } else {
            format!("u-{isbn}")
        }
    }

    #[cacheable("books")]
    async fn default_key(&self, a: i32, b: i32) -> i32 {
        self.calls.fetch_add(1, Ordering::SeqCst);
        a + b
    }

    #[cacheable("books", key = "#id")]
    async fn fallible(&self, id: i32) -> Result<i32, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if id < 0 {
            Err("negative".into())
        } else {
            Ok(id * 2)
        }
    }

    #[cache_put("books", key = "#isbn")]
    async fn refresh(&self, isbn: &str) -> String {
        self.calls.fetch_add(1, Ordering::SeqCst);
        format!("fresh-{isbn}")
    }

    #[cache_evict("books", key = "#isbn")]
    async fn remove(&self, isbn: &str) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let _ = isbn;
    }

    #[cache_evict("books", all_entries)]
    async fn remove_all(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }

    #[cache_evict("books", key = "#isbn", before_invocation)]
    async fn remove_then_fail(&self, isbn: &str) -> Result<(), String> {
        let _ = isbn;
        Err("failed".into())
    }

    #[cache_evict("books", key = "#isbn")]
    async fn remove_fail_after(&self, isbn: &str) -> Result<(), String> {
        let _ = isbn;
        Err("failed".into())
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn manager() -> (Arc<MokaCacheManager>, Arc<dyn CacheManager>) {
    let m = Arc::new(MokaCacheManager::new());
    (m.clone(), m)
}

#[tokio::test]
async fn cacheable_tests__second_call_hits_the_cache() {
    let (m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        assert_eq!(b.find("1").await, "book-1");
        assert_eq!(b.find("1").await, "book-1");
        assert_eq!(b.find("2").await, "book-2");
    })
    .await;
    assert_eq!(b.calls(), 2);
    assert_eq!(
        get_as::<String>(m.get_cache("books").unwrap().as_ref(), "1").unwrap(),
        "book-1"
    );
}

#[tokio::test]
async fn cacheable_tests__condition_false_bypasses_the_cache() {
    let (m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find_conditional("skip").await;
        b.find_conditional("skip").await;
    })
    .await;
    assert_eq!(b.calls(), 2);
    assert!(m.get_cache("books").unwrap().get("skip").is_none());
}

#[tokio::test]
async fn cacheable_tests__unless_vetoes_caching_of_the_result() {
    let (_m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find_unless("x").await;
        b.find_unless("x").await;
        b.find_unless("y").await;
        b.find_unless("y").await;
    })
    .await;
    assert_eq!(b.calls(), 3);
}

#[tokio::test]
async fn cacheable_tests__default_key_uses_all_parameters() {
    let (_m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        assert_eq!(b.default_key(1, 2).await, 3);
        assert_eq!(b.default_key(1, 2).await, 3);
        assert_eq!(b.default_key(2, 1).await, 3);
    })
    .await;
    assert_eq!(b.calls(), 2);
}

#[tokio::test]
async fn cacheable_tests__only_the_ok_value_of_a_result_is_cached() {
    let (_m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        assert!(b.fallible(-1).await.is_err());
        assert!(b.fallible(-1).await.is_err());
        assert_eq!(b.fallible(4).await, Ok(8));
        assert_eq!(b.fallible(4).await, Ok(8));
    })
    .await;
    assert_eq!(b.calls(), 3);
}

#[tokio::test]
async fn cache_put_tests__always_runs_and_overwrites() {
    let (m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find("1").await;
        b.refresh("1").await;
        assert_eq!(b.find("1").await, "fresh-1");
    })
    .await;
    assert_eq!(b.calls(), 2);
    assert!(m.get_cache("books").is_some());
}

#[tokio::test]
async fn cache_evict_tests__removes_one_entry() {
    let (_m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find("1").await;
        b.find("2").await;
        b.remove("1").await;
        b.find("1").await;
        b.find("2").await;
    })
    .await;
    assert_eq!(b.calls(), 4);
}

#[tokio::test]
async fn cache_evict_tests__all_entries() {
    let (_m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find("1").await;
        b.find("2").await;
        b.remove_all().await;
        b.find("1").await;
        b.find("2").await;
    })
    .await;
    assert_eq!(b.calls(), 5);
}

#[tokio::test]
async fn cache_evict_tests__before_invocation_evicts_even_when_the_method_fails() {
    let (m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find("1").await;
        assert!(b.remove_then_fail("1").await.is_err());
    })
    .await;
    assert!(m.get_cache("books").unwrap().get("1").is_none());
}

#[tokio::test]
async fn cache_evict_tests__after_invocation_keeps_the_entry_when_the_method_fails() {
    let (m, dynm) = manager();
    let b = Books::default();
    with_cache_manager(dynm, async {
        b.find("1").await;
        assert!(b.remove_fail_after("1").await.is_err());
    })
    .await;
    assert!(m.get_cache("books").unwrap().get("1").is_some());
}

#[tokio::test]
async fn cacheable_tests__a_missing_cache_manager_is_reported() {
    let b = Books::default();
    let r = tokio::spawn(async move { b.find("1").await }).await;
    assert!(r.is_err(), "no CacheManager available must fail the call");
}
