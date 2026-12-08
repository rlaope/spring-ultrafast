//! Ported from `org.springframework.context.support.PropertySourcesPlaceholderConfigurerTests`
//! (the cases expressible through the environment). Spring's
//! `addPropertyValue("name", "${my.property}")` + `PropertySourcesPlaceholderConfigurer` is a
//! `#[value("${my.property}")]` field resolved against the context's environment; Spring's
//! `MockEnvironment.withProperty` is a `MapPropertySource` added first.
#![allow(non_snake_case)]

use ultrafast_context::{ApplicationContext, Component, PropertySource, StandardEnvironment};
use ultrafast_macros::component;

#[component]
pub struct NamedFromFoo {
    #[value("${foo}")]
    pub name: String,
}

fn name_of<C: Component + Send + Sync + 'static>(
    env: StandardEnvironment,
    get: impl Fn(&C) -> String,
) -> String {
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<C>()
        .refresh()
        .unwrap();
    let n = get(&ctx.get_bean::<C>().unwrap());
    ctx.close();
    n
}

/// A property source that is not enumerable and answers every key with `"bar"`.
struct SimplePropertySource;

impl PropertySource for SimplePropertySource {
    fn name(&self) -> &str {
        "simplePropertySource"
    }
    fn get_property(&self, _key: &str) -> Option<String> {
        Some("bar".into())
    }
}

#[test]
fn property_sources_placeholder_configurer_tests__with_non_enumerable_property_source() {
    let env = StandardEnvironment::empty();
    env.property_sources().add_first(SimplePropertySource);
    assert_eq!(name_of::<NamedFromFoo>(env, |b| b.name.clone()), "bar");
}
