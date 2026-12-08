//! Ported from `org.springframework.context.event.PayloadApplicationEventTests`.
//!
//! In ultrafast every published value is its own event type: Spring's
//! `PayloadApplicationEvent<NumberHolder<Integer>>` / `publishEvent(payload, type)` is
//! `publish_event(NumberHolder::<i32>(..))`, and a listener for `PayloadApplicationEvent<String>`
//! is a listener for `String`. Generic type arguments are part of the Rust type, so
//! `NumberHolder<i32>` and `NumberHolder<i64>` listeners never see each other's events.
#![allow(non_snake_case)]

use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use ultrafast_context::{ApplicationContext, ApplicationContextBuilder};
use ultrafast_macros::component;

#[derive(Debug, Clone, PartialEq)]
pub struct NumberHolder<T>(pub i64, pub PhantomData<T>);

fn holder(n: i64) -> NumberHolder<i32> {
    NumberHolder(n, PhantomData)
}

#[component]
pub struct NumberHolderListener {
    #[default]
    pub events: Mutex<Vec<NumberHolder<i32>>>,
}

#[component]
impl NumberHolderListener {
    #[event_listener]
    fn on_event(&self, event: &NumberHolder<i32>) {
        self.events.lock().unwrap().push(event.clone());
    }
}

/// Spring's `AuditablePayloadEvent<String>` (implements `Auditable`).
#[derive(Debug, Clone, PartialEq)]
pub struct AuditablePayloadEvent<T>(pub T);

#[component]
pub struct AuditableListener {
    #[default]
    pub events: Mutex<Vec<AuditablePayloadEvent<String>>>,
}

#[component]
impl AuditableListener {
    #[event_listener]
    fn on_event(&self, event: &AuditablePayloadEvent<String>) {
        self.events.lock().unwrap().push(event.clone());
    }
}

#[component]
pub struct PlainPayloadListener {
    #[default]
    pub events: Mutex<Vec<String>>,
}

#[component]
impl PlainPayloadListener {
    #[event_listener]
    #[allow(clippy::ptr_arg)] // the event type is `String`; `&str` would listen for `str` events
    fn on_event(&self, payload: &String) {
        self.events.lock().unwrap().push(payload.clone());
    }
}

fn refresh(b: ApplicationContextBuilder) -> ApplicationContext {
    b.refresh().unwrap()
}

fn child_of(parent: &ApplicationContext) -> ApplicationContext {
    refresh(ApplicationContext::builder().parent(parent))
}

#[test]
fn payload_application_event_tests__event_class_with_payload_type() {
    let ac = refresh(ApplicationContext::builder().register::<NumberHolderListener>());
    ac.publish_event(holder(42)).unwrap();
    assert!(
        ac.get_bean::<NumberHolderListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&holder(42))
    );
    ac.close();
}

#[test]
fn payload_application_event_tests__event_class_with_payload_type_on_parent_context() {
    let parent = refresh(ApplicationContext::builder().register::<NumberHolderListener>());
    let ac = child_of(&parent);
    ac.publish_event(holder(42)).unwrap();
    assert!(
        parent
            .get_bean::<NumberHolderListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&holder(42))
    );
    ac.close();
    parent.close();
}

#[test]
fn payload_application_event_tests__payload_object_with_payload_type() {
    let ac = refresh(ApplicationContext::builder().register::<NumberHolderListener>());
    // Spring publishes from `finishRefresh`; the first publication after refresh is equivalent.
    ac.publish_event(holder(42)).unwrap();
    // A holder of a different number type is a different event type.
    ac.publish_event(NumberHolder::<i64>(7, PhantomData))
        .unwrap();
    let events = ac.get_bean::<NumberHolderListener>().unwrap();
    assert_eq!(*events.events.lock().unwrap(), vec![holder(42)]);
    ac.close();
}

#[test]
fn payload_application_event_tests__payload_object_with_payload_type_on_parent_context() {
    let parent = refresh(ApplicationContext::builder().register::<NumberHolderListener>());
    let ac = child_of(&parent);
    ac.publish_event(holder(42)).unwrap();
    assert_eq!(
        *parent
            .get_bean::<NumberHolderListener>()
            .unwrap()
            .events
            .lock()
            .unwrap(),
        vec![holder(42)]
    );
    ac.close();
    parent.close();
}

fn audit(s: &str) -> AuditablePayloadEvent<String> {
    AuditablePayloadEvent(s.to_string())
}

#[test]
fn payload_application_event_tests__event_class_with_interface() {
    let ac = refresh(ApplicationContext::builder().register::<AuditableListener>());
    ac.publish_event(audit("xyz")).unwrap();
    assert!(
        ac.get_bean::<AuditableListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&audit("xyz"))
    );
    ac.close();
}

#[test]
fn payload_application_event_tests__event_class_with_interface_on_parent_context() {
    let parent = refresh(ApplicationContext::builder().register::<AuditableListener>());
    let ac = child_of(&parent);
    ac.publish_event(audit("xyz")).unwrap();
    assert!(
        parent
            .get_bean::<AuditableListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&audit("xyz"))
    );
    ac.close();
    parent.close();
}

type Seen<T> = Arc<Mutex<Vec<T>>>;

/// Adds a matching listener recording `T` and a mismatching listener for `M` that must never
/// fire.
fn with_listeners<T: Clone + Send + Sync + 'static, M: Send + Sync + 'static>(
    b: ApplicationContextBuilder,
    events: &Seen<T>,
    mismatched: &Arc<Mutex<usize>>,
) -> ApplicationContextBuilder {
    let e = events.clone();
    let m = mismatched.clone();
    b.add_application_listener::<T>(move |ev| {
        e.lock().unwrap().push(ev.clone());
        Ok(())
    })
    .add_application_listener::<M>(move |_| {
        *m.lock().unwrap() += 1;
        Ok(())
    })
}

#[test]
fn payload_application_event_tests__programmatic_event_listener() {
    let events: Seen<AuditablePayloadEvent<String>> = Arc::default();
    let mismatch = Arc::new(Mutex::new(0));
    let ac = refresh(with_listeners::<_, AuditablePayloadEvent<i32>>(
        ApplicationContext::builder(),
        &events,
        &mismatch,
    ));
    ac.publish_event(audit("xyz")).unwrap();
    assert!(events.lock().unwrap().contains(&audit("xyz")));
    assert_eq!(*mismatch.lock().unwrap(), 0);
    ac.close();
}

#[test]
fn payload_application_event_tests__programmatic_event_listener_on_parent_context() {
    let events: Seen<AuditablePayloadEvent<String>> = Arc::default();
    let mismatch = Arc::new(Mutex::new(0));
    let parent = refresh(with_listeners::<_, AuditablePayloadEvent<i32>>(
        ApplicationContext::builder(),
        &events,
        &mismatch,
    ));
    let ac = child_of(&parent);
    ac.publish_event(audit("xyz")).unwrap();
    assert!(events.lock().unwrap().contains(&audit("xyz")));
    assert_eq!(*mismatch.lock().unwrap(), 0);
    ac.close();
    parent.close();
}

#[test]
fn payload_application_event_tests__programmatic_payload_listener() {
    let events: Seen<String> = Arc::default();
    let mismatch = Arc::new(Mutex::new(0));
    let ac = refresh(with_listeners::<_, i32>(
        ApplicationContext::builder(),
        &events,
        &mismatch,
    ));
    ac.publish_event("xyz".to_string()).unwrap();
    assert!(events.lock().unwrap().contains(&"xyz".to_string()));
    assert_eq!(*mismatch.lock().unwrap(), 0);
    ac.close();
}

#[test]
fn payload_application_event_tests__programmatic_payload_listener_on_parent_context() {
    let events: Seen<String> = Arc::default();
    let mismatch = Arc::new(Mutex::new(0));
    let parent = refresh(with_listeners::<_, i32>(
        ApplicationContext::builder(),
        &events,
        &mismatch,
    ));
    let ac = child_of(&parent);
    ac.publish_event("xyz".to_string()).unwrap();
    assert!(events.lock().unwrap().contains(&"xyz".to_string()));
    assert_eq!(*mismatch.lock().unwrap(), 0);
    ac.close();
    parent.close();
}

#[test]
fn payload_application_event_tests__plain_payload_listener() {
    let ac = refresh(ApplicationContext::builder().register::<PlainPayloadListener>());
    ac.publish_event("xyz".to_string()).unwrap();
    assert!(
        ac.get_bean::<PlainPayloadListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&"xyz".to_string())
    );
    ac.close();
}

#[test]
fn payload_application_event_tests__plain_payload_listener_on_parent_context() {
    let parent = refresh(ApplicationContext::builder().register::<PlainPayloadListener>());
    let ac = child_of(&parent);
    ac.publish_event("xyz".to_string()).unwrap();
    assert!(
        parent
            .get_bean::<PlainPayloadListener>()
            .unwrap()
            .events
            .lock()
            .unwrap()
            .contains(&"xyz".to_string())
    );
    ac.close();
    parent.close();
}
