//! `#[async_method]` support. Spring: `@Async`, `AsyncAnnotationBeanPostProcessor`,
//! `TaskExecutor`, `Future` return values.
//!
//! No bean is registered on its own: with no executor bean the default executor spawns on
//! the current tokio runtime.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::sync::{Semaphore, oneshot};
use ultrafast_context::beans::{BeanPostProcessor, Instance};
use ultrafast_context::core::TypeKey;
use ultrafast_context::{BeanDefinition, BeansError};

use crate::registry::NamedRegistry;

/// A unit of work for an executor.
pub type AsyncTask = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Spring: `org.springframework.core.task.TaskExecutor` for `@Async`.
pub trait AsyncExecutor: Send + Sync {
    /// Spring: `TaskExecutor#execute`.
    fn execute(&self, task: AsyncTask);
}

/// Spring: `SimpleAsyncTaskExecutor`: every task on the current tokio runtime.
#[derive(Debug, Default, Clone, Copy)]
pub struct TokioExecutor;

impl AsyncExecutor for TokioExecutor {
    fn execute(&self, task: AsyncTask) {
        tokio::spawn(task);
    }
}

/// Spring: `ThreadPoolTaskExecutor` (`corePoolSize` = max concurrent tasks): at most `limit`
/// tasks run at once, the rest wait their turn.
pub struct BoundedExecutor {
    permits: Arc<Semaphore>,
}

impl BoundedExecutor {
    /// At most `limit` concurrent tasks (at least 1).
    pub fn new(limit: usize) -> Self {
        BoundedExecutor {
            permits: Arc::new(Semaphore::new(limit.max(1))),
        }
    }
}

impl AsyncExecutor for BoundedExecutor {
    fn execute(&self, task: AsyncTask) {
        let permits = self.permits.clone();
        tokio::spawn(async move {
            let _permit = permits.acquire_owned().await;
            task.await;
        });
    }
}

/// Failures of an async call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AsyncError {
    /// The task panicked or the executor dropped it (Spring: `ExecutionException`).
    #[error("async task did not complete (panicked or dropped by the executor)")]
    Dropped,
}

/// Spring: the `Future<T>` an `@Async` method returns.
pub struct AsyncHandle<T> {
    rx: oneshot::Receiver<T>,
}

impl<T> Future for AsyncHandle<T> {
    type Output = Result<T, AsyncError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.rx)
            .poll(cx)
            .map(|r| r.map_err(|_| AsyncError::Dropped))
    }
}

static EXECUTORS: NamedRegistry<dyn AsyncExecutor> = NamedRegistry::new();

tokio::task_local! {
    static OVERRIDE: Arc<dyn AsyncExecutor>;
}

/// Runs `f` with `executor` as the executor of every `#[async_method]` call made by this task.
pub async fn with_async_executor<F: Future>(executor: Arc<dyn AsyncExecutor>, f: F) -> F::Output {
    OVERRIDE.scope(executor, f).await
}

/// Registers `executor` under `name` (weakly).
pub fn register_async_executor(name: &str, executor: &Arc<dyn AsyncExecutor>) {
    EXECUTORS.register(name, executor);
}

/// Registers every created bean that exposes `dyn AsyncExecutor`.
pub struct AsyncExecutorPostProcessor;

impl BeanPostProcessor for AsyncExecutorPostProcessor {
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        name: &str,
        def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        let key = TypeKey::of::<dyn AsyncExecutor>();
        let found = if def.bean_type == key {
            Some(bean.clone())
        } else {
            def.view(key).map(|v| (v.cast)(&bean))
        };
        if let Some(inst) = found {
            if let Some(e) = ultrafast_context::beans::downcast::<dyn AsyncExecutor>(&inst) {
                register_async_executor(name, &e);
            }
        }
        Ok(bean)
    }
}

/// Weaving target of `#[async_method]`: runs `fut` on the executor and returns a handle.
pub fn submit<T, F>(qualifier: Option<&str>, fut: F) -> AsyncHandle<T>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let executor: Arc<dyn AsyncExecutor> = match OVERRIDE.try_with(Arc::clone) {
        Ok(e) => e,
        Err(_) => match EXECUTORS.determine(qualifier, "taskExecutor", "AsyncExecutor") {
            Ok(e) => e,
            Err(msg) if qualifier.is_some() => panic!("{msg}"),
            Err(_) => Arc::new(TokioExecutor),
        },
    };
    let (tx, rx) = oneshot::channel();
    executor.execute(Box::pin(async move {
        let _ = tx.send(fut.await);
    }));
    AsyncHandle { rx }
}
