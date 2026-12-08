//! Ported from `org.springframework.context.event.AnnotationDrivenEventListenerTests` (the
//! remaining methods not covered by `application_context_event_tests.rs`).
//!
//! `@EventListener` is `#[event_listener]`; a `PayloadApplicationEvent<String>` listener is a
//! listener for `String`. A listener bean in a custom scope is resolved through that scope for
//! every event, and fails when the scope cannot provide it.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::beans::Instance;
use ultrafast_context::{
    ApplicationContext, BeansError, ContextError, ContextRefreshedEvent, Scope,
};
use ultrafast_macros::component;

#[derive(Debug, Clone, PartialEq)]
pub struct TestEvent(pub u32);

#[component]
pub struct GenericEventListener {
    #[default]
    pub events: Mutex<Vec<String>>,
}

#[component]
impl GenericEventListener {
    #[event_listener]
    #[allow(clippy::ptr_arg)] // the event type is `String`
    fn handle_string(&self, payload: &String) {
        self.events.lock().unwrap().push(payload.clone());
    }
}

#[test]
fn annotation_driven_event_listener_tests__listener_with_generic_application_event() {
    let ctx = ApplicationContext::builder()
        .register::<GenericEventListener>()
        .refresh()
        .unwrap();
    let listener = ctx.get_bean::<GenericEventListener>().unwrap();
    assert!(listener.events.lock().unwrap().is_empty());
    ctx.publish_event("TEST".to_string()).unwrap();
    assert_eq!(*listener.events.lock().unwrap(), vec!["TEST".to_string()]);
    ctx.close();
}

// ---------------------------------------------------------------- custom scope

/// Spring's `CustomScope`: `active = false` makes `get` fail with `IllegalStateException`.
pub struct CustomScope {
    active: AtomicBool,
    beans: Mutex<HashMap<String, Instance>>,
}

impl Scope for CustomScope {
    fn get(
        &self,
        name: &str,
        create: &dyn Fn() -> Result<Instance, BeansError>,
    ) -> Result<Instance, BeansError> {
        if !self.active.load(Ordering::SeqCst) {
            return Err(BeansError::IllegalState("Not active".into()));
        }
        let mut beans = self.beans.lock().unwrap();
        if let Some(b) = beans.get(name) {
            return Ok(b.clone());
        }
        let b = create()?;
        beans.insert(name.to_string(), b.clone());
        Ok(b)
    }
}

pub static CUSTOM_SCOPE_EVENTS: AtomicUsize = AtomicUsize::new(0);

#[component]
#[scope("custom")]
pub struct CustomScopeTestBean;

#[component]
impl CustomScopeTestBean {
    #[event_listener]
    fn handle_it(&self, _event: &TestEvent) {
        CUSTOM_SCOPE_EVENTS.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn annotation_driven_event_listener_tests__event_listener_works_with_custom_scope() {
    let scope = Arc::new(CustomScope {
        active: AtomicBool::new(true),
        beans: Mutex::default(),
    });
    let ctx = ApplicationContext::builder()
        .scope("custom", scope.clone())
        .register::<CustomScopeTestBean>()
        .refresh()
        .unwrap();
    // Events the listener does not handle never touch the scope, even when it is inactive.
    ctx.publish_event(ContextRefreshedEvent {
        application_context: ctx.clone(),
    })
    .unwrap();
    scope.active.store(false, Ordering::SeqCst);
    ctx.publish_event(ContextRefreshedEvent {
        application_context: ctx.clone(),
    })
    .unwrap();
    scope.active.store(true, Ordering::SeqCst);
    assert_eq!(CUSTOM_SCOPE_EVENTS.load(Ordering::SeqCst), 0);
    ctx.publish_event(TestEvent(1)).unwrap();
    assert_eq!(CUSTOM_SCOPE_EVENTS.load(Ordering::SeqCst), 1);
    scope.active.store(false, Ordering::SeqCst);
    let err = ctx.publish_event(TestEvent(2)).expect_err("scope inactive");
    let ContextError::Event(e) = &err else {
        panic!("{err}")
    };
    assert!(
        e.cause.to_string().contains("IllegalStateException"),
        "{err}"
    );
    assert_eq!(CUSTOM_SCOPE_EVENTS.load(Ordering::SeqCst), 1);
    ctx.close();
}

// ---------------------------------------------------------------- missing listener bean

/// Spring's `MissingEventListener`: an `@Bean` returning `null` for a listener type; here an
/// optional listener bean that is absent, injected as `Option<Arc<_>>`.
#[component]
pub struct MyEventListener;

#[component]
impl MyEventListener {
    #[event_listener]
    fn hear(&self, _e: &TestEvent) {
        panic!("AssertionError: the missing listener must never be called");
    }
}

#[component]
pub struct UseMissingEventListener {
    pub not_here: Option<Arc<MyEventListener>>,
}

#[test]
fn annotation_driven_event_listener_tests__missing_listener_bean_ignored() {
    let ctx = ApplicationContext::builder()
        .register::<UseMissingEventListener>()
        .refresh()
        .unwrap();
    assert!(
        ctx.get_bean::<UseMissingEventListener>()
            .unwrap()
            .not_here
            .is_none()
    );
    ctx.publish_event(TestEvent(1)).unwrap();
    ctx.close();
}
