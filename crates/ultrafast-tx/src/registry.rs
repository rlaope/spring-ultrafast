//! Finding the transaction manager for `#[transactional]` (Spring:
//! `TransactionAspectSupport#determineTransactionManager`).
//!
//! Lookup order:
//! 1. a task-scoped override set with [`with_transaction_manager`] (programmatic use, tests);
//! 2. managers registered by the application context: every bean that exposes
//!    `dyn PlatformTransactionManager` (`provides(dyn PlatformTransactionManager)`) is
//!    registered under its bean name when it is created ([`TransactionManagerPostProcessor`],
//!    installed by an initializer that does nothing in apps without such beans);
//! 3. managers registered by hand with [`register_transaction_manager`].
//!
//! With a qualifier (`#[transactional(transaction_manager = "name")]`) the name must match.
//! Without one, the single registered manager wins; with several, the single one named
//! `transactionManager` (Spring's default bean name). Anything else is ambiguous and fails
//! with `NoUniqueBeanDefinitionException` rather than guessing (e.g. two live application
//! contexts in one process: scope each with [`with_transaction_manager`]).

use std::future::Future;
use std::sync::{Arc, Mutex, Weak};

use ultrafast_context::beans::{BeanPostProcessor, Instance};
use ultrafast_context::core::TypeKey;
use ultrafast_context::{
    ApplicationContextBuilder, BeanDefinition, BeansError, ContextError, InitializerRegistration,
};

use crate::error::TransactionError;
use crate::manager::PlatformTransactionManager;

/// Shared transaction manager handle.
pub type SharedTransactionManager = Arc<dyn PlatformTransactionManager>;

tokio::task_local! {
    static OVERRIDE: SharedTransactionManager;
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
        if let Some(inst) = found {
            if let Some(tm) =
                ultrafast_context::beans::downcast::<dyn PlatformTransactionManager>(&inst)
            {
                register_transaction_manager(name, &tm);
            }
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
