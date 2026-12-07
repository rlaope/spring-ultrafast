//! Support code for macro-generated definitions. Not a stable API.
//!
//! Lifecycle traits are detected on the concrete bean type at compile time with autoref
//! specialisation: generated code calls `(&Probe::<T>::new()).init_callback()`; the specific impl
//! (on `Probe<T>` with a trait bound) wins when `T` implements the trait, the blanket impl on
//! `&Probe<T>` is the fallback. No runtime reflection is involved.

use std::marker::PhantomData;
use std::sync::Arc;

use ultrafast_core::{Order, Ordered, PriorityOrdered};

use crate::definition::{Callback, Dependency, DependencyKind};
use crate::{
    BeanNameAware, BeansError, DefaultListableBeanFactory, DisposableBean, InitializingBean,
    ObjectProvider,
};

/// Type probe for autoref specialisation.
pub struct Probe<T: ?Sized>(PhantomData<fn() -> Box<T>>);

impl<T: ?Sized> Probe<T> {
    /// New probe.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Probe(PhantomData)
    }
}

/// `InitializingBean` detection.
pub trait InitSpecific {
    /// Callback for `after_properties_set`, if implemented.
    fn init_callback(&self) -> Option<Callback>;
}
impl<T: InitializingBean + 'static> InitSpecific for Probe<T> {
    fn init_callback(&self) -> Option<Callback> {
        Some(Callback::sync::<T>(|t| t.after_properties_set()))
    }
}
/// Fallback for [`InitSpecific`].
pub trait InitFallback {
    /// No callback.
    fn init_callback(&self) -> Option<Callback> {
        None
    }
}
impl<T: ?Sized> InitFallback for &Probe<T> {}

/// `DisposableBean` detection.
pub trait DestroySpecific {
    /// Callback for `destroy`, if implemented.
    fn destroy_callback(&self) -> Option<Callback>;
}
impl<T: DisposableBean + 'static> DestroySpecific for Probe<T> {
    fn destroy_callback(&self) -> Option<Callback> {
        Some(Callback::sync::<T>(|t| t.destroy()))
    }
}
/// Fallback for [`DestroySpecific`].
pub trait DestroyFallback {
    /// No callback.
    fn destroy_callback(&self) -> Option<Callback> {
        None
    }
}
impl<T: ?Sized> DestroyFallback for &Probe<T> {}

/// Hook passed to `DefinitionBuilder::aware`.
pub type AwareHook<T> = Box<dyn Fn(&T, &str) + Send + Sync>;

/// `BeanNameAware` detection.
pub trait AwareSpecific<T: ?Sized> {
    /// Hook for `set_bean_name`, if implemented.
    fn aware_hook(&self) -> Option<AwareHook<T>>;
}
impl<T: BeanNameAware + 'static> AwareSpecific<T> for Probe<T> {
    fn aware_hook(&self) -> Option<AwareHook<T>> {
        Some(Box::new(|t: &T, n: &str| t.set_bean_name(n)))
    }
}
/// Fallback for [`AwareSpecific`].
pub trait AwareFallback<T: ?Sized> {
    /// No hook.
    fn aware_hook(&self) -> Option<AwareHook<T>> {
        None
    }
}
impl<T: ?Sized> AwareFallback<T> for &Probe<T> {}

/// Order lookup on the concrete type, stored on the definition as an extension and used to
/// sort collection injection and `ordered_stream`. Spring: `OrderComparator#findOrder`
/// (`Ordered#getOrder` takes precedence over `@Order`).
#[derive(Clone)]
pub struct InstanceOrder(pub Arc<dyn Fn(&crate::Instance) -> Order + Send + Sync>);

impl InstanceOrder {
    /// Wraps a typed order lookup.
    pub fn new<T: ?Sized + Send + Sync + 'static>(f: fn(&T) -> Order) -> Self {
        InstanceOrder(Arc::new(move |i| {
            crate::downcast::<T>(i).map_or(Order::NONE, |t| f(&t))
        }))
    }
}

// Three-level autoref specialisation: call as `(&&&Probe::<T>::new()).order_fn()`.
// The impl on the most-referenced type is the most specific.

/// `PriorityOrdered` detection (most specific).
pub trait PriorityOrderedSpecific<T: ?Sized> {
    /// Order lookup for the instance.
    fn order_fn(&self) -> Option<fn(&T) -> Order>;
}
impl<T: PriorityOrdered + 'static> PriorityOrderedSpecific<T> for &&Probe<T> {
    fn order_fn(&self) -> Option<fn(&T) -> Order> {
        Some(|t| Order::priority(t.get_order()))
    }
}
/// `Ordered` detection.
pub trait OrderedSpecific<T: ?Sized> {
    /// Order lookup for the instance.
    fn order_fn(&self) -> Option<fn(&T) -> Order>;
}
impl<T: Ordered + 'static> OrderedSpecific<T> for &Probe<T> {
    fn order_fn(&self) -> Option<fn(&T) -> Order> {
        Some(|t| Order::ordered(t.get_order()))
    }
}
/// Final fallback: no order.
pub trait OrderFallback<T: ?Sized> {
    /// No order lookup.
    fn order_fn(&self) -> Option<fn(&T) -> Order> {
        None
    }
}
impl<T: ?Sized> OrderFallback<T> for Probe<T> {}

/// `#[post_construct]` / `#[pre_destroy]` methods collected by `#[component] impl` blocks.
pub trait LifecycleMethods {
    /// `#[post_construct]` callbacks in declaration order.
    fn post_construct_callbacks() -> Vec<Callback>;
    /// `#[pre_destroy]` callbacks in declaration order.
    fn pre_destroy_callbacks() -> Vec<Callback>;
}
/// Detection of [`LifecycleMethods`].
pub trait LifecycleMethodsSpecific {
    /// The callbacks, if the type has an annotated impl block.
    fn lifecycle_methods(&self) -> (Vec<Callback>, Vec<Callback>);
}
impl<T: LifecycleMethods> LifecycleMethodsSpecific for Probe<T> {
    fn lifecycle_methods(&self) -> (Vec<Callback>, Vec<Callback>) {
        (T::post_construct_callbacks(), T::pre_destroy_callbacks())
    }
}
/// Fallback for [`LifecycleMethodsSpecific`].
pub trait LifecycleMethodsFallback {
    /// No callbacks.
    fn lifecycle_methods(&self) -> (Vec<Callback>, Vec<Callback>) {
        (Vec::new(), Vec::new())
    }
}
impl<T: ?Sized> LifecycleMethodsFallback for &Probe<T> {}

/// `#[bean]` methods collected by `#[configuration] impl` blocks.
pub trait BeanMethods {
    /// One definition per `#[bean]` method.
    fn bean_method_definitions() -> Vec<crate::BeanDefinition>;
}
/// Detection of [`BeanMethods`].
pub trait BeanMethodsSpecific {
    /// The definitions, if the type has an annotated impl block.
    fn bean_methods(&self) -> Vec<crate::BeanDefinition>;
}
impl<T: BeanMethods> BeanMethodsSpecific for Probe<T> {
    fn bean_methods(&self) -> Vec<crate::BeanDefinition> {
        T::bean_method_definitions()
    }
}
/// Fallback for [`BeanMethodsSpecific`].
pub trait BeanMethodsFallback {
    /// No definitions.
    fn bean_methods(&self) -> Vec<crate::BeanDefinition> {
        Vec::new()
    }
}
impl<T: ?Sized> BeanMethodsFallback for &Probe<T> {}

/// A field type the container can inject: `Arc<T>`, `Option<Arc<T>>`, `Vec<Arc<T>>`,
/// `ObjectProvider<T>`.
pub trait Injectable: Sized {
    /// Resolves the value from the factory.
    fn resolve(
        bf: &DefaultListableBeanFactory,
        qualifier: Option<&str>,
        name: Option<&str>,
    ) -> Result<Self, BeansError>;
    /// The declared dependency, for graph validation.
    fn dependency(qualifier: Option<&str>, name: Option<&str>) -> Dependency;
}

fn dep<T: ?Sized + 'static>(kind: DependencyKind, q: Option<&str>, n: Option<&str>) -> Dependency {
    let mut d = Dependency::of::<T>(kind);
    d.qualifier = q.map(str::to_string);
    d.name = n.map(str::to_string);
    d
}

impl<T: ?Sized + Send + Sync + 'static> Injectable for Arc<T> {
    fn resolve(
        bf: &DefaultListableBeanFactory,
        q: Option<&str>,
        n: Option<&str>,
    ) -> Result<Self, BeansError> {
        bf.inject::<T>(q, n)
    }
    fn dependency(q: Option<&str>, n: Option<&str>) -> Dependency {
        dep::<T>(DependencyKind::Required, q, n)
    }
}

impl<T: ?Sized + Send + Sync + 'static> Injectable for Option<Arc<T>> {
    fn resolve(
        bf: &DefaultListableBeanFactory,
        q: Option<&str>,
        n: Option<&str>,
    ) -> Result<Self, BeansError> {
        bf.inject_optional::<T>(q, n)
    }
    fn dependency(q: Option<&str>, n: Option<&str>) -> Dependency {
        dep::<T>(DependencyKind::Optional, q, n)
    }
}

impl<T: ?Sized + Send + Sync + 'static> Injectable for Vec<Arc<T>> {
    fn resolve(
        bf: &DefaultListableBeanFactory,
        q: Option<&str>,
        _n: Option<&str>,
    ) -> Result<Self, BeansError> {
        bf.inject_all::<T>(q)
    }
    fn dependency(q: Option<&str>, n: Option<&str>) -> Dependency {
        dep::<T>(DependencyKind::Collection, q, n)
    }
}

impl<T: ?Sized + Send + Sync + 'static> Injectable for ObjectProvider<T> {
    fn resolve(
        bf: &DefaultListableBeanFactory,
        q: Option<&str>,
        _n: Option<&str>,
    ) -> Result<Self, BeansError> {
        Ok(bf.inject_provider::<T>(q))
    }
    fn dependency(q: Option<&str>, n: Option<&str>) -> Dependency {
        dep::<T>(DependencyKind::Provider, q, n)
    }
}

/// Return types accepted from `#[bean]` methods: `T`, `Arc<T>`, `Result<T, E>`, `Result<Arc<T>, E>`.
pub trait BeanReturn<T: ?Sized> {
    /// Normalizes into `Arc<T>`.
    fn into_bean(self) -> Result<Arc<T>, BeansError>;
}

impl<T: ?Sized> BeanReturn<T> for Arc<T> {
    fn into_bean(self) -> Result<Arc<T>, BeansError> {
        Ok(self)
    }
}

impl<T: ?Sized, E: Into<ultrafast_core::BoxError>> BeanReturn<T> for Result<Arc<T>, E> {
    fn into_bean(self) -> Result<Arc<T>, BeansError> {
        self.map_err(|e| BeansError::User(e.into()))
    }
}

/// Wraps a by-value bean return.
pub struct Owned<T>(pub T);

impl<T> BeanReturn<T> for Owned<T> {
    fn into_bean(self) -> Result<Arc<T>, BeansError> {
        Ok(Arc::new(self.0))
    }
}

/// Wraps a by-value fallible bean return.
pub struct OwnedResult<T, E>(pub Result<T, E>);

impl<T, E: Into<ultrafast_core::BoxError>> BeanReturn<T> for OwnedResult<T, E> {
    fn into_bean(self) -> Result<Arc<T>, BeansError> {
        self.0.map(Arc::new).map_err(|e| BeansError::User(e.into()))
    }
}
