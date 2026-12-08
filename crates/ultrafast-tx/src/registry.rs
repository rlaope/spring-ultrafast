//! Finding the transaction manager for `#[transactional]` (Spring:
//! `TransactionAspectSupport#determineTransactionManager`).
//!
//! Lookup order:
//! 1. a task-scoped override set with [`with_transaction_manager`] (programmatic use, tests);
//! 2. the task-scoped application context set by [`with_transaction_context`], if present;
//!    its bean factory resolves explicit names and type-based defaults without global fallback;
//! 3. managers registered by the application context: every bean that exposes
//!    `dyn PlatformTransactionManager` (`provides(dyn PlatformTransactionManager)`) is
//!    registered under its bean name when it is created ([`TransactionManagerPostProcessor`],
//!    installed by an initializer that does nothing in apps without such beans);
//! 4. managers registered by hand with [`register_transaction_manager`].
//!
//! In the global registry, a qualifier (`#[transactional(transaction_manager = "name")]`)
//! must match the name. Without one, a single registered manager wins; with several, the
//! single one named `transactionManager` (Spring's default bean name) wins. Otherwise
//! lookup fails with `NoUniqueBeanDefinitionException` rather than guessing.

use std::future::Future;
use std::sync::{Arc, Mutex, Weak};

use ultrafast_context::beans::{BeanPostProcessor, Instance};
use ultrafast_context::core::TypeKey;
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, BeansError, ContextError,
    InitializerRegistration,
};

use crate::error::TransactionError;
use crate::manager::PlatformTransactionManager;

/// Shared transaction manager handle.
pub type SharedTransactionManager = Arc<dyn PlatformTransactionManager>;

tokio::task_local! {
    static OVERRIDE: SharedTransactionManager;
    static CONTEXT: ApplicationContext;
}

struct Entry {
    name: String,
    tm: Weak<dyn PlatformTransactionManager>,
}

static REGISTRY: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// Runs `f` with `tm` as the transaction manager for every `#[transactional]` call made by
/// this task (Spring: `TransactionInterceptor#setTransactionManager` /
/// `AnnotationTransactionAspect.aspectOf().setTransactionManager`).
pub async fn with_transaction_manager<F: Future>(tm: SharedTransactionManager, f: F) -> F::Output {
    OVERRIDE.scope(tm, f).await
}

/// Resolves `#[transactional]` calls in `f` against `context` (Spring:
/// `TransactionAspectSupport` bean-factory lookup). An explicit [`with_transaction_manager`]
/// override still wins. Missing or ambiguous local beans are errors, not global lookups.
/// Like the override, this scope applies to the current task, not to newly spawned tasks.
pub async fn with_transaction_context<F: Future>(context: &ApplicationContext, f: F) -> F::Output {
    CONTEXT.scope(context.clone(), f).await
}

/// Registers `tm` under `name`. The registry holds a weak reference: the entry disappears
/// when the manager (e.g. its application context) is dropped.
pub fn register_transaction_manager(name: impl Into<String>, tm: &SharedTransactionManager) {
    let name = name.into();
    let mut r = REGISTRY.lock().unwrap_or_else(|p| p.into_inner());
    r.retain(|e| e.tm.strong_count() > 0 && !(e.name == name && same(&e.tm, tm)));
    r.push(Entry {
        name,
        tm: Arc::downgrade(tm),
    });
}

fn same(w: &Weak<dyn PlatformTransactionManager>, a: &SharedTransactionManager) -> bool {
    std::ptr::addr_eq(w.as_ptr(), Arc::as_ptr(a))
}

/// Spring: `TransactionAspectSupport#determineTransactionManager`.
pub fn determine_transaction_manager(
    qualifier: Option<&str>,
) -> Result<SharedTransactionManager, TransactionError> {
    if let Ok(tm) = OVERRIDE.try_with(Arc::clone) {
        return Ok(tm);
    }
    if let Ok(result) = CONTEXT.try_with(|ctx| match qualifier {
        Some(name) => ctx.get_bean_named::<dyn PlatformTransactionManager>(name),
        None => ctx.get_bean::<dyn PlatformTransactionManager>(),
    }) {
        return result.map_err(|error| TransactionError::NoTransactionManager(error.to_string()));
    }
    let r = REGISTRY.lock().unwrap_or_else(|p| p.into_inner());
    let live: Vec<(&str, SharedTransactionManager)> = r
        .iter()
        .filter_map(|e| e.tm.upgrade().map(|t| (e.name.as_str(), t)))
        .collect();
    let candidates: Vec<&(&str, SharedTransactionManager)> = match qualifier {
        Some(q) => live.iter().filter(|(n, _)| *n == q).collect(),
        None => live.iter().collect(),
    };
    let pick = match candidates.as_slice() {
        [one] => Some(*one),
        [] => None,
        many => {
            let named: Vec<_> = many
                .iter()
                .filter(|(n, _)| *n == "transactionManager")
                .collect();
            match named.as_slice() {
                [one] if qualifier.is_none() => Some(**one),
                _ => {
                    let names: Vec<&str> = many.iter().map(|(n, _)| *n).collect();
                    return Err(TransactionError::NoTransactionManager(format!(
                        "NoUniqueBeanDefinitionException: No qualifying bean of type \
                         'PlatformTransactionManager' available: expected single matching bean \
                         but found {}: {} (use #[transactional(transaction_manager = \"..\")] or \
                         with_transaction_manager)",
                        names.len(),
                        names.join(",")
                    )));
                }
            }
        }
    };
    match pick {
        Some((_, tm)) => Ok(tm.clone()),
        None => Err(TransactionError::NoTransactionManager(match qualifier {
            Some(q) => format!(
                "NoSuchBeanDefinitionException: No qualifying bean of type \
                 'PlatformTransactionManager' available: no bean named '{q}'"
            ),
            None => "NoSuchBeanDefinitionException: No qualifying bean of type \
                     'PlatformTransactionManager' available (register a bean that provides \
                     dyn PlatformTransactionManager, or use with_transaction_manager)"
                .into(),
        })),
    }
}

/// Registers every created bean that exposes `dyn PlatformTransactionManager`.
///
/// Spring: the `TransactionInterceptor`'s bean-factory lookup of `TransactionManager` beans.
pub struct TransactionManagerPostProcessor;

impl BeanPostProcessor for TransactionManagerPostProcessor {
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        name: &str,
        def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        let key = TypeKey::of::<dyn PlatformTransactionManager>();
        let found = if def.bean_type == key {
            Some(bean.clone())
        } else {
            def.view(key).map(|v| (v.cast)(&bean))
        };
        if let Some(inst) = found
            && let Some(tm) =
                ultrafast_context::beans::downcast::<dyn PlatformTransactionManager>(&inst)
        {
            register_transaction_manager(name, &tm);
        }
        Ok(bean)
    }
}

fn install(builder: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
    let b = std::mem::take(builder);
    *builder = b.bean_post_processor(Arc::new(TransactionManagerPostProcessor));
    Ok(())
}

inventory::submit!(InitializerRegistration {
    order: 0,
    name: "ultrafast-tx: transaction manager lookup",
    init: install,
});
