use std::collections::VecDeque;
use std::future::Future;
use std::num::NonZeroUsize;
use std::sync::Arc;

use tokio::sync::Mutex;
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, BeansError,
};

/// Per-context, explicit singleton test doubles. Spring: `@TestBean` / `@MockitoBean`.
/// Use a fresh context for stateful doubles; no global registrations or automatic resets.
#[derive(Default)]
#[must_use]
pub struct BeanOverrides(Vec<(BeanDefinition, bool)>);

impl BeanOverrides {
    /// Spring: a test's empty bean-override registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: replace an existing, named singleton (`enforceOverride = true`).
    pub fn replace<T: ?Sized + Send + Sync + 'static>(
        mut self,
        name: impl Into<String>,
        bean: Arc<T>,
    ) -> Self {
        self.0.push((
            BeanDefinition::builder(name)
                .supplier(move || Arc::clone(&bean))
                .build(),
            true,
        ));
        self
    }

    /// Spring: replace or create a named singleton; use a definition to expose additional trait views.
    pub fn replace_or_create(mut self, definition: BeanDefinition) -> Self {
        self.0.push((definition, false));
        self
    }

    /// Spring: apply overrides before dependency validation and before application beans start.
    pub fn apply(self, builder: ApplicationContextBuilder) -> ApplicationContextBuilder {
        builder.customize(move |bf| {
            let mut seen = std::collections::HashSet::new();
            for (mut new, required) in self.0 {
                new.name = bf.canonical_name(&new.name);
                if !seen.insert(new.name.clone()) {
                    return Err(BeansError::IllegalState(format!(
                        "duplicate test bean override for '{}'",
                        new.name
                    )));
                }
                if !new.is_singleton() {
                    return Err(BeansError::IllegalState(format!(
                        "test bean '{}' must be singleton",
                        new.name
                    )));
                }
                if bf.contains_bean_definition(&new.name) {
                    let old = bf.get_bean_definition(&new.name)?;
                    if !old.is_singleton() {
                        return Err(BeansError::IllegalState(format!(
                            "test bean '{}' cannot replace a non-singleton",
                            new.name
                        )));
                    }
                    if old.views.iter().any(|v| new.view(v.key).is_none()) {
                        return Err(BeansError::IllegalState(format!(
                            "test bean '{}' must preserve the original type views",
                            new.name
                        )));
                    }
                    new.primary |= old.primary;
                    new.priority = new.priority.or(old.priority);
                    new.fallback = old.fallback;
                    new.default_candidate = old.default_candidate;
                    new.autowire_candidate = old.autowire_candidate;
                    for q in &old.qualifiers {
                        if !new.qualifiers.contains(q) {
                            new.qualifiers.push(q.clone());
                        }
                    }
                    // Existing aliases remain registered. Do not retain callbacks or dependencies
                    // belonging to the original object.
                    let allow = bf.is_allow_bean_definition_overriding();
                    bf.set_allow_bean_definition_overriding(true);
                    let result = bf.register_bean_definition(new);
                    bf.set_allow_bean_definition_overriding(allow);
                    result?;
                } else {
                    if required || bf.contains_bean(&new.name) {
                        return Err(BeansError::no_such_name(&new.name));
                    }
                    bf.register_bean_definition(new)?;
                }
            }
            Ok(())
        })
    }
}

/// Bounded LRU of started application contexts. Spring: `DefaultContextCache`.
/// Use one shared instance across a test suite and give distinct keys to distinct configurations.
/// Cache hits return the same application context. Eviction/invalidation closes contexts, even
/// if a caller still holds an `Arc`; do not remove contexts that active tests still need.
pub struct ContextCache {
    capacity: NonZeroUsize,
    entries: Mutex<VecDeque<(String, Arc<ApplicationContext>)>>,
}

impl Default for ContextCache {
    fn default() -> Self {
        Self::new(NonZeroUsize::new(32).unwrap_or(NonZeroUsize::MIN))
    }
}

impl ContextCache {
    /// Spring: `DefaultContextCache(maxSize)`.
    pub const fn new(capacity: NonZeroUsize) -> Self {
        Self {
            capacity,
            entries: Mutex::const_new(VecDeque::new()),
        }
    }

    /// Spring: `CacheAwareContextLoaderDelegate.loadContext`.
    /// The key must identify the complete configuration (profiles, properties, overrides, etc.).
    /// Initializers are serialized; loaders must not reenter this cache. Failed loads are retried
    /// on the next call. Contexts with stateful per-test bean replacements should bypass the cache.
    pub async fn get_or_load<E, F>(
        &self,
        key: &str,
        load: impl FnOnce() -> F,
    ) -> Result<Arc<ApplicationContext>, E>
    where
        F: Future<Output = Result<ApplicationContext, E>>,
    {
        let mut entries = self.entries.lock().await;
        if let Some(index) = entries.iter().position(|(k, c)| k == key && !c.is_closed()) {
            let ctx = Arc::clone(&entries[index].1);
            entries.make_contiguous()[index..].rotate_left(1);
            return Ok(ctx);
        }
        entries.retain(|(k, _)| k != key);
        let ctx = Arc::new(load().await?);
        entries.push_back((key.to_owned(), Arc::clone(&ctx)));
        let evicted = if entries.len() > self.capacity.get() {
            entries.pop_front()
        } else {
            None
        };
        drop(entries);
        if let Some((_, old)) = evicted {
            old.close_async().await;
        }
        Ok(ctx)
    }

    /// Spring: remove and close one context (`@DirtiesContext`).
    pub async fn invalidate(&self, key: &str) -> bool {
        let removed = {
            let mut entries = self.entries.lock().await;
            entries
                .iter()
                .position(|(k, _)| k == key)
                .and_then(|i| entries.remove(i))
        };
        if let Some((_, ctx)) = removed {
            ctx.close_async().await;
            true
        } else {
            false
        }
    }

    /// Spring: clear the context cache and close its contexts; await before shutting down the runtime.
    pub async fn clear(&self) {
        let entries = std::mem::take(&mut *self.entries.lock().await);
        for (_, ctx) in entries {
            ctx.close_async().await;
        }
    }
}
