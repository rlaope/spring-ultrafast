#![allow(non_snake_case)]
//! `#[async_method]` (Spring: `AsyncExecutionTests`, `AsyncAnnotationBeanPostProcessorTests`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ultrafast_context_support::{
    AsyncExecutor, AsyncTask, BoundedExecutor, async_method, with_async_executor,
};

struct Service {
    runs: AtomicUsize,
}

impl Service {
    #[async_method]
    async fn double(self: Arc<Self>, n: i32) -> i32 {
        self.runs.fetch_add(1, Ordering::SeqCst);
        n * 2
    }

    #[async_method]
    async fn boom(self: Arc<Self>) -> i32 {
        let n = self.runs.load(Ordering::SeqCst);
        assert!(n > 100, "async failure");
        n as i32
    }
}

#[async_method]
async fn free_fn(a: String) -> usize {
    a.len()
}

struct CountingExecutor(AtomicUsize);

impl AsyncExecutor for CountingExecutor {
    fn execute(&self, task: AsyncTask) {
        self.0.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(task);
    }
}

#[tokio::test]
async fn async_execution_tests__async_method_returns_a_future_with_the_result() {
    let s = Arc::new(Service {
        runs: AtomicUsize::new(0),
    });
    let h = s.clone().double(21);
    assert_eq!(h.await.unwrap(), 42);
    assert_eq!(s.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn async_execution_tests__async_free_function() {
    assert_eq!(free_fn("four".into()).await.unwrap(), 4);
}

#[tokio::test]
async fn async_execution_tests__the_call_returns_before_the_body_finishes() {
    struct Slow;
    impl Slow {
        #[async_method]
        async fn slow(self: Arc<Self>) -> &'static str {
            tokio::time::sleep(Duration::from_millis(50)).await;
            "done"
        }
    }
    let t = std::time::Instant::now();
    let h = Arc::new(Slow).slow();
    assert!(t.elapsed() < Duration::from_millis(40));
    assert_eq!(h.await.unwrap(), "done");
}

#[tokio::test]
async fn async_execution_tests__configured_executor_runs_the_task() {
    let ex = Arc::new(CountingExecutor(AtomicUsize::new(0)));
    let dynex: Arc<dyn AsyncExecutor> = ex.clone();
    let s = Arc::new(Service {
        runs: AtomicUsize::new(0),
    });
    let r = with_async_executor(dynex, async { s.clone().double(5).await.unwrap() }).await;
    assert_eq!(r, 10);
    assert_eq!(ex.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn async_execution_tests__panicking_body_surfaces_as_an_error_on_the_handle() {
    let s = Arc::new(Service {
        runs: AtomicUsize::new(0),
    });
    assert!(s.boom().await.is_err());
}

#[tokio::test]
async fn async_execution_tests__bounded_executor_limits_concurrency() {
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let ex: Arc<dyn AsyncExecutor> = Arc::new(BoundedExecutor::new(2));
    let mut handles = Vec::new();
    for _ in 0..6 {
        let (running, peak) = (running.clone(), peak.clone());
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        ex.execute(Box::pin(async move {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(10)).await;
            running.fetch_sub(1, Ordering::SeqCst);
            let _ = tx.send(());
        }));
        handles.push(rx);
    }
    for h in handles {
        h.await.unwrap();
    }
    assert!(peak.load(Ordering::SeqCst) <= 2);
    assert!(peak.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn async_execution_tests__unknown_qualified_executor_is_an_error() {
    struct Q;
    impl Q {
        #[async_method("nope")]
        async fn q(self: Arc<Self>) -> i32 {
            1
        }
    }
    let r = tokio::spawn(async { Arc::new(Q).q().await }).await;
    assert!(
        r.is_err(),
        "a qualifier naming no executor must fail the call"
    );
}
