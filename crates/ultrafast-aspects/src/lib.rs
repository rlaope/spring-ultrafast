//! Replaces Spring Framework's `spring-aspects` module.
//!
//! `spring-aspects` ships AspectJ aspects that are woven into annotated code at build time.
//! In spring-ultrafast every attribute macro already weaves at compile time, so this crate
//! is the catalogue of those ready-made aspects:
//!
//! | spring-aspects | here |
//! |---|---|
//! | `AnnotationTransactionAspect` (`@Transactional` in AspectJ mode) | [`transactional`] (re-exported from `ultrafast-tx`) |
//! | `JtaAnnotationTransactionAspect` (`jakarta.transaction.Transactional`) | not applicable: no JTA |
//! | `AnnotationCacheAspect`, `JCacheCacheAspect` | `#[cacheable]` etc. in `ultrafast-context-support` |
//! | `AnnotationAsyncExecutionAspect` (`@Async`) | `#[async_method]` in `ultrafast-context-support` |
//! | `AnnotationBeanConfigurerAspect` (`@Configurable`) | not applicable: beans are constructed by the container |
//!
//! Like AspectJ weaving (and unlike Spring's proxies), the transaction aspect applies to
//! private and `pub(crate)` methods and to self-invocation, and it can be set up without a
//! container: [`AnnotationTransactionAspect::with_transaction_manager`].

pub use ultrafast_tx::transactional;

use std::future::Future;

use ultrafast_tx::SharedTransactionManager;

/// Spring: `org.springframework.transaction.aspectj.AnnotationTransactionAspect`.
///
/// The aspect itself is the `#[transactional]` weaving; this type exposes its configuration
/// entry point (`AnnotationTransactionAspect.aspectOf().setTransactionManager(tm)`).
pub struct AnnotationTransactionAspect;

impl AnnotationTransactionAspect {
    /// Runs `f` with `tm` as the transaction manager of every `#[transactional]` method it
    /// calls (Spring: `aspectOf().setTransactionManager(tm)`, scoped to the task here).
    pub async fn with_transaction_manager<F: Future>(
        tm: SharedTransactionManager,
        f: F,
    ) -> F::Output {
        ultrafast_tx::with_transaction_manager(tm, f).await
    }

    /// Spring: registering the manager globally; the aspect finds it by name (the
    /// registry holds a weak reference, so keep `tm` alive).
    pub fn set_transaction_manager(name: &str, tm: &SharedTransactionManager) {
        ultrafast_tx::register_transaction_manager(name, tm);
    }
}
