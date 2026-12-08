//! Ported from `org.springframework.context.event.ApplicationContextEventTests` (the methods not
//! covered by `application_context_event_tests.rs`: an event published from another thread during
//! an init method, and payload (non-`ApplicationEvent`) listeners).
//!
//! `BeanThatListens` counts `ContextRefreshedEvent`s and `MyEvent`s; an
//! `ApplicationEventPublisherAware` bean is a bean holding `Arc<ApplicationContext>`.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::core::BoxError;
use ultrafast_context::{ApplicationContext, ContextRefreshedEvent};
use ultrafast_macros::component;

#[derive(Debug, Clone)]
pub struct MyEvent(pub u32);

#[component("listener")]
pub struct BeanThatListens {
    #[default]
    pub count: AtomicUsize,
}

#[component]
impl BeanThatListens {
    #[event_listener]
    fn on_refresh(&self, _e: &ContextRefreshedEvent) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }

    #[event_listener]
    fn on_my(&self, _e: &MyEvent) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

impl BeanThatListens {
    fn event_count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

/// Publishes `MyEvent` from a separate thread inside its init method and waits for it.
#[component("initMethod")]
pub struct AsyncEventPublishingInitMethod {
    publisher: Arc<ApplicationContext>,
}

#[component]
impl AsyncEventPublishingInitMethod {
    #[post_construct]
    fn after_properties_set(&self) -> Result<(), BoxError> {
        let publisher = self.publisher.clone();
        std::thread::spawn(move || publisher.publish_event(MyEvent(1)))
            .join()
            .map_err(|_| "publisher thread panicked")??;
        Ok(())
    }
}

#[test]
fn application_context_event_tests__init_method_publishes_async_event() {
    let context = ApplicationContext::builder()
        .register::<BeanThatListens>()
        .register::<AsyncEventPublishingInitMethod>()
        .refresh()
        .unwrap();
    context.publish_event(MyEvent(2)).unwrap();
    // init-time MyEvent + ContextRefreshedEvent + MyEvent
    assert_eq!(
        context.get_bean::<BeanThatListens>().unwrap().event_count(),
        3
    );
    context.close();
}

#[component("listener")]
pub struct MyPayloadListener {
    #[default]
    pub seen_payloads: Mutex<Vec<String>>,
}

#[component]
impl MyPayloadListener {
    #[event_listener]
    #[allow(clippy::ptr_arg)] // the event type is `String`
    fn on(&self, payload: &String) {
        self.seen_payloads.lock().unwrap().push(payload.clone());
    }
}

#[test]
fn application_context_event_tests__listeners_in_application_context_with_payload_events() {
    let context = ApplicationContext::builder()
        .register::<MyPayloadListener>()
        .refresh()
        .unwrap();
    let listener = context
        .get_bean_named::<MyPayloadListener>("listener")
        .unwrap();
    for e in ["event1", "event2", "event3", "event4"] {
        context.publish_event(e.to_string()).unwrap();
    }
    assert_eq!(
        *listener.seen_payloads.lock().unwrap(),
        vec!["event1", "event2", "event3", "event4"]
    );
    context.close();
}
