//! Replaces Spring Framework's `spring-beans` module.
//!
//! Bean definitions, the bean factory (registry, by-type resolution, `primary`/qualifier/
//! priority/fallback selection, scopes, aliases, lifecycle callbacks, post processors) and
//! `ObjectProvider`. Definitions are produced at compile time by `ultrafast-macros`; nothing
//! here uses reflection. See `crates/ultrafast-context/DESIGN.md`.

mod definition;
mod error;
mod factory;
mod provider;
mod support;

pub mod spec;

pub use definition::{
    AsyncCallbackFn, AwareFn, BeanDefinition, BoxFuture, Callback, DefinitionBuilder, Dependency,
    DependencyKind, Factory, Instance, SCOPE_PROTOTYPE, SCOPE_SINGLETON, SyncCallbackFn, View,
    downcast, instance,
};
pub use error::BeansError;
pub use factory::{BeanFactoryPostProcessor, BeanPostProcessor, DefaultListableBeanFactory, Scope};
pub use provider::ObjectProvider;
pub use support::{BeanNameAware, DisposableBean, InitializingBean, IntoCallbackResult, block_on};
pub use ultrafast_core::BoxError;
