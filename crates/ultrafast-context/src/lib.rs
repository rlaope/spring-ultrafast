//! Replaces Spring Framework's `spring-context` module.
//!
//! The `ApplicationContext`: compile-time component registration (`#[component]` and friends
//! submit to an `inventory` registry instead of classpath scanning), `@Configuration`/`@Bean`,
//! lifecycle callbacks, `SmartLifecycle` start/stop ordering and graceful shutdown on
//! SIGINT/SIGTERM. Design: `crates/ultrafast-context/DESIGN.md`.

mod context;
mod lifecycle;
mod registry;

pub use context::{ApplicationContext, ApplicationContextBuilder, ContextError};
pub use lifecycle::{Lifecycle, LifecycleRegistration, SmartLifecycle};
pub use registry::{
    Application, ApplicationContextInitializer, Component, ComponentRegistration,
    InitializerRegistration, run,
};

pub use ultrafast_beans as beans;
pub use ultrafast_beans::{
    BeanDefinition, BeanFactoryPostProcessor, BeanNameAware, BeanPostProcessor, BeansError,
    DefaultListableBeanFactory, DisposableBean, InitializingBean, ObjectProvider, Scope,
};
pub use ultrafast_core as core;
pub use ultrafast_core::{Order, Ordered, PriorityOrdered};

/// Support items used by `ultrafast-macros` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use crate::lifecycle::{
        LifecycleFallback, LifecycleProbe, LifecycleSpecific, SmartLifecycleSpecific,
    };
    pub use inventory;
    pub use ultrafast_beans::spec::*;
    pub use ultrafast_beans::{
        BeanDefinition, BeansError, Callback, DefaultListableBeanFactory, Dependency,
        IntoCallbackResult, View, instance,
    };
    pub use ultrafast_core::{BoxError, Order};
}
