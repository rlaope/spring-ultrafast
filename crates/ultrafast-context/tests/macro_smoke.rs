//! End-to-end checks of the attribute macros against a real context (not Spring ports).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::{
    ApplicationContext, BeansError, InitializingBean, ObjectProvider, Ordered,
};
use ultrafast_macros::{application, component, configuration, service};

pub trait Greeter: Send + Sync {
    fn greet(&self) -> String;
}

#[component(provides(dyn Greeter))]
#[primary]
pub struct English;

impl Greeter for English {
    fn greet(&self) -> String {
        "hello".into()
    }
}

#[component("french", provides(dyn Greeter))]
pub struct French;

impl Greeter for French {
    fn greet(&self) -> String {
        "bonjour".into()
    }
}

pub static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[service]
pub struct GreetingService {
    greeter: Arc<dyn Greeter>,
    #[qualifier("french")]
    french: Arc<dyn Greeter>,
    all: Vec<Arc<dyn Greeter>>,
    missing: Option<Arc<Unregistered>>,
    lazy_self: ObjectProvider<GreetingService>,
    counter: AtomicUsize,
}

pub struct Unregistered;

#[component]
impl GreetingService {
    #[post_construct]
    fn init(&self) {
        EVENTS.lock().unwrap().push("post_construct".into());
    }

    #[pre_destroy]
    async fn shutdown(&self) -> Result<(), std::io::Error> {
        EVENTS.lock().unwrap().push("pre_destroy".into());
        Ok(())
    }
}

impl InitializingBean for GreetingService {
    fn after_properties_set(&self) -> Result<(), ultrafast_context::core::BoxError> {
        EVENTS.lock().unwrap().push("after_properties_set".into());
        Ok(())
    }
}

pub struct Clock(pub u64);

#[configuration]
pub struct AppConfig;

#[configuration]
impl AppConfig {
    #[bean]
    fn clock(&self) -> Clock {
        Clock(42)
    }

    #[bean("orderedGreeter")]
    fn ordered(&self, clock: Arc<Clock>) -> Arc<Ordered1> {
        Arc::new(Ordered1(clock.0))
    }
}

pub struct Ordered1(pub u64);

impl Ordered for Ordered1 {
    fn get_order(&self) -> i32 {
        1
    }
}

#[application]
pub struct App;

static SERIAL: Mutex<()> = Mutex::new(());

fn ctx() -> ApplicationContext {
    ApplicationContext::builder()
        .application::<App>()
        .refresh()
        .unwrap()
}

#[test]
fn injection_by_type_qualifier_collection_optional_and_lifecycle() {
    let _g = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let ctx = ctx();
    let svc = ctx.get_bean::<GreetingService>().unwrap();
    assert_eq!(svc.greeter.greet(), "hello");
    assert_eq!(svc.french.greet(), "bonjour");
    assert_eq!(svc.all.len(), 2);
    assert!(svc.missing.is_none());
    assert!(Arc::ptr_eq(&svc.lazy_self.get_object().unwrap(), &svc));
    assert_eq!(svc.counter.load(Ordering::SeqCst), 0);
    assert_eq!(ctx.get_bean::<Clock>().unwrap().0, 42);
    assert_eq!(
        ctx.get_bean_named::<Ordered1>("orderedGreeter").unwrap().0,
        42
    );
    assert_eq!(
        ctx.get_bean_names_for_annotation("service"),
        vec!["greetingService"]
    );
    ctx.close();
    assert_eq!(
        *EVENTS.lock().unwrap(),
        vec!["post_construct", "after_properties_set", "pre_destroy"]
    );
}

#[test]
fn closed_context_rejects_lookups() {
    let _g = SERIAL.lock().unwrap();
    let ctx = ctx();
    ctx.close();
    assert!(matches!(
        ctx.get_bean::<Clock>(),
        Err(BeansError::IllegalState(_))
    ));
}

pub mod scoped {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ultrafast_macros::component;

    pub static CREATED: AtomicUsize = AtomicUsize::new(0);

    #[component]
    #[scope("prototype")]
    pub struct Proto {
        #[default(CREATED.fetch_add(1, Ordering::SeqCst))]
        pub id: usize,
    }

    #[component]
    #[lazy]
    pub struct LazyOne;

    pub trait Step: Send + Sync {
        fn name(&self) -> &'static str;
    }

    #[component(provides(dyn Step))]
    #[order(2)]
    pub struct Second;
    impl Step for Second {
        fn name(&self) -> &'static str {
            "second"
        }
    }

    #[component(provides(dyn Step))]
    #[order(1)]
    #[depends_on("lazyOne")]
    pub struct First;
    impl Step for First {
        fn name(&self) -> &'static str {
            "first"
        }
    }

    #[component]
    pub struct Pipeline {
        pub steps: Vec<Arc<dyn Step>>,
    }

    #[component]
    pub struct AsyncInit {
        #[default]
        pub ready: std::sync::atomic::AtomicBool,
    }

    #[component]
    impl AsyncInit {
        #[post_construct]
        async fn warm_up(&self) {
            tokio_sleep().await;
            self.ready.store(true, Ordering::SeqCst);
        }
    }

    async fn tokio_sleep() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[test]
fn scope_lazy_order_depends_on_and_async_init() {
    use scoped::*;
    let _g = SERIAL.lock().unwrap();
    let ctx = ApplicationContext::builder()
        .scan(concat!(module_path!(), "::scoped"))
        .refresh()
        .unwrap();
    let a = ctx.get_bean::<Proto>().unwrap();
    let b = ctx.get_bean::<Proto>().unwrap();
    assert!(!Arc::ptr_eq(&a, &b));
    assert_ne!(a.id, b.id);
    let names: Vec<_> = ctx
        .get_bean::<Pipeline>()
        .unwrap()
        .steps
        .iter()
        .map(|s| s.name())
        .collect();
    assert_eq!(names, vec!["first", "second"]);
    // depends_on forced the lazy bean to be created before `first`.
    assert!(ctx.bean_factory().contains_singleton("lazyOne"));
    assert!(
        ctx.get_bean::<AsyncInit>()
            .unwrap()
            .ready
            .load(Ordering::SeqCst)
    );
    ctx.close();
}

#[tokio::test(flavor = "multi_thread")]
async fn refresh_async_runs_async_post_construct_on_the_runtime() {
    let ctx = ApplicationContext::builder()
        .scan(concat!(module_path!(), "::scoped"))
        .refresh_async()
        .await
        .unwrap();
    assert!(
        ctx.get_bean::<scoped::AsyncInit>()
            .unwrap()
            .ready
            .load(Ordering::SeqCst)
    );
    ctx.close_async().await;
}
