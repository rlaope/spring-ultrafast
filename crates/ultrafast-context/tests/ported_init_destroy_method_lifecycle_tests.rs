//! Ported from `org.springframework.context.annotation.InitDestroyMethodLifecycleTests`.
//!
//! Spring's `beanDefinition.setInitMethodName("customInit")` / `setDestroyMethodName(..)` is
//! `#[component(init = "custom_init", destroy = "custom_destroy")]`; `@PostConstruct` /
//! `@PreDestroy` are `#[post_construct]` / `#[pre_destroy]` methods in a `#[component] impl`;
//! `InitializingBean` / `DisposableBean` are the traits of the same name. Java subclassing
//! (`CustomAnnotatedInitDestroyBean extends CustomInitializingDisposableBean`) is flattened into
//! one struct carrying every callback of the hierarchy. `beanFactory.destroySingletons()` is
//! `ctx.close()`.
#![allow(non_snake_case)]

use std::sync::Mutex;

use ultrafast_context::core::BoxError;
use ultrafast_context::{ApplicationContext, Component, DisposableBean, InitializingBean};
use ultrafast_macros::component;

#[derive(Default)]
pub struct Calls {
    init: Mutex<Vec<&'static str>>,
    destroy: Mutex<Vec<&'static str>>,
}

impl Calls {
    fn init(&self, s: &'static str) {
        self.init.lock().unwrap().push(s);
    }
    fn destroy(&self, s: &'static str) {
        self.destroy.lock().unwrap().push(s);
    }
}

trait HasCalls: Send + Sync + 'static {
    fn calls(&self) -> &Calls;
}

fn run<T: Component + HasCalls>(expected_init: &[&str], expected_destroy: &[&str]) {
    let ctx = ApplicationContext::builder()
        .register::<T>()
        .refresh()
        .unwrap();
    let bean = ctx.get_bean::<T>().unwrap();
    assert_eq!(
        *bean.calls().init.lock().unwrap(),
        expected_init,
        "init-methods"
    );
    ctx.close();
    assert_eq!(
        *bean.calls().destroy.lock().unwrap(),
        expected_destroy,
        "destroy-methods"
    );
}

// ---------------------------------------------------------------- InitDestroyBean

#[component(init = "init_method", destroy = "destroy_method")]
pub struct InitDestroyBean {
    #[default]
    calls: Calls,
}

impl InitDestroyBean {
    fn init_method(&self) {
        self.calls.init("initMethod");
    }
    fn destroy_method(&self) {
        self.calls.destroy("destroyMethod");
    }
}

impl HasCalls for InitDestroyBean {
    fn calls(&self) -> &Calls {
        &self.calls
    }
}

#[test]
fn init_destroy_method_lifecycle_tests__init_destroy_methods() {
    run::<InitDestroyBean>(&["initMethod"], &["destroyMethod"]);
}

// ---------------------------------------------------------------- CustomInitializingDisposableBean

#[component(init = "custom_init", destroy = "custom_destroy")]
pub struct CustomInitializingDisposableBean {
    #[default]
    calls: Calls,
}

impl CustomInitializingDisposableBean {
    fn custom_init(&self) {
        self.calls.init("customInit");
    }
    fn custom_destroy(&self) {
        self.calls.destroy("customDestroy");
    }
}

impl InitializingBean for CustomInitializingDisposableBean {
    fn after_properties_set(&self) -> Result<(), BoxError> {
        self.calls.init("afterPropertiesSet");
        Ok(())
    }
}

impl DisposableBean for CustomInitializingDisposableBean {
    fn destroy(&self) -> Result<(), BoxError> {
        self.calls.destroy("destroy");
        Ok(())
    }
}

impl HasCalls for CustomInitializingDisposableBean {
    fn calls(&self) -> &Calls {
        &self.calls
    }
}

#[test]
fn init_destroy_method_lifecycle_tests__initializing_disposable_interfaces() {
    run::<CustomInitializingDisposableBean>(
        &["afterPropertiesSet", "customInit"],
        &["destroy", "customDestroy"],
    );
}

// ---------------------------------------------------------------- CustomAnnotatedInitDestroyBean

#[component(init = "custom_init", destroy = "custom_destroy")]
pub struct CustomAnnotatedInitDestroyBean {
    #[default]
    calls: Calls,
}

#[component]
impl CustomAnnotatedInitDestroyBean {
    #[post_construct]
    fn post_construct(&self) {
        self.calls.init("postConstruct");
    }

    #[pre_destroy]
    fn pre_destroy(&self) {
        self.calls.destroy("preDestroy");
    }
}

impl CustomAnnotatedInitDestroyBean {
    fn custom_init(&self) {
        self.calls.init("customInit");
    }
    fn custom_destroy(&self) {
        self.calls.destroy("customDestroy");
    }
}

impl InitializingBean for CustomAnnotatedInitDestroyBean {
    fn after_properties_set(&self) -> Result<(), BoxError> {
        self.calls.init("afterPropertiesSet");
        Ok(())
    }
}

impl DisposableBean for CustomAnnotatedInitDestroyBean {
    fn destroy(&self) -> Result<(), BoxError> {
        self.calls.destroy("destroy");
        Ok(())
    }
}

impl HasCalls for CustomAnnotatedInitDestroyBean {
    fn calls(&self) -> &Calls {
        &self.calls
    }
}

#[test]
fn init_destroy_method_lifecycle_tests__jakarta_annotations() {
    run::<CustomAnnotatedInitDestroyBean>(
        &["postConstruct", "afterPropertiesSet", "customInit"],
        &["preDestroy", "destroy", "customDestroy"],
    );
}

// ---------------------------------------------------------------- private annotated methods

/// Spring's `CustomAnnotatedPrivateInitDestroyBean`: private `@PostConstruct customInit1` /
/// `@PreDestroy customDestroy1`, with init/destroy method names equal to those (so the custom
/// callbacks are not invoked a second time).
#[component]
pub struct CustomAnnotatedPrivateInitDestroyBean {
    #[default]
    calls: Calls,
}

#[component]
impl CustomAnnotatedPrivateInitDestroyBean {
    #[post_construct]
    fn custom_init1(&self) {
        self.calls.init("@PostConstruct.privateCustomInit1");
    }

    #[pre_destroy]
    fn custom_destroy1(&self) {
        self.calls.destroy("@PreDestroy.privateCustomDestroy1");
    }
}

impl InitializingBean for CustomAnnotatedPrivateInitDestroyBean {
    fn after_properties_set(&self) -> Result<(), BoxError> {
        self.calls.init("afterPropertiesSet");
        Ok(())
    }
}

impl DisposableBean for CustomAnnotatedPrivateInitDestroyBean {
    fn destroy(&self) -> Result<(), BoxError> {
        self.calls.destroy("destroy");
        Ok(())
    }
}

impl HasCalls for CustomAnnotatedPrivateInitDestroyBean {
    fn calls(&self) -> &Calls {
        &self.calls
    }
}

#[test]
fn init_destroy_method_lifecycle_tests__jakarta_annotations_with_custom_private_init_destroy_methods()
 {
    run::<CustomAnnotatedPrivateInitDestroyBean>(
        &["@PostConstruct.privateCustomInit1", "afterPropertiesSet"],
        &["@PreDestroy.privateCustomDestroy1", "destroy"],
    );
}
