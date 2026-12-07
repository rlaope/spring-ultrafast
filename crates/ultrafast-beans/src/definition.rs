//! Bean definitions: the compile-time-generated recipe for one bean.

use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use ultrafast_core::{BoxError, TypeKey};

use crate::{BeansError, DefaultListableBeanFactory};

/// A type-erased bean instance. The payload is always an `Arc<K>` for the key type `K` of the
/// view it was produced for (`K` may be `dyn Trait`).
pub type Instance = Arc<dyn Any + Send + Sync>;

/// Boxed future used by async lifecycle callbacks.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Creates the bean's own instance. Spring: `InstanceSupplier` / factory method.
pub type Factory =
    Arc<dyn Fn(&DefaultListableBeanFactory) -> Result<Instance, BeansError> + Send + Sync>;

/// Synchronous lifecycle callback on an instance.
pub type SyncCallbackFn = Arc<dyn Fn(&Instance) -> Result<(), BoxError> + Send + Sync>;
/// Asynchronous lifecycle callback on an instance.
pub type AsyncCallbackFn = Arc<dyn Fn(&Instance) -> BoxFuture<Result<(), BoxError>> + Send + Sync>;
/// `BeanNameAware`-style hook.
pub type AwareFn = Arc<dyn Fn(&Instance, &str) + Send + Sync>;

/// Spring scope name `singleton`.
pub const SCOPE_SINGLETON: &str = "singleton";
/// Spring scope name `prototype`.
pub const SCOPE_PROTOTYPE: &str = "prototype";

/// Wraps an `Arc<K>` as an [`Instance`].
pub fn instance<K: ?Sized + Send + Sync + 'static>(value: Arc<K>) -> Instance {
    Arc::new(value)
}

/// Reads an `Arc<K>` back from an [`Instance`] produced for key `K`.
pub fn downcast<K: ?Sized + Send + Sync + 'static>(inst: &Instance) -> Option<Arc<K>> {
    inst.downcast_ref::<Arc<K>>().cloned()
}

/// One type a bean can be looked up and injected as. Spring: the bean class plus every
/// interface it implements; here the macro lists them and rustc checks `T: Trait`.
#[derive(Clone)]
pub struct View {
    /// The exposed type.
    pub key: TypeKey,
    /// Converts the own instance (`Arc<T>` payload) into this view's payload (`Arc<dyn Trait>`).
    pub cast: Arc<dyn Fn(&Instance) -> Instance + Send + Sync>,
}

impl View {
    /// Identity view for the bean's own type.
    pub fn own<T: ?Sized + Send + Sync + 'static>() -> Self {
        View {
            key: TypeKey::of::<T>(),
            cast: Arc::new(|i| i.clone()),
        }
    }

    /// View of `T` as `U` (usually `dyn Trait`), given the unsizing cast.
    pub fn of<T, U>(cast: impl Fn(Arc<T>) -> Arc<U> + Send + Sync + 'static) -> Self
    where
        T: ?Sized + Send + Sync + 'static,
        U: ?Sized + Send + Sync + 'static,
    {
        View {
            key: TypeKey::of::<U>(),
            cast: Arc::new(move |i| {
                let own = downcast::<T>(i).expect("view applied to an instance of its own type");
                instance::<U>(cast(own))
            }),
        }
    }
}

/// How an injection point consumes its dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyKind {
    /// `Arc<T>`: exactly one candidate required.
    Required,
    /// `Option<Arc<T>>`: zero or one.
    Optional,
    /// `Vec<Arc<T>>`: all candidates, ordered.
    Collection,
    /// `ObjectProvider<T>`: resolved lazily, not a creation-time edge.
    Provider,
}

/// A declared injection point, used to validate the graph before any bean is created.
///
/// Spring: `org.springframework.beans.factory.config.DependencyDescriptor`.
#[derive(Clone, Debug)]
pub struct Dependency {
    /// Requested type.
    pub key: TypeKey,
    /// `#[qualifier("x")]` value.
    pub qualifier: Option<String>,
    /// Field or parameter name (Spring falls back to matching it against bean names).
    pub name: Option<String>,
    /// Injection style.
    pub kind: DependencyKind,
}

impl Dependency {
    /// Dependency on `T`.
    pub fn of<T: ?Sized + 'static>(kind: DependencyKind) -> Self {
        Dependency {
            key: TypeKey::of::<T>(),
            qualifier: None,
            name: None,
            kind,
        }
    }

    /// Sets the qualifier.
    pub fn qualifier(mut self, q: impl Into<String>) -> Self {
        self.qualifier = Some(q.into());
        self
    }

    /// Sets the injection point name.
    pub fn named(mut self, n: impl Into<String>) -> Self {
        self.name = Some(n.into());
        self
    }
}

/// A lifecycle callback on the bean's own instance.
#[derive(Clone)]
pub enum Callback {
    /// Synchronous callback.
    Sync(SyncCallbackFn),
    /// Asynchronous callback (`async fn` annotated with `#[post_construct]`/`#[pre_destroy]`).
    Async(AsyncCallbackFn),
}

impl Callback {
    /// Typed synchronous callback.
    pub fn sync<T: ?Sized + Send + Sync + 'static>(
        f: impl Fn(&T) -> Result<(), BoxError> + Send + Sync + 'static,
    ) -> Self {
        Callback::Sync(Arc::new(move |i| {
            let t = downcast::<T>(i).expect("callback applied to its own bean type");
            f(&t)
        }))
    }

    /// Typed asynchronous callback.
    pub fn async_fn<T, Fut>(f: impl Fn(Arc<T>) -> Fut + Send + Sync + 'static) -> Self
    where
        T: ?Sized + Send + Sync + 'static,
        Fut: Future<Output = Result<(), BoxError>> + Send + 'static,
    {
        Callback::Async(Arc::new(move |i| {
            let t = downcast::<T>(i).expect("callback applied to its own bean type");
            Box::pin(f(t))
        }))
    }

    /// Runs the callback to completion (async callbacks are driven by [`crate::block_on`]).
    pub fn run(&self, inst: &Instance) -> Result<(), BoxError> {
        match self {
            Callback::Sync(f) => f(inst),
            Callback::Async(f) => crate::block_on(f(inst)),
        }
    }
}

/// Recipe for one bean. Spring: `org.springframework.beans.factory.config.BeanDefinition`
/// (`RootBeanDefinition`).
#[derive(Clone)]
pub struct BeanDefinition {
    /// Bean name.
    pub name: String,
    /// Extra names. Spring: aliases.
    pub aliases: Vec<String>,
    /// The bean's own type (first entry of `views`).
    pub bean_type: TypeKey,
    /// Every type the bean is exposed as, own type first.
    pub views: Vec<View>,
    /// Spring: `BeanDefinition#getScope`.
    pub scope: String,
    /// Spring: `@Primary`.
    pub primary: bool,
    /// Spring: `@Fallback`.
    pub fallback: bool,
    /// Spring: `@Lazy` / `BeanDefinition#isLazyInit`.
    pub lazy: bool,
    /// Spring: `BeanDefinition#isAutowireCandidate`.
    pub autowire_candidate: bool,
    /// Spring: `AbstractBeanDefinition#isDefaultCandidate` (`@Bean(defaultCandidate = false)`).
    pub default_candidate: bool,
    /// Spring: `@Qualifier` values on the bean.
    pub qualifiers: Vec<String>,
    /// Spring: `@DependsOn`.
    pub depends_on: Vec<String>,
    /// Spring: `@Order`.
    pub order: Option<i32>,
    /// Spring: `@Priority` (`jakarta.annotation.Priority`).
    pub priority: Option<i32>,
    /// Stereotype/annotation names (`component`, `service`, `rest_controller`, ...).
    pub stereotypes: Vec<&'static str>,
    /// Declared injection points (for graph validation).
    pub dependencies: Vec<Dependency>,
    /// Creates the instance with dependencies injected.
    pub factory: Factory,
    /// Init callbacks in Spring order: `@PostConstruct`, `afterPropertiesSet`, custom init.
    pub init: Vec<Callback>,
    /// Destroy callbacks in Spring order: `@PreDestroy`, `destroy`, custom destroy.
    pub destroy: Vec<Callback>,
    /// `BeanNameAware`-style hooks run right after construction.
    pub aware: Vec<AwareFn>,
    /// Where this definition came from (for diagnostics), e.g. `my_app::service::UserService`.
    pub source: &'static str,
    /// Free-form metadata other crates attach to a definition (e.g. a `@Profile` expression or
    /// request-mapping data). Spring: `BeanDefinition` as an `AttributeAccessor`.
    pub attributes: Vec<(&'static str, String)>,
    /// Typed metadata keyed by type (one value per type). Lets other crates attach data such as
    /// lifecycle adapters or handler tables to a definition without editing this crate.
    pub extensions: Vec<Arc<dyn Any + Send + Sync>>,
    pub(crate) registered_singleton: bool,
}

impl BeanDefinition {
    /// Starts a definition for bean type `T` named `name`.
    pub fn builder<T: ?Sized + Send + Sync + 'static>(
        name: impl Into<String>,
    ) -> DefinitionBuilder<T> {
        DefinitionBuilder {
            def: BeanDefinition {
                name: name.into(),
                aliases: Vec::new(),
                bean_type: TypeKey::of::<T>(),
                views: vec![View::own::<T>()],
                scope: SCOPE_SINGLETON.to_string(),
                primary: false,
                fallback: false,
                lazy: false,
                autowire_candidate: true,
                default_candidate: true,
                qualifiers: Vec::new(),
                depends_on: Vec::new(),
                order: None,
                priority: None,
                stereotypes: Vec::new(),
                dependencies: Vec::new(),
                factory: Arc::new(|_| {
                    Err(BeansError::IllegalState(
                        "bean definition has no factory".into(),
                    ))
                }),
                init: Vec::new(),
                destroy: Vec::new(),
                aware: Vec::new(),
                source: std::any::type_name::<T>(),
                attributes: Vec::new(),
                extensions: Vec::new(),
                registered_singleton: false,
            },
            _t: std::marker::PhantomData,
        }
    }

    /// Spring: `BeanDefinition#isSingleton`.
    pub fn is_singleton(&self) -> bool {
        self.scope == SCOPE_SINGLETON || self.scope.is_empty()
    }

    /// Spring: `BeanDefinition#isPrototype`.
    pub fn is_prototype(&self) -> bool {
        self.scope == SCOPE_PROTOTYPE
    }

    /// The view for `key`, if the bean is exposed as that type.
    pub fn view(&self, key: TypeKey) -> Option<&View> {
        self.views.iter().find(|v| v.key == key)
    }

    /// Spring: `AttributeAccessor#getAttribute` (first value set for `key`).
    pub fn get_attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Spring: `AttributeAccessor#setAttribute` (replaces an existing value).
    pub fn set_attribute(&mut self, key: &'static str, value: impl Into<String>) {
        let value = value.into();
        match self.attributes.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.attributes.push((key, value)),
        }
    }

    /// The extension of type `E`, if set.
    pub fn extension<E: Any + Send + Sync>(&self) -> Option<&E> {
        self.extensions.iter().find_map(|e| e.downcast_ref::<E>())
    }

    /// Sets (replaces) the extension of type `E`.
    pub fn set_extension<E: Any + Send + Sync>(&mut self, e: E) {
        self.extensions.retain(|x| !x.is::<E>());
        self.extensions.push(Arc::new(e));
    }

    /// Whether the bean carries the stereotype (Spring: `findAnnotationOnBean`).
    pub fn has_stereotype(&self, s: &str) -> bool {
        self.stereotypes.contains(&s)
    }
}

/// Fluent builder for [`BeanDefinition`]. Spring: `BeanDefinitionBuilder`.
pub struct DefinitionBuilder<T: ?Sized> {
    def: BeanDefinition,
    _t: std::marker::PhantomData<fn() -> Box<T>>,
}

impl<T: ?Sized + Send + Sync + 'static> DefinitionBuilder<T> {
    /// Factory with access to the bean factory (constructor injection).
    pub fn factory(
        mut self,
        f: impl Fn(&DefaultListableBeanFactory) -> Result<Arc<T>, BeansError> + Send + Sync + 'static,
    ) -> Self {
        self.def.factory = Arc::new(move |bf| f(bf).map(instance::<T>));
        self
    }

    /// Spring: `registerBean(Class, Supplier)`.
    pub fn supplier(self, f: impl Fn() -> Arc<T> + Send + Sync + 'static) -> Self {
        self.factory(move |_| Ok(f()))
    }

    /// Also exposes the bean as `U` (usually `dyn Trait`).
    pub fn provides<U: ?Sized + Send + Sync + 'static>(
        mut self,
        cast: impl Fn(Arc<T>) -> Arc<U> + Send + Sync + 'static,
    ) -> Self {
        let v = View::of::<T, U>(cast);
        if self.def.view(v.key).is_none() {
            self.def.views.push(v);
        }
        self
    }

    /// Adds a prebuilt view.
    pub fn view(mut self, v: View) -> Self {
        if self.def.view(v.key).is_none() {
            self.def.views.push(v);
        }
        self
    }

    /// Spring: `BeanDefinition#setScope`.
    pub fn scope(mut self, scope: &str) -> Self {
        self.def.scope = scope.to_string();
        self
    }

    /// Spring: `@Scope("prototype")`.
    pub fn prototype(self) -> Self {
        self.scope(SCOPE_PROTOTYPE)
    }

    /// Spring: `@Primary`.
    pub fn primary(mut self) -> Self {
        self.def.primary = true;
        self
    }

    /// Spring: `@Fallback`.
    pub fn fallback(mut self) -> Self {
        self.def.fallback = true;
        self
    }

    /// Spring: `@Lazy`.
    pub fn lazy(mut self) -> Self {
        self.def.lazy = true;
        self
    }

    /// Spring: `setAutowireCandidate(false)`.
    pub fn autowire_candidate(mut self, v: bool) -> Self {
        self.def.autowire_candidate = v;
        self
    }

    /// Spring: `setDefaultCandidate(false)`.
    pub fn default_candidate(mut self, v: bool) -> Self {
        self.def.default_candidate = v;
        self
    }

    /// Spring: `@Qualifier("q")` on the bean.
    pub fn qualifier(mut self, q: impl Into<String>) -> Self {
        self.def.qualifiers.push(q.into());
        self
    }

    /// Spring: alias registration.
    pub fn alias(mut self, a: impl Into<String>) -> Self {
        self.def.aliases.push(a.into());
        self
    }

    /// Spring: `@DependsOn`.
    pub fn depends_on(mut self, n: impl Into<String>) -> Self {
        self.def.depends_on.push(n.into());
        self
    }

    /// Spring: `@Order`.
    pub fn order(mut self, o: i32) -> Self {
        self.def.order = Some(o);
        self
    }

    /// Spring: `@Priority`.
    pub fn priority(mut self, p: i32) -> Self {
        self.def.priority = Some(p);
        self
    }

    /// Adds a stereotype name.
    pub fn stereotype(mut self, s: &'static str) -> Self {
        if !self.def.has_stereotype(s) {
            self.def.stereotypes.push(s);
        }
        self
    }

    /// Declares an injection point.
    pub fn dependency(mut self, d: Dependency) -> Self {
        self.def.dependencies.push(d);
        self
    }

    /// Adds an init callback (runs in insertion order).
    pub fn init(mut self, c: Callback) -> Self {
        self.def.init.push(c);
        self
    }

    /// Adds a typed sync init callback. Spring: `@PostConstruct` / `initMethodName`.
    pub fn init_fn(self, f: impl Fn(&T) -> Result<(), BoxError> + Send + Sync + 'static) -> Self {
        self.init(Callback::sync::<T>(f))
    }

    /// Adds a destroy callback (runs in insertion order).
    pub fn destroy(mut self, c: Callback) -> Self {
        self.def.destroy.push(c);
        self
    }

    /// Adds a typed sync destroy callback. Spring: `@PreDestroy` / `destroyMethodName`.
    pub fn destroy_fn(
        self,
        f: impl Fn(&T) -> Result<(), BoxError> + Send + Sync + 'static,
    ) -> Self {
        self.destroy(Callback::sync::<T>(f))
    }

    /// Adds a hook that receives the bean name after construction. Spring: `BeanNameAware`.
    pub fn aware(mut self, f: impl Fn(&T, &str) + Send + Sync + 'static) -> Self {
        self.def.aware.push(Arc::new(move |i, n| {
            if let Some(t) = downcast::<T>(i) {
                f(&t, n)
            }
        }));
        self
    }

    /// Spring: `AttributeAccessor#setAttribute`.
    pub fn attribute(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.def.set_attribute(key, value);
        self
    }

    /// Sets a typed extension (see [`BeanDefinition::extension`]).
    pub fn extension<E: Any + Send + Sync>(mut self, e: E) -> Self {
        self.def.set_extension(e);
        self
    }

    /// Diagnostic source label.
    pub fn source(mut self, s: &'static str) -> Self {
        self.def.source = s;
        self
    }

    /// Finishes the definition.
    pub fn build(self) -> BeanDefinition {
        self.def
    }
}
