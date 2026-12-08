//! Finding the bean a woven method should use (cache manager, async executor).
//!
//! Same scheme as `ultrafast-tx`'s transaction manager lookup: beans that expose the trait
//! are registered under their bean name when the context creates them (weakly, so a dropped
//! context disappears from the registry); a qualifier picks by name; without one the single
//! entry wins, or with several the one named like Spring's default bean name.

use std::sync::{Arc, Mutex, Weak};

/// Weakly held named beans of one trait object type.
pub(crate) struct NamedRegistry<T: ?Sized> {
    entries: Mutex<Vec<(String, Weak<T>)>>,
}

impl<T: ?Sized> NamedRegistry<T> {
    pub(crate) const fn new() -> Self {
        NamedRegistry {
            entries: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn register(&self, name: &str, bean: &Arc<T>) {
        let mut v = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        v.retain(|(n, w)| {
            w.strong_count() > 0 && !(n == name && std::ptr::addr_eq(w.as_ptr(), Arc::as_ptr(bean)))
        });
        v.push((name.to_string(), Arc::downgrade(bean)));
    }

    /// `Err` carries a Spring-style message.
    pub(crate) fn determine(
        &self,
        qualifier: Option<&str>,
        default_name: &str,
        what: &str,
    ) -> Result<Arc<T>, String> {
        let v = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let live: Vec<(&str, Arc<T>)> = v
            .iter()
            .filter_map(|(n, w)| w.upgrade().map(|a| (n.as_str(), a)))
            .collect();
        let cands: Vec<&(&str, Arc<T>)> = match qualifier {
            Some(q) => live.iter().filter(|(n, _)| *n == q).collect(),
            None => live.iter().collect(),
        };
        match cands.as_slice() {
            [one] => Ok(one.1.clone()),
            [] => Err(match qualifier {
                Some(q) => format!(
                    "NoSuchBeanDefinitionException: No qualifying bean of type '{what}' available: no bean named '{q}'"
                ),
                None => format!(
                    "NoSuchBeanDefinitionException: No qualifying bean of type '{what}' available"
                ),
            }),
            many => {
                let named: Vec<_> = many.iter().filter(|(n, _)| *n == default_name).collect();
                match named.as_slice() {
                    [one] if qualifier.is_none() => Ok(one.1.clone()),
                    _ => Err(format!(
                        "NoUniqueBeanDefinitionException: No qualifying bean of type '{what}' available: expected single matching bean but found {}: {}",
                        many.len(),
                        many.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(",")
                    )),
                }
            }
        }
    }
}
