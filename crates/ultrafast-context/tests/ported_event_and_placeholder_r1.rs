//! R1 ports from `org.springframework.context.event.ApplicationContextEventTests` and
//! `org.springframework.context.support.PropertySourcesPlaceholderConfigurerTests`.
//!
//! Spring's `SmartGenericTestEvent<T>` implements `ResolvableTypeProvider` so the multicaster
//! sees its full generic type at runtime; a Rust event type is always fully concrete, so the
//! multicaster matches `SmartGenericEvent<String>` against `SmartGenericEvent<i64>` by type.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_context::{
    ApplicationContext, ApplicationListener, MapPropertySource, SimpleApplicationEventMulticaster,
    StandardEnvironment,
};
use ultrafast_core::BoxError;
use ultrafast_macros::component;

/// Spring: `SmartGenericTestEvent<T>` (source + payload, generic type provided at runtime).
pub struct SmartGenericEvent<T> {
    pub payload: T,
}

/// Spring: `StringEventListener` (an `ApplicationListener<GenericTestEvent<String>>` mock).
struct StringEventListener {
    seen: AtomicUsize,
}

impl ApplicationListener<SmartGenericEvent<String>> for StringEventListener {
    fn on_application_event(&self, event: &SmartGenericEvent<String>) -> Result<(), BoxError> {
        assert_eq!(event.payload, "test");
        self.seen.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn string_listener() -> (SimpleApplicationEventMulticaster, Arc<StringEventListener>) {
    let smc = SimpleApplicationEventMulticaster::new();
    let l = Arc::new(StringEventListener {
        seen: AtomicUsize::new(0),
    });
    smc.add_application_listener::<SmartGenericEvent<String>>(l.clone());
    (smc, l)
}

#[test]
fn application_context_event_tests__multicast_smart_generic_type_generic_listener() {
    let (smc, l) = string_listener();
    smc.multicast_event(SmartGenericEvent {
        payload: "test".to_string(),
    })
    .unwrap();
    assert_eq!(l.seen.load(Ordering::SeqCst), 1);
}

#[test]
fn application_context_event_tests__multicast_smart_generic_wrong_type_generic_listener() {
    let (smc, l) = string_listener();
    smc.multicast_event(SmartGenericEvent { payload: 123_i64 })
        .unwrap();
    assert_eq!(l.seen.load(Ordering::SeqCst), 0);
}

// ------------------------------------------------------------ placeholder escape character

#[component("testBean")]
pub struct EscapedBean {
    #[value("${my.property}")]
    pub name: String,
}

/// Spring sets `spring.placeholder.escapeCharacter.default` to `\`, which is the escape
/// character ultrafast's placeholder resolution always uses: `\DOMAIN\${user.home}` keeps the
/// escaped placeholder verbatim and drops the escape.
#[test]
fn property_sources_placeholder_configurer_tests__global_default_escape_character_tests__default_escape_character_set_to_backslash()
 {
    let env = StandardEnvironment::empty();
    env.property_sources()
        .add_first(MapPropertySource::from_pairs(
            "test",
            [
                ("user.home", "admin"),
                ("my.property", "\\DOMAIN\\${user.home}"),
            ],
        ));
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<EscapedBean>()
        .refresh()
        .unwrap();
    assert_eq!(
        ctx.get_bean::<EscapedBean>().unwrap().name,
        "\\DOMAIN${user.home}"
    );
    ctx.close();
}

#[component("propsBean")]
pub struct NamedFromMyName {
    #[value("${my.name}")]
    pub name: String,
}

/// Spring loads `PropertySourcesPlaceholderConfigurerTests.properties` (`my.name=foo`) as the
/// configurer's local properties. Here the same resource content is parsed with
/// `parse_properties` into a property source, and `${my.name}` resolves to `foo`.
#[test]
fn property_sources_placeholder_configurer_tests__local_properties_via_resource() {
    const RESOURCE: &str = "my.name=foo\n";
    let env = StandardEnvironment::empty();
    env.property_sources()
        .add_last(MapPropertySource::from_pairs(
            "localProperties",
            ultrafast_core::env::parse_properties(RESOURCE),
        ));
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<NamedFromMyName>()
        .refresh()
        .unwrap();
    assert_eq!(ctx.get_bean::<NamedFromMyName>().unwrap().name, "foo");
    ctx.close();
}
