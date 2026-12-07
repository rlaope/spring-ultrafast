//! Alias registry shared by the bean factory.

use std::collections::HashMap;
use std::sync::Mutex;

/// Resolves placeholders in strings (aliases, names, `@Value` expressions).
///
/// Spring: `org.springframework.util.StringValueResolver`. Returning `None` drops the value.
pub trait StringValueResolver {
    /// Spring: `StringValueResolver#resolveStringValue`.
    fn resolve_string_value(&self, value: &str) -> Option<String>;
}

impl<F: Fn(&str) -> Option<String>> StringValueResolver for F {
    fn resolve_string_value(&self, value: &str) -> Option<String> {
        self(value)
    }
}

/// Spring: `org.springframework.core.AliasRegistry`.
pub trait AliasRegistry {
    /// Spring: `AliasRegistry#registerAlias`. Errors carry Spring's `IllegalStateException` text.
    fn register_alias(&self, name: &str, alias: &str) -> Result<(), String>;
    /// Spring: `AliasRegistry#removeAlias`.
    fn remove_alias(&self, alias: &str) -> Result<(), String>;
    /// Spring: `AliasRegistry#isAlias`.
    fn is_alias(&self, name: &str) -> bool;
    /// Spring: `AliasRegistry#getAliases` (transitive aliases included).
    fn get_aliases(&self, name: &str) -> Vec<String>;
}

#[derive(Default)]
struct Inner {
    map: HashMap<String, String>,
    names: Vec<String>,
}

impl Inner {
    fn remove(&mut self, alias: &str) -> Option<String> {
        self.names.retain(|a| a != alias);
        self.map.remove(alias)
    }

    fn put(&mut self, alias: &str, name: &str) {
        if self
            .map
            .insert(alias.to_string(), name.to_string())
            .is_none()
        {
            self.names.push(alias.to_string());
        }
    }

    fn has_alias(&self, name: &str, alias: &str) -> bool {
        match self.map.get(alias) {
            Some(registered) => registered == name || self.has_alias(name, registered),
            None => false,
        }
    }

    fn check_for_alias_circle(&self, name: &str, alias: &str) -> Result<(), String> {
        if self.has_alias(alias, name) {
            return Err(format!(
                "Cannot register alias '{alias}' for name '{name}': Circular reference - '{name}' is a direct or indirect alias for '{alias}' already"
            ));
        }
        Ok(())
    }

    fn retrieve_aliases(&self, name: &str, out: &mut Vec<String>) {
        for alias in &self.names {
            if self.map.get(alias).is_some_and(|n| n == name) {
                out.push(alias.clone());
                self.retrieve_aliases(alias, out);
            }
        }
    }
}

/// Spring: `org.springframework.core.SimpleAliasRegistry`.
#[derive(Default)]
pub struct SimpleAliasRegistry {
    inner: Mutex<Inner>,
    allow_alias_overriding: bool,
}

impl SimpleAliasRegistry {
    /// New registry that allows alias overriding (Spring's default).
    pub fn new() -> Self {
        SimpleAliasRegistry {
            inner: Mutex::default(),
            allow_alias_overriding: true,
        }
    }

    /// Registry with an explicit alias-overriding policy.
    pub fn with_alias_overriding(allow: bool) -> Self {
        SimpleAliasRegistry {
            inner: Mutex::default(),
            allow_alias_overriding: allow,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Spring: `SimpleAliasRegistry#hasAlias` (transitive).
    pub fn has_alias(&self, name: &str, alias: &str) -> bool {
        self.lock().has_alias(name, alias)
    }

    /// Spring: `SimpleAliasRegistry#checkForAliasCircle`.
    pub fn check_for_alias_circle(&self, name: &str, alias: &str) -> Result<(), String> {
        self.lock().check_for_alias_circle(name, alias)
    }

    /// Spring: `SimpleAliasRegistry#canonicalName`.
    pub fn canonical_name(&self, name: &str) -> String {
        let inner = self.lock();
        let mut current = name.to_string();
        while let Some(next) = inner.map.get(&current) {
            current = next.clone();
        }
        current
    }

    /// Spring: `SimpleAliasRegistry#resolveAliases`: applies the resolver to every alias and
    /// target name, in registration order.
    pub fn resolve_aliases(&self, resolver: &dyn StringValueResolver) -> Result<(), String> {
        let mut inner = self.lock();
        let copy = inner.names.clone();
        for alias in copy {
            let Some(registered) = inner.map.get(&alias).cloned() else {
                continue;
            };
            let resolved_alias = resolver.resolve_string_value(&alias);
            let resolved_name = resolver.resolve_string_value(&registered);
            match (resolved_alias, resolved_name) {
                (Some(ra), Some(rn)) if ra != rn => {
                    if ra != alias {
                        if let Some(existing) = inner.map.get(&ra).cloned() {
                            if existing == rn {
                                inner.remove(&alias);
                                continue;
                            }
                            return Err(format!(
                                "Cannot register resolved alias '{ra}' (original: '{alias}') for name '{rn}': It is already registered for name '{existing}'."
                            ));
                        }
                        inner.check_for_alias_circle(&rn, &ra)?;
                        inner.remove(&alias);
                        inner.put(&ra, &rn);
                    } else if registered != rn {
                        inner.put(&alias, &rn);
                    }
                }
                _ => {
                    inner.remove(&alias);
                }
            }
        }
        Ok(())
    }
}

impl AliasRegistry for SimpleAliasRegistry {
    fn register_alias(&self, name: &str, alias: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("'name' must not be empty".into());
        }
        if alias.trim().is_empty() {
            return Err("'alias' must not be empty".into());
        }
        let mut inner = self.lock();
        if alias == name {
            inner.remove(alias);
            return Ok(());
        }
        if let Some(registered) = inner.map.get(alias) {
            if registered == name {
                return Ok(());
            }
            if !self.allow_alias_overriding {
                return Err(format!(
                    "Cannot define alias '{alias}' for name '{name}': It is already registered for name '{registered}'."
                ));
            }
        }
        inner.check_for_alias_circle(name, alias)?;
        inner.put(alias, name);
        Ok(())
    }

    fn remove_alias(&self, alias: &str) -> Result<(), String> {
        match self.lock().remove(alias) {
            Some(_) => Ok(()),
            None => Err(format!("No alias '{alias}' registered")),
        }
    }

    fn is_alias(&self, name: &str) -> bool {
        self.lock().map.contains_key(name)
    }

    fn get_aliases(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.lock().retrieve_aliases(name, &mut out);
        out
    }
}
