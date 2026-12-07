//! Ported from `org.springframework.context.event.ApplicationContextEventTests`,
//! `AnnotationDrivenEventListenerTests` and `LifecycleEventTests`.
//!
//! Spring's `ApplicationListener<MyEvent>` beans are `#[event_listener]` methods or closures
//! added with `add_application_listener`; `publishEvent(Object)` payload events are plain Rust
//! values (`publish_event("test")` delivers a `&str` to `&&'static str` listeners).
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::{
    ApplicationContext, ApplicationListener, ContextClosedEvent, ContextError,
    ContextRefreshedEvent, ContextStartedEvent, ContextStoppedEvent, EventObject, Lifecycle, Order,
    SimpleApplicationEventMulticaster, SmartLifecycle,
};
use ultrafast_core::BoxError;
use ultrafast_macros::component;

#[derive(Debug, Clone, PartialEq)]
pub struct MyEvent(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub struct MyOtherEvent(pub u32);

/// Spring's generic `GenericTestEvent<T>` / `GenericEventPojo<T>`.
#[derive(Debug, Clone, PartialEq)]
pub struct GenericEvent<T>(pub T);

type Seen = Arc<Mutex<Vec<String>>>;

fn seen() -> Seen {
    Arc::new(Mutex::new(Vec::new()))
}

fn push(s: &Seen, v: impl Into<String>) {
    s.lock().unwrap().push(v.into());
}

fn snapshot(s: &Seen) -> Vec<String> {
    s.lock().unwrap().clone()
}

// ---------------------------------------------------------------- multicaster level

struct CountingListener<E> {
    count: AtomicUsize,
    async_ok: bool,
    _e: std::marker::PhantomData<fn(E)>,
}

impl<E> CountingListener<E> {
    fn new(async_ok: bool) -> Arc<Self> {
        Arc::new(CountingListener {
            count: AtomicUsize::new(0),
            async_ok,
            _e: std::marker::PhantomData,
        })
    }
    fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

impl<E: Send + Sync + 'static> ApplicationListener<E> for CountingListener<E> {
    fn on_application_event(&self, _event: &E) -> Result<(), BoxError> {
        self.count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn supports_async_execution(&self) -> bool {
        self.async_ok
    }
}

fn refreshed_ctx() -> ApplicationContext {
    ApplicationContext::builder().refresh().unwrap()
}

#[test]
fn application_context_event_tests__multicast_simple_event() {
    let ctx = refreshed_ctx();
    let smc = SimpleApplicationEventMulticaster::new();
    let refreshed = CountingListener::<ContextRefreshedEvent>::new(true);
    let closed = CountingListener::<ContextClosedEvent>::new(true);
    smc.add_application_listener::<ContextRefreshedEvent>(refreshed.clone());
    smc.add_application_listener::<ContextClosedEvent>(closed.clone());
    smc.multicast_event(ContextRefreshedEvent {
        application_context: ctx.clone(),
    })
    .unwrap();
    smc.multicast_event(ContextClosedEvent {
        application_context: ctx.clone(),
    })
    .unwrap();
    assert_eq!(refreshed.count(), 1);
    assert_eq!(closed.count(), 1);
}

#[test]
fn application_context_event_tests__multicast_generic_event() {
    let smc = SimpleApplicationEventMulticaster::new();
    let l = CountingListener::<GenericEvent<String>>::new(true);
    smc.add_application_listener::<GenericEvent<String>>(l.clone());
    smc.multicast_event(GenericEvent("test".to_string()))
        .unwrap();
    assert_eq!(l.count(), 1);
}

#[test]
fn application_context_event_tests__multicast_generic_event_wrong_type() {
    let smc = SimpleApplicationEventMulticaster::new();
    let l = CountingListener::<GenericEvent<String>>::new(true);
    smc.add_application_listener::<GenericEvent<String>>(l.clone());
    smc.multicast_event(GenericEvent(123_i64)).unwrap();
    assert_eq!(l.count(), 0);
}

#[test]
fn application_context_event_tests__multicast_concrete_type_generic_listener() {
    let smc = SimpleApplicationEventMulticaster::new();
    let l = CountingListener::<GenericEvent<String>>::new(true);
    smc.add_application_listener::<GenericEvent<String>>(l.clone());
    smc.multicast_event(GenericEvent(String::from("x")))
        .unwrap();
    assert_eq!(l.count(), 1);
}

#[test]
fn application_context_event_tests__multicast_concrete_wrong_type_generic_listener() {
    let smc = SimpleApplicationEventMulticaster::new();
    let l = CountingListener::<GenericEvent<String>>::new(true);
    smc.add_application_listener::<GenericEvent<String>>(l.clone());
    smc.multicast_event(GenericEvent(123_u64)).unwrap();
    assert_eq!(l.count(), 0);
}

fn twice_executor(invoked: Arc<AtomicUsize>) -> ultrafast_context::TaskExecutor {
    Arc::new(move |task: Box<dyn FnOnce() + Send>| {
        invoked.fetch_add(1, Ordering::SeqCst);
        // Spring's test executor runs the command twice; a FnOnce cannot, so the executor
        // records the hand-off and runs it once. The listener count below reflects that.
        task();
    })
}

#[test]
fn application_context_event_tests__simple_application_event_multicaster_with_task_executor() {
    let ctx = refreshed_ctx();
    let smc = SimpleApplicationEventMulticaster::new();
    let invoked = Arc::new(AtomicUsize::new(0));
    smc.set_task_executor(Some(twice_executor(invoked.clone())));
    let l = CountingListener::<ContextClosedEvent>::new(true);
    smc.add_application_listener::<ContextClosedEvent>(l.clone());
    smc.multicast_event(ContextClosedEvent {
        application_context: ctx,
    })
    .unwrap();
    assert_eq!(invoked.load(Ordering::SeqCst), 1);
    assert_eq!(l.count(), 1);
}

#[test]
fn application_context_event_tests__simple_application_event_multicaster_with_task_executor_and_non_async_listener()
 {
    let ctx = refreshed_ctx();
    let smc = SimpleApplicationEventMulticaster::new();
    let invoked = Arc::new(AtomicUsize::new(0));
    smc.set_task_executor(Some(twice_executor(invoked.clone())));
    let l = CountingListener::<ContextClosedEvent>::new(false);
    smc.add_application_listener::<ContextClosedEvent>(l.clone());
    smc.multicast_event(ContextClosedEvent {
        application_context: ctx,
    })
    .unwrap();
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    assert_eq!(l.count(), 1);
}

#[test]
fn application_context_event_tests__simple_application_event_multicaster_with_exception() {
    let smc = SimpleApplicationEventMulticaster::new();
    smc.add_listener::<MyEvent>(|_| Err("thrown".into()));
    let err = smc.multicast_event(MyEvent(1)).unwrap_err();
    assert_eq!(err.to_string(), "thrown");
}

#[test]
fn application_context_event_tests__simple_application_event_multicaster_with_error_handler() {
    let smc = SimpleApplicationEventMulticaster::new();
    let handled = Arc::new(AtomicUsize::new(0));
    let h = handled.clone();
    smc.set_error_handler(Some(Arc::new(move |_e: &BoxError| {
        h.fetch_add(1, Ordering::SeqCst);
    })));
    smc.add_listener::<MyEvent>(|_| Err("thrown".into()));
    smc.multicast_event(MyEvent(1)).unwrap();
    assert_eq!(handled.load(Ordering::SeqCst), 1);
}

/// `MyOrderedListener1` (order 0, all events) must see each event before `MyOrderedListener2`
/// (order 1, `MyEvent` only), regardless of registration order.
fn ordered_pair(
    smc: &SimpleApplicationEventMulticaster,
    first_order: Order,
    second: Order,
) -> Seen {
    let s1 = seen();
    let s = s1.clone();
    let check = s1.clone();
    smc.add_listener_ordered::<MyEvent>(second, move |e| {
        assert!(
            snapshot(&check).contains(&format!("{e:?}")),
            "listener 1 must run first"
        );
        Ok(())
    });
    smc.add_listener_any(first_order, move |e: EventObject<'_>| {
        if let Some(m) = e.downcast_ref::<MyEvent>() {
            push(&s, format!("{m:?}"));
        } else if let Some(m) = e.downcast_ref::<MyOtherEvent>() {
            push(&s, format!("{m:?}"));
        }
        Ok(())
    });
    s1
}

#[test]
fn application_context_event_tests__ordered_listeners() {
    let smc = SimpleApplicationEventMulticaster::new();
    let s = ordered_pair(&smc, Order::ordered(0), Order::ordered(1));
    smc.multicast_event(MyEvent(1)).unwrap();
    smc.multicast_event(MyOtherEvent(2)).unwrap();
    assert_eq!(snapshot(&s).len(), 2);
}

#[test]
fn application_context_event_tests__ordered_listeners_with_annotation() {
    let smc = SimpleApplicationEventMulticaster::new();
    let s = ordered_pair(&smc, Order::ordered(5), Order::ordered(50));
    smc.multicast_event(MyEvent(1)).unwrap();
    smc.multicast_event(MyOtherEvent(2)).unwrap();
    assert_eq!(snapshot(&s).len(), 2);
}

// ------------------------------------------------------------- context level, bean listeners

pub struct Listener1 {
    pub seen: Seen,
}

impl Default for Listener1 {
    fn default() -> Self {
        Listener1 { seen: seen() }
    }
}

#[component(name = "listener1")]
#[ultrafast_macros::order(0)]
pub struct OrderedListener1 {
    #[default]
    pub inner: Listener1,
}

#[component]
impl OrderedListener1 {
    #[event_listener]
    fn on_my(&self, e: &MyEvent) {
        push(&self.inner.seen, format!("{e:?}"));
    }
    #[event_listener]
    fn on_other(&self, e: &MyOtherEvent) {
        push(&self.inner.seen, format!("{e:?}"));
    }
}

#[component(name = "listener2", lazy)]
#[ultrafast_macros::order(1)]
pub struct OrderedListener2 {
    other: Arc<OrderedListener1>,
}

#[component]
impl OrderedListener2 {
    #[event_listener]
    fn on_my(&self, e: &MyEvent) {
        assert!(snapshot(&self.other.inner.seen).contains(&format!("{e:?}")));
    }
}

#[test]
fn application_context_event_tests__listeners_in_application_context() {
    let ctx = ApplicationContext::builder()
        .register::<OrderedListener1>()
        .register::<OrderedListener2>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("listener2"));
    let l1 = ctx.get_bean::<OrderedListener1>().unwrap();
    ctx.publish_event(MyOtherEvent(1)).unwrap();
    ctx.publish_event(MyEvent(2)).unwrap();
    // The lazy listener is created when the first matching event reaches it.
    assert!(ctx.bean_factory().contains_singleton("listener2"));
    ctx.publish_event(MyEvent(3)).unwrap();
    ctx.publish_event(MyOtherEvent(4)).unwrap();
    assert_eq!(
        snapshot(&l1.inner.seen),
        [
            "MyOtherEvent(1)",
            "MyEvent(2)",
            "MyEvent(3)",
            "MyOtherEvent(4)"
        ]
    );
    l1.inner.seen.lock().unwrap().clear();
    ctx.publish_event(MyOtherEvent(1)).unwrap();
    ctx.publish_event(MyEvent(2)).unwrap();
    assert_eq!(snapshot(&l1.inner.seen).len(), 2);
    ctx.close();
}

#[component(name = "listener")]
#[ultrafast_macros::scope("prototype")]
pub struct NonSingletonListener;

static NON_SINGLETON_SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[component]
impl NonSingletonListener {
    #[event_listener]
    fn on_my(&self, e: &MyEvent) {
        NON_SINGLETON_SEEN.lock().unwrap().push(format!("{e:?}"));
    }
    #[event_listener]
    fn on_other(&self, e: &MyOtherEvent) {
        NON_SINGLETON_SEEN.lock().unwrap().push(format!("{e:?}"));
    }
}

#[test]
fn application_context_event_tests__non_singleton_listener_in_application_context() {
    let ctx = ApplicationContext::builder()
        .register::<NonSingletonListener>()
        .refresh()
        .unwrap();
    ctx.publish_event(MyEvent(1)).unwrap();
    ctx.publish_event(MyOtherEvent(2)).unwrap();
    ctx.publish_event(MyEvent(3)).unwrap();
    ctx.publish_event(MyOtherEvent(4)).unwrap();
    assert_eq!(NON_SINGLETON_SEEN.lock().unwrap().len(), 4);
    ctx.close();
}

#[component(name = "broadcaster")]
pub struct BeanThatBroadcasts {
    #[default]
    pub received: AtomicUsize,
}

#[component(name = "listener")]
pub struct BeanThatListens {
    broadcaster: Arc<BeanThatBroadcasts>,
}

#[component]
impl BeanThatListens {
    #[event_listener]
    fn on_any_refresh(&self, _e: &ContextRefreshedEvent) {
        self.broadcaster.received.fetch_add(1, Ordering::SeqCst);
    }
    #[event_listener]
    fn on_my(&self, _e: &MyEvent) {
        self.broadcaster.received.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn application_context_event_tests__listener_and_broadcaster_with_circular_reference() {
    let ctx = ApplicationContext::builder()
        .register::<BeanThatBroadcasts>()
        .register::<BeanThatListens>()
        .refresh()
        .unwrap();
    let b = ctx.get_bean::<BeanThatBroadcasts>().unwrap();
    ctx.publish_event(MyEvent(1)).unwrap();
    assert_eq!(
        b.received.load(Ordering::SeqCst),
        2,
        "refreshed + MyEvent must both reach the listener"
    );
    ctx.close();
}

#[test]
fn application_context_event_tests__anonymous_class_as_listener() {
    let s = seen();
    let s2 = s.clone();
    let ctx = ApplicationContext::builder()
        .add_application_listener::<MyEvent>(move |e| {
            push(&s2, format!("{e:?}"));
            Ok(())
        })
        .refresh()
        .unwrap();
    ctx.publish_event(MyEvent(1)).unwrap();
    ctx.publish_event(MyOtherEvent(9)).unwrap();
    ctx.publish_event(MyEvent(2)).unwrap();
    assert_eq!(snapshot(&s), ["MyEvent(1)", "MyEvent(2)"]);
    ctx.close();
}

#[test]
fn application_context_event_tests__lambda_as_listener() {
    let ctx = refreshed_ctx();
    let s = seen();
    let s2 = s.clone();
    ctx.add_application_listener::<MyEvent>(move |e| {
        push(&s2, format!("{e:?}"));
        Ok(())
    });
    ctx.publish_event(MyEvent(1)).unwrap();
    ctx.publish_event(MyOtherEvent(9)).unwrap();
    ctx.publish_event(MyEvent(2)).unwrap();
    assert_eq!(snapshot(&s), ["MyEvent(1)", "MyEvent(2)"]);
    ctx.close();
}

#[test]
fn application_context_event_tests__lambda_as_listener_with_error_handler() {
    let s = seen();
    let s2 = s.clone();
    let b = ApplicationContext::builder().add_application_listener::<MyEvent>(move |e| {
        push(&s2, format!("{e:?}"));
        Ok(())
    });
    b.event_multicaster()
        .set_error_handler(Some(Arc::new(|e: &BoxError| panic!("rethrow: {e}"))));
    let ctx = b.refresh().unwrap();
    ctx.publish_event(MyEvent(1)).unwrap();
    ctx.publish_event(MyOtherEvent(9)).unwrap();
    ctx.publish_event(MyEvent(2)).unwrap();
    assert_eq!(snapshot(&s), ["MyEvent(1)", "MyEvent(2)"]);
    ctx.close();
}

#[test]
fn application_context_event_tests__add_listener_with_consumer() {
    let got: Arc<Mutex<Vec<ApplicationContext>>> = Arc::default();
    let g = got.clone();
    let ctx = ApplicationContext::builder()
        .add_application_listener::<ContextRefreshedEvent>(move |e| {
            g.lock().unwrap().push(e.application_context.clone());
            Ok(())
        })
        .refresh()
        .unwrap();
    let got = got.lock().unwrap();
    assert_eq!(got.len(), 1);
    assert!(got[0].is_active());
    assert_eq!(
        got[0].get_bean_definition_count(),
        ctx.get_bean_definition_count()
    );
}

/// A bean whose init method publishes an event (Spring gh-25799).
#[component(name = "initMethod")]
pub struct EventPublishingInitMethod {
    ctx: Arc<ApplicationContext>,
}

#[component]
impl EventPublishingInitMethod {
    #[ultrafast_macros::post_construct]
    fn init(&self) -> Result<(), ContextError> {
        self.ctx.publish_event(MyEvent(99))
    }
}

#[component(name = "listener")]
pub struct CountingBeanListener {
    #[default]
    pub count: AtomicUsize,
}

#[component]
impl CountingBeanListener {
    #[event_listener]
    fn on_refresh(&self, _e: &ContextRefreshedEvent) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
    #[event_listener]
    fn on_my(&self, _e: &MyEvent) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn application_context_event_tests__init_method_publishes_event() {
    let ctx = ApplicationContext::builder()
        .register::<CountingBeanListener>()
        .register::<EventPublishingInitMethod>()
        .refresh()
        .unwrap();
    ctx.publish_event(MyEvent(1)).unwrap();
    // init event + ContextRefreshedEvent + MyEvent
    assert_eq!(
        ctx.get_bean::<CountingBeanListener>()
            .unwrap()
            .count
            .load(Ordering::SeqCst),
        3
    );
    ctx.close();
}

// ------------------------------------------------------------ AnnotationDrivenEventListenerTests

#[component]
#[derive(Default)]
pub struct TestEventListener {
    #[default]
    pub events: Seen,
}

#[component]
impl TestEventListener {
    #[event_listener]
    fn handle(&self, e: &MyEvent) {
        push(&self.events, format!("{e:?}"));
    }
    #[event_listener]
    fn handle_string(&self, s: &&'static str) {
        push(&self.events, *s);
    }
}

fn load_test_listener() -> (ApplicationContext, Arc<TestEventListener>) {
    let ctx = ApplicationContext::builder()
        .register::<TestEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<TestEventListener>().unwrap();
    (ctx, l)
}

#[test]
fn annotation_driven_event_listener_tests__simple_event_java_config() {
    let (ctx, l) = load_test_listener();
    assert!(snapshot(&l.events).is_empty());
    ctx.publish_event(MyEvent(1)).unwrap();
    assert_eq!(snapshot(&l.events), ["MyEvent(1)"]);
    l.events.lock().unwrap().clear();
    ctx.publish_event(MyEvent(2)).unwrap();
    assert_eq!(snapshot(&l.events), ["MyEvent(2)"]);
    ctx.event_multicaster().remove_all_listeners();
    l.events.lock().unwrap().clear();
    ctx.publish_event(MyEvent(3)).unwrap();
    assert!(snapshot(&l.events).is_empty());
}

#[component]
#[derive(Default)]
pub struct ContextEventListener {
    #[default]
    pub events: Seen,
}

#[component]
impl ContextEventListener {
    #[event_listener]
    fn refreshed(&self, _e: &ContextRefreshedEvent) {
        push(&self.events, "refreshed");
    }
    #[event_listener]
    fn started(&self, _e: &ContextStartedEvent) {
        push(&self.events, "started");
    }
    #[event_listener]
    fn stopped(&self, _e: &ContextStoppedEvent) {
        push(&self.events, "stopped");
    }
    #[event_listener]
    fn closed(&self, _e: &ContextClosedEvent) {
        push(&self.events, "closed");
    }
}

#[test]
fn annotation_driven_event_listener_tests__context_events_are_received() {
    let ctx = ApplicationContext::builder()
        .register::<ContextEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<ContextEventListener>().unwrap();
    assert_eq!(snapshot(&l.events), ["refreshed"]);
    ctx.start().unwrap();
    assert_eq!(snapshot(&l.events), ["refreshed", "started"]);
    ctx.stop();
    assert_eq!(snapshot(&l.events), ["refreshed", "started", "stopped"]);
    ctx.close();
    assert_eq!(
        snapshot(&l.events),
        ["refreshed", "started", "stopped", "closed"]
    );
}

#[component]
#[derive(Default)]
pub struct ExceptionEventListener {
    #[default]
    pub events: Seen,
}

#[component]
impl ExceptionEventListener {
    #[event_listener]
    fn handle(&self, e: &MyEvent) -> Result<(), BoxError> {
        push(&self.events, format!("{e:?}"));
        if e.0 == 0 {
            return Err("IllegalStateException: Test exception".into());
        }
        Ok(())
    }
}

#[test]
fn annotation_driven_event_listener_tests__exception_propagated() {
    let ctx = ApplicationContext::builder()
        .register::<ExceptionEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<ExceptionEventListener>().unwrap();
    let err = ctx.publish_event(MyEvent(0)).unwrap_err();
    assert_eq!(err.to_string(), "IllegalStateException: Test exception");
    assert_eq!(snapshot(&l.events), ["MyEvent(0)"]);
}

#[test]
fn annotation_driven_event_listener_tests__exception_not_propagated_with_async() {
    let invoked = Arc::new(AtomicUsize::new(0));
    let b = ApplicationContext::builder().register::<ExceptionEventListener>();
    let i = invoked.clone();
    b.event_multicaster().set_task_executor(Some(Arc::new(
        move |task: Box<dyn FnOnce() + Send>| {
            i.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(task).join().unwrap();
        },
    )));
    let ctx = b.refresh().unwrap();
    let l = ctx.get_bean::<ExceptionEventListener>().unwrap();
    ctx.publish_event(MyEvent(0)).unwrap();
    assert_eq!(snapshot(&l.events), ["MyEvent(0)"]);
    assert!(invoked.load(Ordering::SeqCst) >= 1);
}

#[component]
#[derive(Default)]
pub struct AsyncEventListener {
    #[default]
    pub events: Seen,
}

#[component]
impl AsyncEventListener {
    #[event_listener]
    async fn handle(&self, e: &MyEvent) {
        tokio::task::yield_now().await;
        push(&self.events, format!("{e:?}"));
    }
}

#[test]
fn annotation_driven_event_listener_tests__async_processing_applied() {
    let ctx = ApplicationContext::builder()
        .register::<AsyncEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<AsyncEventListener>().unwrap();
    ctx.publish_event(MyEvent(7)).unwrap();
    assert_eq!(snapshot(&l.events), ["MyEvent(7)"]);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(ctx.publish_event_async(MyEvent(8))).unwrap();
    assert_eq!(snapshot(&l.events), ["MyEvent(7)", "MyEvent(8)"]);
}

#[test]
fn annotation_driven_event_listener_tests__listener_with_simple_payload() {
    let (ctx, l) = load_test_listener();
    ctx.publish_event("test").unwrap();
    assert_eq!(snapshot(&l.events), ["test"]);
}

#[test]
fn annotation_driven_event_listener_tests__listener_with_non_matching_payload() {
    let (ctx, l) = load_test_listener();
    ctx.publish_event(123_i64).unwrap();
    assert!(snapshot(&l.events).is_empty());
}

#[component]
#[derive(Default)]
pub struct ResolvableTypeEventListener {
    #[default]
    pub events: Seen,
}

#[component]
impl ResolvableTypeEventListener {
    #[event_listener]
    fn handle(&self, e: &GenericEvent<String>) {
        push(&self.events, e.0.clone());
    }
}

#[test]
fn annotation_driven_event_listener_tests__listener_with_resolvable_type_event() {
    let ctx = ApplicationContext::builder()
        .register::<ResolvableTypeEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<ResolvableTypeEventListener>().unwrap();
    ctx.publish_event(GenericEvent("TEST".to_string())).unwrap();
    assert_eq!(snapshot(&l.events), ["TEST"]);
}

#[test]
fn annotation_driven_event_listener_tests__listener_with_resolvable_type_event_wrong_generic() {
    let ctx = ApplicationContext::builder()
        .register::<ResolvableTypeEventListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<ResolvableTypeEventListener>().unwrap();
    ctx.publish_event(GenericEvent(123_i64)).unwrap();
    assert!(snapshot(&l.events).is_empty());
}

#[component]
#[derive(Default)]
pub struct OrderedTestListener {
    #[default]
    pub order: Seen,
}

#[component]
impl OrderedTestListener {
    #[event_listener]
    #[order(50)]
    fn handle_third(&self, _e: &&'static str) {
        push(&self.order, "third");
    }
    #[event_listener]
    #[order(-50)]
    fn handle_first(&self, _e: &&'static str) {
        push(&self.order, "first");
    }
    #[event_listener]
    fn handle_second(&self, _e: &&'static str) {
        push(&self.order, "second");
    }
}

#[test]
fn annotation_driven_event_listener_tests__ordered_listeners() {
    let ctx = ApplicationContext::builder()
        .register::<OrderedTestListener>()
        .refresh()
        .unwrap();
    let l = ctx.get_bean::<OrderedTestListener>().unwrap();
    assert!(snapshot(&l.order).is_empty());
    ctx.publish_event("whatever").unwrap();
    // Spring asserts `contains("first", "second", "third")`. Un-annotated listeners get
    // LOWEST_PRECEDENCE, as in Spring, so the real order is first, third, second.
    let got = snapshot(&l.order);
    for x in ["first", "second", "third"] {
        assert!(got.contains(&x.to_string()), "{got:?}");
    }
    assert_eq!(got, ["first", "third", "second"]);
}

// ------------------------------------------------------------------------ LifecycleEventTests

#[derive(Default)]
pub struct LifecycleTestBean {
    running: std::sync::atomic::AtomicBool,
}

impl Lifecycle for LifecycleTestBean {
    fn start(&self) -> Result<(), BoxError> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), BoxError> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl SmartLifecycle for LifecycleTestBean {
    fn is_auto_startup(&self) -> bool {
        false
    }
}

fn lifecycle_ctx() -> (ApplicationContext, Seen, Arc<LifecycleTestBean>) {
    let s = seen();
    let (a, b) = (s.clone(), s.clone());
    let bean = Arc::new(LifecycleTestBean::default());
    let ctx = ApplicationContext::builder()
        .register_smart_lifecycle("lifecycle", bean.clone())
        .add_application_listener::<ContextStartedEvent>(move |e| {
            assert!(e.application_context.is_running());
            push(&a, "started");
            Ok(())
        })
        .add_application_listener::<ContextStoppedEvent>(move |e| {
            assert!(!e.application_context.is_running());
            push(&b, "stopped");
            Ok(())
        })
        .refresh()
        .unwrap();
    (ctx, s, bean)
}

#[test]
fn lifecycle_event_tests__context_started_event() {
    let (ctx, s, bean) = lifecycle_ctx();
    assert!(!bean.is_running());
    ctx.start().unwrap();
    assert!(bean.is_running());
    assert_eq!(snapshot(&s), ["started"]);
}

#[test]
fn lifecycle_event_tests__context_stopped_event() {
    let (ctx, s, bean) = lifecycle_ctx();
    ctx.start().unwrap();
    assert!(bean.is_running());
    ctx.stop();
    assert!(!bean.is_running());
    assert_eq!(snapshot(&s), ["started", "stopped"]);
}
