//! spring-ultrafast replacement for Spring Framework's `spring-context-support` (plus the
//! caching, scheduling and `@Async` parts of `spring-context`): caching with a moka backend,
//! cron/fixed-rate scheduling, `#[async_method]` and mail.
//!
//! * **Caching**: [`cacheable`], [`cache_put`], [`cache_evict`] rewrite the method body at
//!   compile time (like `#[transactional]`), so they compose with it and self-invocation is
//!   cached. A [`CacheManager`] bean (e.g. [`MokaCacheManager`] exposed with
//!   `provides::<dyn CacheManager>`) is found by the same weak registry scheme as the
//!   transaction manager.
//! * **Scheduling**: put [`scheduling`] on an `impl` block and [`scheduled`] on its `&self`
//!   methods. The scheduler is a lifecycle bean registered by an initializer; it is removed
//!   again when no bean has scheduled methods.
//! * **Async**: [`async_method`] returns an [`AsyncHandle`].
//! * **Mail**: [`SimpleMailMessage`], [`MailSender`], [`SmtpMailSender`].

mod async_exec;
mod cache;
mod caching;
mod mail;
mod registry;
mod scheduling;

pub use async_exec::{
    AsyncError, AsyncExecutor, AsyncExecutorPostProcessor, AsyncHandle, AsyncTask, BoundedExecutor,
    TokioExecutor, register_async_executor, with_async_executor,
};
pub use cache::{
    Cache, CacheError, CacheKey, CacheManager, CacheResolver, CacheSpec, CacheValue, MokaCache,
    MokaCacheManager, NamedCacheResolver, NullValue, SimpleCacheManager, SimpleCacheResolver,
    TransactionAwareCacheDecorator, TransactionAwareCacheManagerProxy, get_as,
};
pub use caching::{CacheManagerPostProcessor, register_cache_manager, with_cache_manager};
pub use mail::{
    InternetAddressEditor, MailError, MailFuture, MailSender, RecordingMailSender,
    SimpleMailMessage, SmtpMailSender,
};
pub use scheduling::{
    BoxFuture, CronExpression, CronTrigger, SCHEDULER_BEAN_NAME, ScheduledRegistration,
    ScheduledSpec, Scheduler, SchedulingClock, SchedulingError, TaskBody, TaskOutcome, Trigger,
    spawn_task,
};
pub use ultrafast_context_support_macros::{
    async_method, cache_evict, cache_put, cacheable, scheduled, scheduling,
};

/// Items used by the macro expansions. Not public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::async_exec::submit;
    pub use crate::caching::{
        KeyContext, KeyTier1, KeyTier2, SpelProbe, SpelTier1, SpelTier2, SpelTier3, SpelTier4,
        Vars, default_key, evict, lookup, resolve_caches, store,
    };
    pub use crate::scheduling::{BoxFuture, ScheduledRegistration, ScheduledSpec, TaskOutcome};
    pub use inventory;
    pub use std::sync::Arc;
    pub use ultrafast_context::beans::Instance;
    pub use ultrafast_context::core::TypeKey;

    /// Reads the bean of type `T` from an instance.
    pub fn downcast<T: Send + Sync + 'static>(inst: &Instance) -> Option<Arc<T>> {
        ultrafast_context::beans::downcast::<T>(inst)
    }
}

fn install(
    b: &mut ultrafast_context::ApplicationContextBuilder,
) -> Result<(), ultrafast_context::ContextError> {
    caching::install(b)?;
    let taken = std::mem::take(b);
    *b = taken.bean_post_processor(std::sync::Arc::new(AsyncExecutorPostProcessor));
    scheduling::install(b)
}

inventory::submit!(ultrafast_context::InitializerRegistration {
    order: 100,
    name: "ultrafast-context-support",
    init: install,
});
