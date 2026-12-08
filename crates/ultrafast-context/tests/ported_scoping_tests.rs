//! Ported from `org.springframework.context.annotation.configuration.ScopingTests` (custom scope
//! semantics; the scoped-proxy cases are not applicable).
//!
//! Spring's `CustomScope` (returns the cached object until `createNewScope` is set) is a `Scope`
//! implementation registered with `builder().scope("my scope", ..)`; `@MyScope` on the `@Bean`
//! methods is `#[scope("my scope")]`.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::beans::Instance;
use ultrafast_context::{ApplicationContext, BeansError, Scope};
use ultrafast_macros::configuration;

const SCOPE: &str = "my scope";

#[derive(Default)]
pub struct CustomScope {
    create_new_scope: AtomicBool,
    beans: Mutex<HashMap<String, Instance>>,
}

impl Scope for CustomScope {
    fn get(
        &self,
        name: &str,
        create: &dyn Fn() -> Result<Instance, BeansError>,
    ) -> Result<Instance, BeansError> {
        let mut beans = self.beans.lock().unwrap();
        if self.create_new_scope.swap(false, Ordering::SeqCst) {
            beans.clear();
        }
        if let Some(b) = beans.get(name) {
            return Ok(b.clone());
        }
        let b = create()?;
        beans.insert(name.to_string(), b.clone());
        Ok(b)
    }

    fn remove(&self, name: &str) -> Option<Instance> {
        self.beans.lock().unwrap().remove(name)
    }
}

pub trait ITestBean: Send + Sync {
    fn name(&self) -> &str;
}

pub struct TestBean {
    pub name: String,
}

impl ITestBean for TestBean {
    fn name(&self) -> &str {
        &self.name
    }
}

#[configuration("config")]
pub struct ScopedConfigurationClass;

#[configuration]
impl ScopedConfigurationClass {
    #[bean]
    #[scope("my scope")]
    fn scoped_class(&self) -> TestBean {
        TestBean { name: "1".into() }
    }

    #[bean]
    #[scope("my scope")]
    fn scoped_interface(&self) -> Arc<dyn ITestBean> {
        Arc::new(TestBean { name: "1".into() })
    }
}

fn ctx() -> (ApplicationContext, Arc<CustomScope>) {
    let scope = Arc::new(CustomScope::default());
    let ctx = ApplicationContext::builder()
        .scope(SCOPE, scope.clone())
        .register::<ScopedConfigurationClass>()
        .refresh()
        .unwrap();
    (ctx, scope)
}

fn bean(ctx: &ApplicationContext, name: &str) -> Instance {
    ctx.get_bean_instance(name).unwrap()
}

fn same(a: &Instance, b: &Instance) -> bool {
    Arc::ptr_eq(a, b)
}

fn generic_test_scope(bean_name: &str) {
    let (ctx, custom_scope) = ctx();
    let bean1 = bean(&ctx, bean_name);
    let bean2 = bean(&ctx, bean_name);
    assert!(same(&bean2, &bean1), "scope is ignored");
    let bean3 = bean(&ctx, bean_name);
    assert!(same(&bean3, &bean1), "scope is ignored");
    // make the scope create a new object
    custom_scope.create_new_scope.store(true, Ordering::SeqCst);
    let new_bean1 = bean(&ctx, bean_name);
    assert!(!same(&new_bean1, &bean1), "scope is ignored");
    let same_bean1 = bean(&ctx, bean_name);
    assert!(same(&same_bean1, &new_bean1), "scope is ignored");
    custom_scope.create_new_scope.store(true, Ordering::SeqCst);
    let new_bean2 = bean(&ctx, bean_name);
    assert!(!same(&new_bean2, &new_bean1), "scope is ignored");
    custom_scope.create_new_scope.store(true, Ordering::SeqCst);
    let new_bean3 = bean(&ctx, bean_name);
    assert!(!same(&new_bean3, &new_bean2), "scope is ignored");
    ctx.close();
}

#[test]
fn scoping_tests__scope_on_classes() {
    generic_test_scope("scopedClass");
}

#[test]
fn scoping_tests__scope_on_interfaces() {
    generic_test_scope("scopedInterface");
}

#[test]
fn scoping_tests__same_scope_on_different_beans() {
    let (ctx, custom_scope) = ctx();
    let a = bean(&ctx, "scopedClass");
    let b = bean(&ctx, "scopedInterface");
    assert!(!same(&a, &b));
    custom_scope.create_new_scope.store(true, Ordering::SeqCst);
    let new_a = bean(&ctx, "scopedClass");
    let new_b = bean(&ctx, "scopedInterface");
    assert!(!same(&new_a, &new_b));
    assert!(!same(&a, &new_a));
    assert!(!same(&b, &new_b));
    ctx.close();
}
