//! Ported from `org.springframework.context.support.ApplicationContextLifecycleTests` and
//! `org.springframework.context.annotation.PrimitiveBeanLookupAndAutowiringTests`.
//!
//! `lifecycleTests.xml` (bean4 and bean3 depend on bean2, bean2 on bean1) becomes four
//! definitions with `depends_on`; `LifecycleTestBean` / `SmartLifecycleTestBean` record a global
//! start/stop counter. The XML `ProxyFactoryBean` around bean2 is omitted (no runtime proxies).
//! Java primitive beans (`boolean`, `int`) are `bool` / `i32` beans.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::core::BoxError;
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, ContextRefreshedEvent,
    Lifecycle, LifecycleRegistration, SmartLifecycle,
};
use ultrafast_macros::{component, configuration};

#[derive(Default)]
pub struct LifecycleTestBean {
    counter: Arc<AtomicUsize>,
    running: AtomicBool,
    start_order: AtomicUsize,
    stop_order: AtomicUsize,
}

impl LifecycleTestBean {
    fn start_order(&self) -> usize {
        self.start_order.load(Ordering::SeqCst)
    }
    fn stop_order(&self) -> usize {
        self.stop_order.load(Ordering::SeqCst)
    }
}

impl Lifecycle for LifecycleTestBean {
    fn start(&self) -> Result<(), BoxError> {
        let n = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
        self.start_order.store(n, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), BoxError> {
        let n = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
        self.stop_order.store(n, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl SmartLifecycle for LifecycleTestBean {}

type Created = Arc<Mutex<HashMap<&'static str, Arc<LifecycleTestBean>>>>;

/// The four beans of `lifecycleTests.xml` / `smartLifecycleTests.xml`, in XML order. Every
/// created instance is also recorded in `created` (by bean name).
fn lifecycle_beans_recording(
    mut b: ApplicationContextBuilder,
    smart: bool,
    created: &Created,
) -> ApplicationContextBuilder {
    let counter = Arc::new(AtomicUsize::new(0));
    for (name, dep) in [
        ("bean4", Some("bean2")),
        ("bean3", Some("bean2")),
        ("bean1", None),
        ("bean2", Some("bean1")),
    ] {
        let c = counter.clone();
        let rec = created.clone();
        let mut d = BeanDefinition::builder::<LifecycleTestBean>(name).supplier(move || {
            let bean = Arc::new(LifecycleTestBean {
                counter: c.clone(),
                ..LifecycleTestBean::default()
            });
            rec.lock().unwrap().insert(name, bean.clone());
            bean
        });
        if let Some(dep) = dep {
            d = d.depends_on(dep);
        }
        let mut def = d.build();
        let reg = if smart {
            LifecycleRegistration::smart::<LifecycleTestBean>()
        } else {
            LifecycleRegistration::plain::<LifecycleTestBean>()
        };
        reg.attach(&mut def);
        b = b.register_definition(def);
    }
    b
}

fn lifecycle_beans(b: ApplicationContextBuilder, smart: bool) -> ApplicationContextBuilder {
    lifecycle_beans_recording(b, smart, &Created::default())
}

fn beans(ctx: &ApplicationContext) -> [Arc<LifecycleTestBean>; 4] {
    ["bean1", "bean2", "bean3", "bean4"].map(|n| {
        ctx.bean_factory()
            .get_bean_named::<LifecycleTestBean>(n)
            .unwrap()
    })
}

fn assert_stop_order(b: &[Arc<LifecycleTestBean>; 4]) {
    for x in b {
        assert!(x.stop_order() > 0, "bean was not stopped");
    }
    let [b1, b2, b3, b4] = b;
    assert!(
        b2.stop_order() < b1.stop_order(),
        "dependent bean must stop before the bean it depends on"
    );
    assert!(
        b3.stop_order() < b2.stop_order(),
        "dependent bean must stop before the bean it depends on"
    );
    assert!(
        b4.stop_order() < b2.stop_order(),
        "dependent bean must stop before the bean it depends on"
    );
}

fn plain_context() -> ApplicationContext {
    lifecycle_beans(ApplicationContext::builder(), false)
        .refresh()
        .unwrap()
}

#[test]
fn application_context_lifecycle_tests__beans_start() {
    let context = plain_context();
    context.start().unwrap();
    for b in beans(&context) {
        assert!(b.is_running(), "bean was not started");
    }
    context.close();
}

#[test]
fn application_context_lifecycle_tests__beans_stop() {
    let context = plain_context();
    context.start().unwrap();
    let b = beans(&context);
    for x in &b {
        assert!(x.is_running(), "bean was not started");
    }
    context.stop();
    for x in &b {
        assert!(!x.is_running(), "bean was not stopped");
    }
    context.close();
}

#[test]
fn application_context_lifecycle_tests__start_order() {
    let context = plain_context();
    context.start().unwrap();
    let [b1, b2, b3, b4] = beans(&context);
    for x in [&b1, &b2, &b3, &b4] {
        assert!(x.start_order() > 0, "bean was not started");
    }
    assert!(
        b2.start_order() > b1.start_order(),
        "dependent bean must start after the bean it depends on"
    );
    assert!(
        b3.start_order() > b2.start_order(),
        "dependent bean must start after the bean it depends on"
    );
    assert!(
        b4.start_order() > b2.start_order(),
        "dependent bean must start after the bean it depends on"
    );
    context.close();
}

#[test]
fn application_context_lifecycle_tests__stop_order() {
    let context = plain_context();
    context.start().unwrap();
    context.stop();
    assert_stop_order(&beans(&context));
    context.close();
}

#[test]
fn application_context_lifecycle_tests__auto_startup() {
    let context = lifecycle_beans(ApplicationContext::builder(), true)
        .refresh()
        .unwrap();
    let b = beans(&context);
    context.close();
    assert_stop_order(&b);
}

/// Spring's `FailingContextRefreshedListener`: throws on `ContextRefreshedEvent`.
#[component]
pub struct FailingContextRefreshedListener;

#[component]
impl FailingContextRefreshedListener {
    #[event_listener]
    fn on_refresh(&self, _event: &ContextRefreshedEvent) -> Result<(), BoxError> {
        Err("IllegalStateException".into())
    }
}

#[test]
fn application_context_lifecycle_tests__cancelled_refresh() {
    let created = Created::default();
    let err = lifecycle_beans_recording(ApplicationContext::builder(), true, &created)
        .register::<FailingContextRefreshedListener>()
        .refresh()
        .expect_err("refresh must fail");
    assert!(err.to_string().contains("IllegalStateException"), "{err}");
    let c = created.lock().unwrap();
    let b = ["bean1", "bean2", "bean3", "bean4"].map(|n| c[n].clone());
    assert_stop_order(&b);
}

// ---------------------------------------------------------------- primitive beans

#[configuration]
pub struct PrimitiveConfig;

#[configuration]
impl PrimitiveConfig {
    #[bean]
    fn b() -> bool {
        true
    }

    #[bean]
    fn i() -> i32 {
        42
    }
}

#[component]
pub struct AutowiredComponent {
    pub b: Arc<bool>,
    pub i: Arc<i32>,
}

fn primitive_ctx(with_component: bool) -> ApplicationContext {
    let mut b = ApplicationContext::builder().register::<PrimitiveConfig>();
    if with_component {
        b = b.register::<AutowiredComponent>();
    }
    b.refresh().unwrap()
}

#[test]
fn primitive_bean_lookup_and_autowiring_tests__primitive_lookup_by_name() {
    let ctx = primitive_ctx(false);
    assert!(*ctx.get_bean_named::<bool>("b").unwrap());
    assert_eq!(*ctx.get_bean_named::<i32>("i").unwrap(), 42);
    ctx.close();
}

#[test]
fn primitive_bean_lookup_and_autowiring_tests__primitive_lookup_by_type() {
    let ctx = primitive_ctx(false);
    assert!(*ctx.get_bean::<bool>().unwrap());
    assert_eq!(*ctx.get_bean::<i32>().unwrap(), 42);
    ctx.close();
}

#[test]
fn primitive_bean_lookup_and_autowiring_tests__primitive_autowired_injection() {
    let ctx = primitive_ctx(true);
    let c = ctx.get_bean::<AutowiredComponent>().unwrap();
    assert!(*c.b);
    assert_eq!(*c.i, 42);
    ctx.close();
}
