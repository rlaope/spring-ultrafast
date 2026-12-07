//! The bean factory. Spring: `org.springframework.beans.factory.support.DefaultListableBeanFactory`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, ReentrantMutex, RwLock};
use ultrafast_core::{AliasRegistry, Order, OrderComparator, SimpleAliasRegistry, TypeKey};

use crate::definition::{BeanDefinition, DependencyKind, Instance, downcast};
use crate::{BeansError, ObjectProvider};

/// Spring: `org.springframework.beans.factory.config.Scope`.
pub trait Scope: Send + Sync {
    /// Spring: `Scope#get`: return the scoped instance, creating it with `create` if absent.
    fn get(
        &self,
        name: &str,
        create: &dyn Fn() -> Result<Instance, BeansError>,
    ) -> Result<Instance, BeansError>;
    /// Spring: `Scope#remove`.
    fn remove(&self, _name: &str) -> Option<Instance> {
        None
    }
}

/// Spring: `org.springframework.beans.factory.config.BeanPostProcessor`.
///
/// `bean` is the bean's own-type instance (`Arc<T>` payload); a replacement must carry the same
/// payload type so the bean's views keep working.
pub trait BeanPostProcessor: Send + Sync {
    /// Spring: `BeanPostProcessor#postProcessBeforeInitialization`.
    fn post_process_before_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        Ok(bean)
    }
    /// Spring: `BeanPostProcessor#postProcessAfterInitialization`.
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        Ok(bean)
    }
    /// Order among post processors (Spring: `Ordered`/`PriorityOrdered` on the processor).
    fn order(&self) -> Order {
        Order::NONE
    }
}

/// Spring: `org.springframework.beans.factory.config.BeanFactoryPostProcessor`.
pub trait BeanFactoryPostProcessor: Send + Sync {
    /// Spring: `BeanFactoryPostProcessor#postProcessBeanFactory`.
    fn post_process_bean_factory(&self, bf: &DefaultListableBeanFactory) -> Result<(), BeansError>;
    /// Order among factory post processors.
    fn order(&self) -> Order {
        Order::NONE
    }
}

#[derive(Default)]
struct Registry {
    names: Vec<String>,
    map: HashMap<String, Arc<BeanDefinition>>,
}

pub(crate) struct Inner {
    id: usize,
    defs: RwLock<Registry>,
    aliases: SimpleAliasRegistry,
    singletons: Mutex<HashMap<String, Instance>>,
    creation_order: Mutex<Vec<String>>,
    creation_lock: ReentrantMutex<()>,
    dependents: Mutex<HashMap<String, Vec<String>>>,
    scopes: RwLock<HashMap<String, Arc<dyn Scope>>>,
    bpps: RwLock<Vec<Arc<dyn BeanPostProcessor>>>,
    resolvable: RwLock<HashMap<TypeKey, Instance>>,
    allow_override: AtomicBool,
    frozen: AtomicBool,
    parent: Option<DefaultListableBeanFactory>,
}

thread_local! {
    static CREATION: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
}

struct CreationGuard;

impl Drop for CreationGuard {
    fn drop(&mut self) {
        CREATION.with(|s| {
            s.borrow_mut().pop();
        });
    }
}

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

/// The bean registry and container. Cheap to clone (shared handle).
///
/// Spring: `org.springframework.beans.factory.support.DefaultListableBeanFactory`.
#[derive(Clone)]
pub struct DefaultListableBeanFactory {
    pub(crate) inner: Arc<Inner>,
}

impl Default for DefaultListableBeanFactory {
    fn default() -> Self {
        Self::new()
    }
}

fn camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

impl DefaultListableBeanFactory {
    /// Spring: `new DefaultListableBeanFactory()`. Bean definition overriding is allowed by default.
    pub fn new() -> Self {
        Self::build(None)
    }

    /// Spring: `new DefaultListableBeanFactory(parentBeanFactory)`.
    pub fn with_parent(parent: DefaultListableBeanFactory) -> Self {
        Self::build(Some(parent))
    }

    fn build(parent: Option<DefaultListableBeanFactory>) -> Self {
        DefaultListableBeanFactory {
            inner: Arc::new(Inner {
                id: NEXT_ID.fetch_add(1, AtomicOrdering::Relaxed),
                defs: RwLock::default(),
                aliases: SimpleAliasRegistry::new(),
                singletons: Mutex::default(),
                creation_order: Mutex::default(),
                creation_lock: ReentrantMutex::new(()),
                dependents: Mutex::default(),
                scopes: RwLock::default(),
                bpps: RwLock::default(),
                resolvable: RwLock::default(),
                allow_override: AtomicBool::new(true),
                frozen: AtomicBool::new(false),
                parent,
            }),
        }
    }

    pub(crate) fn downgrade(&self) -> Weak<Inner> {
        Arc::downgrade(&self.inner)
    }

    pub(crate) fn from_inner(inner: Arc<Inner>) -> Self {
        DefaultListableBeanFactory { inner }
    }

    /// Spring: `getParentBeanFactory`.
    pub fn parent(&self) -> Option<&DefaultListableBeanFactory> {
        self.inner.parent.as_ref()
    }

    // ---------------------------------------------------------------- registry

    /// Spring: `setAllowBeanDefinitionOverriding`.
    pub fn set_allow_bean_definition_overriding(&self, allow: bool) {
        self.inner
            .allow_override
            .store(allow, AtomicOrdering::Relaxed);
    }

    /// Spring: `isAllowBeanDefinitionOverriding`.
    pub fn is_allow_bean_definition_overriding(&self) -> bool {
        self.inner.allow_override.load(AtomicOrdering::Relaxed)
    }

    /// Spring: `freezeConfiguration`.
    pub fn freeze_configuration(&self) {
        self.inner.frozen.store(true, AtomicOrdering::Relaxed);
    }

    /// Spring: `isConfigurationFrozen`.
    pub fn is_configuration_frozen(&self) -> bool {
        self.inner.frozen.load(AtomicOrdering::Relaxed)
    }

    /// Spring: `registerBeanDefinition`. Aliases listed on the definition are registered too.
    pub fn register_bean_definition(&self, def: BeanDefinition) -> Result<(), BeansError> {
        let name = def.name.clone();
        if name.trim().is_empty() {
            return Err(BeansError::IllegalState(
                "Bean name must not be empty".into(),
            ));
        }
        let aliases = def.aliases.clone();
        let replaced = {
            let mut reg = self.inner.defs.write();
            if reg.map.contains_key(&name) {
                if !self.is_allow_bean_definition_overriding() {
                    return Err(BeansError::BeanDefinitionOverride { name });
                }
                reg.map.insert(name.clone(), Arc::new(def));
                true
            } else {
                if self.inner.aliases.is_alias(&name) {
                    if !self.is_allow_bean_definition_overriding() {
                        return Err(BeansError::BeanDefinitionOverride { name });
                    }
                    let _ = self.inner.aliases.remove_alias(&name);
                }
                reg.names.push(name.clone());
                reg.map.insert(name.clone(), Arc::new(def));
                false
            }
        };
        if replaced {
            self.reset_bean(&name);
        }
        for a in aliases {
            self.register_alias(&name, &a)?;
        }
        Ok(())
    }

    /// Spring: `removeBeanDefinition`.
    pub fn remove_bean_definition(&self, name: &str) -> Result<(), BeansError> {
        {
            let mut reg = self.inner.defs.write();
            if reg.map.remove(name).is_none() {
                return Err(BeansError::no_such_name(name));
            }
            reg.names.retain(|n| n != name);
        }
        self.reset_bean(name);
        Ok(())
    }

    fn reset_bean(&self, name: &str) {
        let old = self.inner.singletons.lock().remove(name);
        self.inner.creation_order.lock().retain(|n| n != name);
        drop(old);
    }

    /// Applies `f` to a registered definition. Spring: mutating a `BeanDefinition` from a
    /// `BeanFactoryPostProcessor`.
    pub fn update_bean_definition(
        &self,
        name: &str,
        f: impl FnOnce(&mut BeanDefinition),
    ) -> Result<(), BeansError> {
        let mut reg = self.inner.defs.write();
        let def = reg
            .map
            .get_mut(name)
            .ok_or_else(|| BeansError::no_such_name(name))?;
        f(Arc::make_mut(def));
        Ok(())
    }

    /// Spring: `containsBeanDefinition` (local only).
    pub fn contains_bean_definition(&self, name: &str) -> bool {
        self.inner.defs.read().map.contains_key(name)
    }

    /// Spring: `getBeanDefinition`.
    pub fn get_bean_definition(&self, name: &str) -> Result<Arc<BeanDefinition>, BeansError> {
        self.inner
            .defs
            .read()
            .map
            .get(name)
            .cloned()
            .ok_or_else(|| BeansError::no_such_name(name))
    }

    /// Spring: `getBeanDefinitionNames` (registration order).
    pub fn get_bean_definition_names(&self) -> Vec<String> {
        self.inner.defs.read().names.clone()
    }

    /// Spring: `getBeanDefinitionCount`.
    pub fn get_bean_definition_count(&self) -> usize {
        self.inner.defs.read().names.len()
    }

    /// Spring: `registerAlias`.
    pub fn register_alias(&self, name: &str, alias: &str) -> Result<(), BeansError> {
        if !self.is_allow_bean_definition_overriding()
            && self.inner.aliases.is_alias(alias)
            && self.inner.aliases.canonical_name(alias) != name
        {
            return Err(BeansError::IllegalState(format!(
                "Cannot define alias '{alias}' for name '{name}': It is already registered for name '{}'.",
                self.inner.aliases.canonical_name(alias)
            )));
        }
        self.inner
            .aliases
            .register_alias(name, alias)
            .map_err(BeansError::IllegalState)
    }

    /// Spring: `getAliases`.
    pub fn get_aliases(&self, name: &str) -> Vec<String> {
        self.inner.aliases.get_aliases(&self.canonical_name(name))
    }

    /// Spring: `canonicalName` / `transformedBeanName`.
    pub fn canonical_name(&self, name: &str) -> String {
        self.inner.aliases.canonical_name(name)
    }

    /// Spring: `registerScope`.
    pub fn register_scope(&self, name: &str, scope: Arc<dyn Scope>) {
        self.inner.scopes.write().insert(name.to_string(), scope);
    }

    /// Spring: `addBeanPostProcessor`. Processors run in `order()` order, then insertion order.
    pub fn add_bean_post_processor(&self, bpp: Arc<dyn BeanPostProcessor>) {
        let mut v = self.inner.bpps.write();
        v.push(bpp);
        let mut sorted: Vec<_> = v.drain(..).collect();
        OrderComparator::INSTANCE.sort(&mut sorted, |p| p.order());
        *v = sorted;
    }

    /// Spring: `registerResolvableDependency`: makes `value` injectable as `T` without being a
    /// bean (not returned by `get_bean`, not listed in definition names).
    pub fn register_resolvable_dependency<T: ?Sized + Send + Sync + 'static>(&self, value: Arc<T>) {
        self.inner
            .resolvable
            .write()
            .insert(TypeKey::of::<T>(), crate::instance(value));
    }

    /// Drops every resolvable dependency (breaks reference cycles on close).
    pub fn clear_resolvable_dependencies(&self) {
        self.inner.resolvable.write().clear();
    }

    fn resolvable<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let r = self.inner.resolvable.read();
        r.get(&TypeKey::of::<T>()).and_then(downcast::<T>)
    }

    fn has_resolvable(&self, key: TypeKey) -> bool {
        self.inner.resolvable.read().contains_key(&key)
            || self
                .inner
                .parent
                .as_ref()
                .is_some_and(|p| p.has_resolvable(key))
    }

    /// Spring: `getBeanPostProcessorCount`.
    pub fn get_bean_post_processor_count(&self) -> usize {
        self.inner.bpps.read().len()
    }

    /// Spring: `registerSingleton`: registers an existing object under `name`.
    pub fn register_singleton<T: ?Sized + Send + Sync + 'static>(
        &self,
        name: &str,
        value: Arc<T>,
    ) -> Result<(), BeansError> {
        if self.inner.singletons.lock().contains_key(name) {
            return Err(BeansError::IllegalState(format!(
                "Could not register object [{}] under bean name '{name}': there is already object bound",
                std::any::type_name::<T>()
            )));
        }
        let v = value.clone();
        let mut def = BeanDefinition::builder::<T>(name)
            .factory(move |_| Ok(v.clone()))
            .build();
        def.registered_singleton = true;
        self.register_bean_definition(def)?;
        self.inner
            .singletons
            .lock()
            .insert(name.to_string(), crate::instance(value));
        self.inner.creation_order.lock().push(name.to_string());
        Ok(())
    }

    // ---------------------------------------------------------------- queries

    fn local_def(&self, name: &str) -> Option<Arc<BeanDefinition>> {
        self.inner.defs.read().map.get(name).cloned()
    }

    /// Spring: `containsBean` (definitions, aliases, singletons and the parent).
    pub fn contains_bean(&self, name: &str) -> bool {
        let c = self.canonical_name(name);
        self.contains_bean_definition(&c)
            || self
                .inner
                .parent
                .as_ref()
                .is_some_and(|p| p.contains_bean(name))
    }

    /// Spring: `isSingleton`.
    pub fn is_singleton(&self, name: &str) -> Result<bool, BeansError> {
        Ok(self.def_for(name)?.is_singleton())
    }

    /// Spring: `isPrototype`.
    pub fn is_prototype(&self, name: &str) -> Result<bool, BeansError> {
        Ok(self.def_for(name)?.is_prototype())
    }

    /// Spring: `getType` (the bean's own type).
    pub fn get_type(&self, name: &str) -> Option<TypeKey> {
        self.def_for(name).ok().map(|d| d.bean_type)
    }

    /// Spring: `isTypeMatch`.
    pub fn is_type_match(&self, name: &str, key: TypeKey) -> bool {
        self.def_for(name).is_ok_and(|d| d.view(key).is_some())
    }

    fn def_for(&self, name: &str) -> Result<Arc<BeanDefinition>, BeansError> {
        let c = self.canonical_name(name);
        match self.local_def(&c) {
            Some(d) => Ok(d),
            None => match &self.inner.parent {
                Some(p) => p.def_for(name),
                None => Err(BeansError::no_such_name(name)),
            },
        }
    }

    /// Spring: `getBeanNamesForType` (local, registration order, all candidates).
    pub fn get_bean_names_for_type_key(&self, key: TypeKey) -> Vec<String> {
        let reg = self.inner.defs.read();
        reg.names
            .iter()
            .filter(|n| reg.map[*n].view(key).is_some())
            .cloned()
            .collect()
    }

    /// Spring: `getBeanNamesForType(Class)`.
    pub fn get_bean_names_for_type<T: ?Sized + 'static>(&self) -> Vec<String> {
        self.get_bean_names_for_type_key(TypeKey::of::<T>())
    }

    /// Spring: `getBeanNamesForAnnotation` (by stereotype name).
    pub fn get_bean_names_for_annotation(&self, stereotype: &str) -> Vec<String> {
        let reg = self.inner.defs.read();
        reg.names
            .iter()
            .filter(|n| reg.map[*n].has_stereotype(stereotype))
            .cloned()
            .collect()
    }

    /// Whether the singleton named `name` has already been created. Spring: `containsSingleton`.
    pub fn contains_singleton(&self, name: &str) -> bool {
        self.inner.singletons.lock().contains_key(name)
    }

    /// Names of created singletons in creation order. Spring: `getSingletonNames`.
    pub fn get_singleton_names(&self) -> Vec<String> {
        self.inner.creation_order.lock().clone()
    }

    // ---------------------------------------------------------------- bean retrieval

    /// Spring: `getBean(String)`: the bean's own-type instance.
    pub fn get_bean_instance(&self, name: &str) -> Result<Instance, BeansError> {
        let canonical = self.canonical_name(name);
        let Some(def) = self.local_def(&canonical) else {
            return match &self.inner.parent {
                Some(p) => p.get_bean_instance(name),
                None => Err(BeansError::no_such_name(name)),
            };
        };
        self.note_dependency(&canonical);
        if def.is_singleton() {
            if let Some(i) = self.inner.singletons.lock().get(&canonical) {
                return Ok(i.clone());
            }
            let _lock = self.inner.creation_lock.lock();
            if let Some(i) = self.inner.singletons.lock().get(&canonical) {
                return Ok(i.clone());
            }
            let inst = self.create_bean(&canonical, &def)?;
            self.inner
                .singletons
                .lock()
                .insert(canonical.clone(), inst.clone());
            self.inner.creation_order.lock().push(canonical);
            Ok(inst)
        } else if def.is_prototype() {
            self.create_bean(&canonical, &def)
        } else {
            let scope = self.inner.scopes.read().get(&def.scope).cloned();
            let Some(scope) = scope else {
                return Err(BeansError::IllegalState(format!(
                    "No Scope registered for scope name '{}'",
                    def.scope
                )));
            };
            scope.get(&canonical, &|| self.create_bean(&canonical, &def))
        }
    }

    /// Spring: `getBean(String, Class)`.
    pub fn get_bean_named<T: ?Sized + Send + Sync + 'static>(
        &self,
        name: &str,
    ) -> Result<Arc<T>, BeansError> {
        let def = self.def_for(name)?;
        let key = TypeKey::of::<T>();
        let Some(view) = def.view(key) else {
            return Err(BeansError::BeanNotOfRequiredType {
                name: name.to_string(),
                required: key.name(),
                actual: def.bean_type.name(),
            });
        };
        let inst = self.get_bean_instance(name)?;
        Ok(downcast::<T>(&(view.cast)(&inst)).expect("view produces its declared type"))
    }

    /// Spring: `getBean(Class)`.
    pub fn get_bean<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, BeansError> {
        match self.resolve_named_bean(TypeKey::of::<T>(), false)? {
            Some(name) => self.get_bean_named::<T>(&name),
            None => match &self.inner.parent {
                Some(p) => p.get_bean::<T>(),
                None => Err(BeansError::no_such_type(std::any::type_name::<T>(), None)),
            },
        }
    }

    /// Spring: `getBeanProvider(Class)`.
    pub fn get_bean_provider<T: ?Sized + Send + Sync + 'static>(&self) -> ObjectProvider<T> {
        ObjectProvider::new(self, None)
    }

    /// Spring: `getBeansOfType(Class)`: every matching bean in registration order (instantiated).
    pub fn get_beans_of_type<T: ?Sized + Send + Sync + 'static>(
        &self,
    ) -> Result<Vec<(String, Arc<T>)>, BeansError> {
        let mut out = Vec::new();
        for n in self.get_bean_names_for_type::<T>() {
            out.push((n.clone(), self.get_bean_named::<T>(&n)?));
        }
        Ok(out)
    }

    /// Spring: `getBeansWithAnnotation` (by stereotype name), own-type instances.
    pub fn get_beans_with_annotation(
        &self,
        stereotype: &str,
    ) -> Result<Vec<(String, Instance)>, BeansError> {
        let mut out = Vec::new();
        for n in self.get_bean_names_for_annotation(stereotype) {
            out.push((n.clone(), self.get_bean_instance(&n)?));
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- candidate selection

    fn candidates(&self, key: TypeKey) -> Vec<Arc<BeanDefinition>> {
        let reg = self.inner.defs.read();
        reg.names
            .iter()
            .map(|n| reg.map[n].clone())
            .filter(|d| d.view(key).is_some())
            .collect()
    }

    /// Spring: `resolveNamedBean(ResolvableType, ...)`: picks the bean `getBean(Class)` returns.
    fn resolve_named_bean(
        &self,
        key: TypeKey,
        non_unique_as_none: bool,
    ) -> Result<Option<String>, BeansError> {
        let mut cands = self.candidates(key);
        if cands.len() > 1 {
            let ac: Vec<_> = cands
                .iter()
                .filter(|d| d.autowire_candidate)
                .cloned()
                .collect();
            if !ac.is_empty() {
                cands = ac;
            }
        }
        match cands.len() {
            0 => Ok(None),
            1 => Ok(Some(cands[0].name.clone())),
            _ => {
                if let Some(n) = determine_primary(key, &cands)? {
                    return Ok(Some(n));
                }
                if let Some(n) = determine_highest_priority(key, &cands)? {
                    return Ok(Some(n));
                }
                if let Some(n) = determine_default(&cands) {
                    return Ok(Some(n));
                }
                if non_unique_as_none {
                    Ok(None)
                } else {
                    Err(no_unique(key, &cands))
                }
            }
        }
    }

    fn current_creation(&self) -> Option<String> {
        CREATION.with(|s| {
            s.borrow()
                .iter()
                .rev()
                .find(|(id, _)| *id == self.inner.id)
                .map(|(_, n)| n.clone())
        })
    }

    fn matches_name(&self, def: &BeanDefinition, n: &str) -> bool {
        def.name == n
            || self
                .inner
                .aliases
                .get_aliases(&def.name)
                .iter()
                .any(|a| a == n)
    }

    /// Spring: `findAutowireCandidates`: candidates for an injection point, self excluded.
    fn autowire_candidates(
        &self,
        key: TypeKey,
        qualifier: Option<&str>,
    ) -> Vec<Arc<BeanDefinition>> {
        let me = self.current_creation();
        self.candidates(key)
            .into_iter()
            .filter(|d| d.autowire_candidate)
            .filter(|d| me.as_deref() != Some(d.name.as_str()))
            .filter(|d| match qualifier {
                Some(q) => d.qualifiers.iter().any(|x| x == q) || self.matches_name(d, q),
                None => d.default_candidate,
            })
            .collect()
    }

    /// Spring: `determineAutowireCandidate`.
    fn determine_autowire_candidate(
        &self,
        key: TypeKey,
        cands: &[Arc<BeanDefinition>],
        field: Option<&str>,
    ) -> Result<Option<String>, BeansError> {
        if let Some(n) = determine_primary(key, cands)? {
            return Ok(Some(n));
        }
        if let Some(f) = field {
            let cf = camel(f);
            if let Some(d) = cands
                .iter()
                .find(|d| self.matches_name(d, f) || self.matches_name(d, &cf))
            {
                return Ok(Some(d.name.clone()));
            }
        }
        if let Some(n) = determine_highest_priority(key, cands)? {
            return Ok(Some(n));
        }
        Ok(determine_default(cands))
    }

    fn resolve_injection(
        &self,
        key: TypeKey,
        qualifier: Option<&str>,
        field: Option<&str>,
    ) -> Result<Option<String>, BeansError> {
        let cands = self.autowire_candidates(key, qualifier);
        match cands.len() {
            0 => Ok(None),
            1 => Ok(Some(cands[0].name.clone())),
            _ => match self.determine_autowire_candidate(key, &cands, field)? {
                Some(n) => Ok(Some(n)),
                None => Err(no_unique(key, &cands)),
            },
        }
    }

    /// Resolves a required `Arc<T>` injection point (used by generated code).
    /// Spring: `resolveDependency` for a required dependency.
    pub fn inject<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
        field: Option<&str>,
    ) -> Result<Arc<T>, BeansError> {
        match self.inject_optional::<T>(qualifier, field)? {
            Some(v) => Ok(v),
            None => Err(BeansError::no_such_type(
                std::any::type_name::<T>(),
                qualifier,
            )),
        }
    }

    /// Resolves an `Option<Arc<T>>` injection point. Spring: `@Autowired(required = false)` /
    /// `Optional<T>`.
    pub fn inject_optional<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
        field: Option<&str>,
    ) -> Result<Option<Arc<T>>, BeansError> {
        match self.resolve_injection(TypeKey::of::<T>(), qualifier, field)? {
            Some(n) => self.get_bean_named::<T>(&n).map(Some),
            None if qualifier.is_none() && self.resolvable::<T>().is_some() => {
                Ok(self.resolvable::<T>())
            }
            None => match &self.inner.parent {
                Some(p) => p.inject_optional::<T>(qualifier, field),
                None => Ok(None),
            },
        }
    }

    /// Resolves a `Vec<Arc<T>>` injection point: every candidate, sorted by `@Order`/`@Priority`
    /// (registration order for ties). Spring: collection injection.
    pub fn inject_all<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
    ) -> Result<Vec<Arc<T>>, BeansError> {
        let cands = self.autowire_candidates(TypeKey::of::<T>(), qualifier);
        let mut entries = Vec::with_capacity(cands.len());
        for d in cands {
            entries.push(self.ordered_entry::<T>(&d)?);
        }
        OrderComparator::INSTANCE.sort(&mut entries, |(o, _)| *o);
        let out: Vec<_> = entries.into_iter().map(|(_, b)| b).collect();
        if out.is_empty() {
            if let Some(p) = &self.inner.parent {
                return p.inject_all::<T>(qualifier);
            }
        }
        Ok(out)
    }

    /// An `ObjectProvider<T>` for an injection point (lazy, not a creation-time edge).
    pub fn inject_provider<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
    ) -> ObjectProvider<T> {
        ObjectProvider::new(self, qualifier.map(str::to_string))
    }

    pub(crate) fn provider_unique<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
        non_unique_as_none: bool,
    ) -> Result<Option<Arc<T>>, BeansError> {
        let key = TypeKey::of::<T>();
        let name = match qualifier {
            Some(_) => match self.resolve_injection(key, qualifier, None) {
                Err(_) if non_unique_as_none => None,
                r => r?,
            },
            None => self.resolve_named_bean(key, non_unique_as_none)?,
        };
        match name {
            Some(n) => self.get_bean_named::<T>(&n).map(Some),
            None => match &self.inner.parent {
                Some(p) => p.provider_unique::<T>(qualifier, non_unique_as_none),
                None => Ok(None),
            },
        }
    }

    pub(crate) fn provider_all<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
        ordered: bool,
    ) -> Result<Vec<Arc<T>>, BeansError> {
        let mut all = self.provider_entries::<T>(qualifier)?;
        if ordered {
            OrderComparator::INSTANCE.sort(&mut all, |(o, _)| *o);
        }
        Ok(all.into_iter().map(|(_, b)| b).collect())
    }

    /// Local candidates in registration order, then the parent's.
    fn provider_entries<T: ?Sized + Send + Sync + 'static>(
        &self,
        qualifier: Option<&str>,
    ) -> Result<Vec<(Order, Arc<T>)>, BeansError> {
        let cands: Vec<_> = self
            .candidates(TypeKey::of::<T>())
            .into_iter()
            .filter(|d| d.autowire_candidate)
            .filter(|d| match qualifier {
                Some(q) => d.qualifiers.iter().any(|x| x == q) || self.matches_name(d, q),
                None => d.default_candidate,
            })
            .collect();
        let mut out = Vec::new();
        for d in cands {
            out.push(self.ordered_entry::<T>(&d)?);
        }
        if let Some(p) = &self.inner.parent {
            out.extend(p.provider_entries::<T>(qualifier)?);
        }
        Ok(out)
    }

    fn ordered_entry<T: ?Sized + Send + Sync + 'static>(
        &self,
        d: &BeanDefinition,
    ) -> Result<(Order, Arc<T>), BeansError> {
        let own = self.get_bean_instance(&d.name)?;
        let order = match d.extension::<crate::spec::InstanceOrder>() {
            Some(f) => match (f.0)(&own) {
                o if o.value().is_some() => o,
                _ => def_order(d),
            },
            None => def_order(d),
        };
        let view = d
            .view(TypeKey::of::<T>())
            .ok_or_else(|| BeansError::BeanNotOfRequiredType {
                name: d.name.clone(),
                required: std::any::type_name::<T>(),
                actual: d.bean_type.name(),
            })?;
        Ok((
            order,
            downcast::<T>(&(view.cast)(&own)).expect("view produces its declared type"),
        ))
    }

    // ---------------------------------------------------------------- creation

    fn note_dependency(&self, bean: &str) {
        if let Some(cur) = self.current_creation() {
            if cur != bean {
                self.register_dependent_bean(bean, &cur);
            }
        }
    }

    /// Spring: `registerDependentBean(beanName, dependentBeanName)`.
    pub fn register_dependent_bean(&self, bean: &str, dependent: &str) {
        let mut m = self.inner.dependents.lock();
        let v = m.entry(bean.to_string()).or_default();
        if !v.iter().any(|d| d == dependent) {
            v.push(dependent.to_string());
        }
    }

    /// Spring: `getDependentBeans`.
    pub fn get_dependent_beans(&self, bean: &str) -> Vec<String> {
        self.inner
            .dependents
            .lock()
            .get(bean)
            .cloned()
            .unwrap_or_default()
    }

    /// Spring: `isDependent` (transitive).
    pub fn is_dependent(&self, bean: &str, dependent: &str) -> bool {
        let m = self.inner.dependents.lock();
        let mut seen = HashSet::new();
        let mut stack = vec![bean.to_string()];
        while let Some(b) = stack.pop() {
            if !seen.insert(b.clone()) {
                continue;
            }
            if let Some(ds) = m.get(&b) {
                for d in ds {
                    if d == dependent {
                        return true;
                    }
                    stack.push(d.clone());
                }
            }
        }
        false
    }

    fn create_bean(&self, name: &str, def: &BeanDefinition) -> Result<Instance, BeansError> {
        let id = self.inner.id;
        let cycle = CREATION.with(|s| {
            let s = s.borrow();
            s.iter()
                .position(|(i, n)| *i == id && n == name)
                .map(|start| {
                    let mut path: Vec<String> = s[start..]
                        .iter()
                        .filter(|(i, _)| *i == id)
                        .map(|(_, n)| n.clone())
                        .collect();
                    path.push(name.to_string());
                    path
                })
        });
        if let Some(path) = cycle {
            return Err(BeansError::BeanCurrentlyInCreation {
                name: name.to_string(),
                path,
            });
        }
        for dep in &def.depends_on {
            let dep = self.canonical_name(dep);
            if self.is_dependent(name, &dep) {
                return Err(BeansError::creating(
                    name,
                    BeansError::IllegalState(format!(
                        "Circular depends-on relationship between '{name}' and '{dep}'"
                    )),
                ));
            }
            self.register_dependent_bean(&dep, name);
            if let Err(e) = self.get_bean_instance(&dep) {
                return Err(BeansError::creating(
                    name,
                    match e {
                        BeansError::NoSuchBeanDefinition { .. } => BeansError::IllegalState(
                            format!("'{name}' depends on missing bean '{dep}'"),
                        ),
                        e => e,
                    },
                ));
            }
        }
        CREATION.with(|s| s.borrow_mut().push((id, name.to_string())));
        let _guard = CreationGuard;
        let mut inst = (def.factory)(self).map_err(|e| BeansError::creating(name, e))?;
        for a in &def.aware {
            a(&inst, name);
        }
        let bpps = self.inner.bpps.read().clone();
        for p in &bpps {
            inst = p
                .post_process_before_initialization(inst, name, def)
                .map_err(|e| BeansError::creating(name, e))?;
        }
        for cb in &def.init {
            cb.run(&inst).map_err(|e| {
                BeansError::creating(
                    name,
                    BeansError::IllegalState(format!("Invocation of init method failed: {e}")),
                )
            })?;
        }
        for p in &bpps {
            inst = p
                .post_process_after_initialization(inst, name, def)
                .map_err(|e| BeansError::creating(name, e))?;
        }
        Ok(inst)
    }

    /// Spring: `preInstantiateSingletons`: creates every non-lazy singleton in registration order.
    pub fn pre_instantiate_singletons(&self) -> Result<(), BeansError> {
        self.freeze_configuration();
        for name in self.get_bean_definition_names() {
            let Some(def) = self.local_def(&name) else {
                continue;
            };
            if def.is_singleton() && !def.lazy {
                self.get_bean_instance(&name)?;
            }
        }
        Ok(())
    }

    /// Spring: `destroySingletons`: destroys singletons in reverse creation order, each bean's
    /// dependents first. Callback errors are logged and collected (Spring logs and continues).
    pub fn destroy_singletons(&self) -> Vec<BeansError> {
        let mut errors = Vec::new();
        let order = self.inner.creation_order.lock().clone();
        let mut done = HashSet::new();
        for name in order.iter().rev() {
            self.destroy_bean_rec(name, &mut done, &mut errors);
        }
        self.inner.singletons.lock().clear();
        self.inner.creation_order.lock().clear();
        self.inner.dependents.lock().clear();
        errors
    }

    /// Spring: `destroySingleton(name)`: destroys one singleton (and its dependents first).
    pub fn destroy_singleton(&self, name: &str) -> Vec<BeansError> {
        let mut errors = Vec::new();
        let mut done = HashSet::new();
        self.destroy_bean_rec(name, &mut done, &mut errors);
        errors
    }

    fn destroy_bean_rec(
        &self,
        name: &str,
        done: &mut HashSet<String>,
        errors: &mut Vec<BeansError>,
    ) {
        if !done.insert(name.to_string()) {
            return;
        }
        for d in self.get_dependent_beans(name) {
            self.destroy_bean_rec(&d, done, errors);
        }
        let inst = self.inner.singletons.lock().remove(name);
        self.inner.creation_order.lock().retain(|n| n != name);
        let Some(inst) = inst else { return };
        let Some(def) = self.local_def(name) else {
            return;
        };
        if def.registered_singleton {
            return;
        }
        for cb in &def.destroy {
            if let Err(e) = cb.run(&inst) {
                log::warn!("Destroy method on bean with name '{name}' threw an exception: {e}");
                errors.push(BeansError::creating(name, BeansError::User(e)));
            }
        }
    }

    // ---------------------------------------------------------------- validation

    /// Checks the dependency graph of every eagerly created singleton before anything is
    /// instantiated: missing beans, ambiguous candidates and constructor cycles. Errors use the
    /// Spring exception names (`NoSuchBeanDefinitionException`, `NoUniqueBeanDefinitionException`,
    /// `BeanCurrentlyInCreationException` with the cycle path).
    pub fn validate(&self) -> Result<(), BeansError> {
        let names = self.get_bean_definition_names();
        let mut state: HashMap<String, u8> = HashMap::new();
        let mut path = Vec::new();
        for n in &names {
            let Some(def) = self.local_def(n) else {
                continue;
            };
            if def.is_singleton() && !def.lazy && !def.registered_singleton {
                self.validate_rec(n, &mut state, &mut path)?;
            }
        }
        Ok(())
    }

    fn validate_rec(
        &self,
        name: &str,
        state: &mut HashMap<String, u8>,
        path: &mut Vec<String>,
    ) -> Result<(), BeansError> {
        match state.get(name) {
            Some(2) => return Ok(()),
            Some(1) => {
                let start = path.iter().position(|p| p == name).unwrap_or(0);
                let mut cyc: Vec<String> = path[start..].to_vec();
                cyc.push(name.to_string());
                let err = BeansError::BeanCurrentlyInCreation {
                    name: name.to_string(),
                    path: cyc,
                };
                return Err(BeansError::creating(&path[0].clone(), err));
            }
            _ => {}
        }
        let Some(def) = self.local_def(name) else {
            return Ok(());
        };
        state.insert(name.to_string(), 1);
        path.push(name.to_string());
        for dep in &def.dependencies {
            let targets: Vec<String> = match dep.kind {
                DependencyKind::Provider => Vec::new(),
                DependencyKind::Collection => self
                    .candidates(dep.key)
                    .into_iter()
                    .filter(|d| d.autowire_candidate && d.name != name)
                    .filter(|d| match &dep.qualifier {
                        Some(q) => d.qualifiers.iter().any(|x| x == q) || self.matches_name(d, q),
                        None => d.default_candidate,
                    })
                    .map(|d| d.name.clone())
                    .collect(),
                DependencyKind::Required | DependencyKind::Optional => {
                    let cands: Vec<_> = self
                        .candidates(dep.key)
                        .into_iter()
                        .filter(|d| d.autowire_candidate && d.name != name)
                        .filter(|d| match &dep.qualifier {
                            Some(q) => {
                                d.qualifiers.iter().any(|x| x == q) || self.matches_name(d, q)
                            }
                            None => d.default_candidate,
                        })
                        .collect();
                    let chosen = match cands.len() {
                        0 => None,
                        1 => Some(cands[0].name.clone()),
                        _ => match self.determine_autowire_candidate(
                            dep.key,
                            &cands,
                            dep.name.as_deref(),
                        ) {
                            Ok(Some(n)) => Some(n),
                            Ok(None) => {
                                return Err(BeansError::creating(name, no_unique(dep.key, &cands)));
                            }
                            Err(e) => return Err(BeansError::creating(name, e)),
                        },
                    };
                    match chosen {
                        Some(n) => vec![n],
                        None => {
                            let in_parent = self.inner.parent.as_ref().is_some_and(|p| {
                                !p.get_bean_names_for_type_key(dep.key).is_empty()
                            }) || self.has_resolvable(dep.key);
                            if dep.kind == DependencyKind::Required && !in_parent {
                                return Err(BeansError::creating(
                                    name,
                                    BeansError::no_such_type(
                                        dep.key.name(),
                                        dep.qualifier.as_deref(),
                                    ),
                                ));
                            }
                            Vec::new()
                        }
                    }
                }
            };
            for t in targets {
                self.validate_rec(&t, state, path)?;
            }
        }
        path.pop();
        state.insert(name.to_string(), 2);
        Ok(())
    }
}

fn def_order(d: &BeanDefinition) -> Order {
    match d.order.or(d.priority) {
        Some(o) => Order::ordered(o),
        None => Order::NONE,
    }
}

fn names(cands: &[Arc<BeanDefinition>]) -> Vec<String> {
    cands.iter().map(|d| d.name.clone()).collect()
}

fn no_unique(key: TypeKey, cands: &[Arc<BeanDefinition>]) -> BeansError {
    let n = names(cands);
    BeansError::NoUniqueBeanDefinition {
        type_name: key.name(),
        detail: format!(
            "expected single matching bean but found {}: {}",
            n.len(),
            n.join(",")
        ),
        candidates: n,
    }
}

/// Spring: `determinePrimaryCandidate` (primary first, then unique non-fallback).
fn determine_primary(
    key: TypeKey,
    cands: &[Arc<BeanDefinition>],
) -> Result<Option<String>, BeansError> {
    let mut primary: Option<&str> = None;
    for d in cands {
        if d.primary {
            if primary.is_some() {
                return Err(BeansError::NoUniqueBeanDefinition {
                    type_name: key.name(),
                    candidates: names(cands),
                    detail: format!(
                        "more than one 'primary' bean found among candidates: [{}]",
                        names(cands).join(", ")
                    ),
                });
            }
            primary = Some(&d.name);
        }
    }
    if primary.is_none() {
        for d in cands {
            if !d.fallback {
                if primary.is_some() {
                    return Ok(None);
                }
                primary = Some(&d.name);
            }
        }
    }
    Ok(primary.map(str::to_string))
}

/// Spring: `determineHighestPriorityCandidate`.
fn determine_highest_priority(
    key: TypeKey,
    cands: &[Arc<BeanDefinition>],
) -> Result<Option<String>, BeansError> {
    let mut best: Option<(&str, i32)> = None;
    let mut conflict = false;
    for d in cands {
        if let Some(p) = d.priority {
            match best {
                Some((_, bp)) if p == bp => conflict = true,
                Some((_, bp)) if p < bp => {
                    best = Some((&d.name, p));
                    conflict = false;
                }
                Some(_) => {}
                None => best = Some((&d.name, p)),
            }
        }
    }
    if conflict {
        let (_, p) = best.expect("conflict implies a best candidate");
        return Err(BeansError::NoUniqueBeanDefinition {
            type_name: key.name(),
            candidates: names(cands),
            detail: format!(
                "Multiple beans found with the same highest priority ({p}) among candidates: [{}]",
                names(cands).join(", ")
            ),
        });
    }
    Ok(best.map(|(n, _)| n.to_string()))
}

/// Spring: `determineDefaultCandidate`.
fn determine_default(cands: &[Arc<BeanDefinition>]) -> Option<String> {
    let mut found: Option<&str> = None;
    for d in cands {
        if d.default_candidate {
            if found.is_some() {
                return None;
            }
            found = Some(&d.name);
        }
    }
    found.map(str::to_string)
}
