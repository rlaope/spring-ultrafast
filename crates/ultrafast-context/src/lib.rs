//! Replaces Spring Framework's `spring-context` module.
//!
//! The `ApplicationContext`: compile-time component registration (`#[component]` and friends
//! submit to an `inventory` registry instead of classpath scanning), `@Configuration`/`@Bean`,
//! lifecycle callbacks, `SmartLifecycle` start/stop ordering, graceful shutdown on
//! SIGINT/SIGTERM, the `Environment` (`#[value]`, `#[profile]`, `#[configuration_properties]`)
//! and application events (`#[event_listener]`, `ContextRefreshedEvent`, ...).
//! Design: `crates/ultrafast-context/DESIGN.md`.

mod context;
mod env;
mod event;
mod lifecycle;
mod registry;

pub use context::{ApplicationContext, ApplicationContextBuilder, ContextError};
pub use env::{ProfileCondition, environment_for};
pub use event::{
    ApplicationListener, ContextClosedEvent, ContextRefreshedEvent, ContextStartedEvent,
    ContextStoppedEvent, ErrorHandler, EventListenerError, EventListenerMethods, EventObject,
    ListenerFuture, ListenerMethod, SimpleApplicationEventMulticaster, TaskExecutor,
};
pub use lifecycle::{Lifecycle, LifecycleRegistration, SmartLifecycle};
pub use registry::{
    Application, ApplicationContextInitializer, Component, ComponentRegistration,
    InitializerRegistration, run, run_with_args,
};

pub use ultrafast_beans as beans;
pub use ultrafast_beans::{
    BeanDefinition, BeanFactoryPostProcessor, BeanNameAware, BeanPostProcessor, BeansError,
    DefaultListableBeanFactory, DisposableBean, InitializingBean, ObjectProvider, Scope,
};
pub use ultrafast_core as core;
pub use ultrafast_core::{
    EnvError, Environment, MapPropertySource, Order, Ordered, PriorityOrdered, Profiles,
    PropertySource, StandardEnvironment,
};

/// Support items used by `ultrafast-macros` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use crate::env::{bind_properties, resolve_value, resolve_value_opt, resolve_value_vec};
    pub use crate::event::{
        EventListenerMethodsProvider, ListenerMethodsFallback, ListenerMethodsSpecific,
        ListenerProbe,
    };
    pub use crate::lifecycle::{
        LifecycleFallback, LifecycleProbe, LifecycleSpecific, SmartLifecycleSpecific,
    };
    pub use inventory;
    pub use serde;
    pub use ultrafast_beans::spec::*;
    pub use ultrafast_beans::{
        BeanDefinition, BeansError, Callback, DefaultListableBeanFactory, Dependency,
        IntoCallbackResult, View, instance,
    };
    pub use ultrafast_core::{BoxError, Order};
}
