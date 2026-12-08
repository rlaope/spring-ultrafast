//! Ported from `org.springframework.context.event.ApplicationListenerMethodAdapterTests` (the
//! invocation, ordering and type-matching behaviour of `@EventListener` methods).
//!
//! An `#[event_listener]` method is registered with the context's multicaster as a
//! `ListenerMethod` (Spring: `ApplicationListenerMethodAdapter`). Its event type is the
//! parameter type, so generic event types are matched exactly (`GenericTestEvent<String>` vs
//! `GenericTestEvent<i32>`); `#[order(n)]` on the method is its order.
#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context::core::BoxError;
use ultrafast_context::{ApplicationContext, ContextError, Order};
use ultrafast_macros::component;

#[derive(Debug, Clone, PartialEq)]
pub struct GenericTestEvent<T>(pub T);

#[derive(Debug, Clone, PartialEq)]
pub struct EntityWrapper<T>(pub T);

#[component("testBean")]
pub struct SampleEvents {
    #[default]
    pub generic_strings: Mutex<Vec<GenericTestEvent<String>>>,
    #[default]
    pub strings: Mutex<Vec<String>>,
    #[default]
    pub wrappers: Mutex<Vec<EntityWrapper<String>>>,
    #[default]
    pub order_log: Mutex<Vec<&'static str>>,
}

#[component]
impl SampleEvents {
    #[event_listener]
    fn handle_generic_string(&self, event: &GenericTestEvent<String>) {
        self.generic_strings.lock().unwrap().push(event.clone());
    }

    #[event_listener]
    #[allow(clippy::ptr_arg)] // the event type is `String`
    fn handle_string(&self, payload: &String) {
        self.strings.lock().unwrap().push(payload.clone());
    }

    #[event_listener]
    fn handle_generic_string_payload(&self, payload: &EntityWrapper<String>) {
        self.wrappers.lock().unwrap().push(payload.clone());
    }

    #[event_listener]
    fn generate_runtime_exception(&self, event: &GenericTestEvent<i64>) -> Result<(), BoxError> {
        Err(format!("IllegalStateException: Test exception ({})", event.0).into())
    }

    #[event_listener]
    #[order(42)]
    fn handle_ordered(&self, _event: &u8) {
        self.order_log.lock().unwrap().push("order42");
    }

    #[event_listener]
    fn handle_unordered(&self, _event: &u8) {
        self.order_log.lock().unwrap().push("lowest");
    }
}

fn ctx() -> ApplicationContext {
    ApplicationContext::builder()
        .register::<SampleEvents>()
        .refresh()
        .unwrap()
}

#[test]
fn application_listener_method_adapter_tests__default_order() {
    // A listener method without `#[order]` has the lowest precedence: it runs after a
    // programmatic listener ordered `LOWEST_PRECEDENCE - 1`.
    let ctx = ctx();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    let b = bean.clone();
    ctx.event_multicaster()
        .add_listener_ordered::<u8>(Order::ordered(i32::MAX - 1), move |_| {
            b.order_log.lock().unwrap().push("almostLowest");
            Ok(())
        });
    ctx.publish_event(1u8).unwrap();
    assert_eq!(
        *bean.order_log.lock().unwrap(),
        vec!["order42", "almostLowest", "lowest"]
    );
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__specified_order() {
    // The `#[order(42)]` method runs between programmatic listeners ordered 41 and 43.
    let ctx = ctx();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    for o in [43, 41] {
        let b = bean.clone();
        ctx.event_multicaster()
            .add_listener_ordered::<u8>(Order::ordered(o), move |_| {
                b.order_log
                    .lock()
                    .unwrap()
                    .push(if o == 41 { "order41" } else { "order43" });
                Ok(())
            });
    }
    ctx.publish_event(1u8).unwrap();
    assert_eq!(
        *bean.order_log.lock().unwrap(),
        vec!["order41", "order42", "order43", "lowest"]
    );
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener() {
    let ctx = ctx();
    let event = GenericTestEvent("test".to_string());
    ctx.publish_event(event.clone()).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert_eq!(*bean.generic_strings.lock().unwrap(), vec![event]);
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_with_generic_event() {
    let ctx = ctx();
    ctx.publish_event(GenericTestEvent("test".to_string()))
        .unwrap();
    // A `GenericTestEvent<i32>` is a different event type and reaches no String listener.
    ctx.publish_event(GenericTestEvent(123i32)).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert_eq!(bean.generic_strings.lock().unwrap().len(), 1);
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_runtime_exception() {
    let ctx = ctx();
    let err = ctx
        .publish_event(GenericTestEvent(7i64))
        .expect_err("listener error propagates");
    let ContextError::Event(e) = &err else {
        panic!("{err}")
    };
    assert!(e.cause.to_string().contains("Test exception"), "{err}");
    assert!(e.listener.contains("generate_runtime_exception"), "{err}");
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_with_payload() {
    let ctx = ctx();
    ctx.publish_event("test".to_string()).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert_eq!(*bean.strings.lock().unwrap(), vec!["test".to_string()]);
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_with_payload_wrong_type() {
    let ctx = ctx();
    ctx.publish_event(123i64).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert!(bean.strings.lock().unwrap().is_empty());
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_with_generic_payload() {
    let ctx = ctx();
    let payload = EntityWrapper("test".to_string());
    ctx.publish_event(payload.clone()).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert_eq!(*bean.wrappers.lock().unwrap(), vec![payload]);
    ctx.close();
}

#[test]
fn application_listener_method_adapter_tests__invoke_listener_with_wrong_generic_payload() {
    let ctx = ctx();
    ctx.publish_event(EntityWrapper(123i32)).unwrap();
    let bean = ctx.get_bean::<SampleEvents>().unwrap();
    assert!(bean.wrappers.lock().unwrap().is_empty());
    ctx.close();
}

/// Spring's `beanInstanceRetrievedAtEveryInvocation`: the listener resolves its bean on each
/// invocation; with a prototype listener bean a new instance handles every event.
#[component("protoListener")]
#[scope("prototype")]
pub struct PrototypeListener;

pub static PROTO_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static PROTO_CREATED: AtomicUsize = AtomicUsize::new(0);

#[component]
impl PrototypeListener {
    #[post_construct]
    fn created(&self) {
        PROTO_CREATED.fetch_add(1, Ordering::SeqCst);
    }

    #[event_listener]
    fn on(&self, _event: &i16) {
        PROTO_CALLS.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn application_listener_method_adapter_tests__bean_instance_retrieved_at_every_invocation() {
    let ctx = ApplicationContext::builder()
        .register::<PrototypeListener>()
        .refresh()
        .unwrap();
    let created_before = PROTO_CREATED.load(Ordering::SeqCst);
    ctx.publish_event(1i16).unwrap();
    assert_eq!(PROTO_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(PROTO_CREATED.load(Ordering::SeqCst), created_before + 1);
    ctx.publish_event(2i16).unwrap();
    assert_eq!(PROTO_CALLS.load(Ordering::SeqCst), 2);
    assert_eq!(PROTO_CREATED.load(Ordering::SeqCst), created_before + 2);
    ctx.close();
}
