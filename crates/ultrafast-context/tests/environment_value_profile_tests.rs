//! `@Value`, `@Profile` and placeholder resolution in the container. Ported from
//! `ClassPathScanningCandidateComponentProviderTests` (profile integration tests) and
//! `PropertySourcesPlaceholderConfigurerTests` (`@Value` and placeholder behaviour; Spring's
//! property-value rewriting of XML-style bean definitions becomes `#[value]` field injection).
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, MapPropertySource, StandardEnvironment};
use ultrafast_macros::{component, configuration, configuration_properties};

const TEST_DEFAULT_PROFILE_NAME: &str = "testDefault";

fn env_with(pairs: &[(&str, &str)]) -> StandardEnvironment {
    let env = StandardEnvironment::empty();
    let ps = MapPropertySource::new("test");
    for (k, v) in pairs {
        ps.set(*k, *v);
    }
    env.property_sources().add_first(ps);
    env
}

// ------------------------------------------- ClassPathScanningCandidateComponentProviderTests

#[component("profileAnnotatedComponent")]
#[ultrafast_macros::profile("test")]
pub struct ProfileAnnotatedComponent;

/// Spring's meta-annotation `@DevComponent` (= `@Profile("dev") @Component`).
#[component("profileMetaAnnotatedComponent")]
#[ultrafast_macros::profile("dev")]
pub struct ProfileMetaAnnotatedComponent;

#[component("defaultProfileAnnotatedComponent")]
#[ultrafast_macros::profile("testDefault")]
pub struct DefaultProfileAnnotatedComponent;

#[component("defaultAndDevProfileAnnotatedComponent")]
#[ultrafast_macros::profile("testDefault", "dev")]
pub struct DefaultAndDevProfileAnnotatedComponent;

/// `@DefaultProfile @DevProfile` meta-annotations = both profile expressions.
#[component("metaProfileAnnotatedComponent")]
#[ultrafast_macros::profile("testDefault")]
#[ultrafast_macros::profile("dev")]
pub struct MetaProfileAnnotatedComponent;

fn with_env<C: ultrafast_context::Component>(env: StandardEnvironment, name: &str) -> bool {
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<C>()
        .refresh()
        .unwrap();
    let r = ctx.contains_bean(name);
    ctx.close();
    r
}

fn active(profiles: &[&str]) -> StandardEnvironment {
    let e = StandardEnvironment::empty();
    e.set_active_profiles(profiles).unwrap();
    e
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_no_profile()
 {
    assert!(!with_env::<ProfileAnnotatedComponent>(
        StandardEnvironment::empty(),
        "profileAnnotatedComponent"
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_valid_profile()
 {
    assert!(with_env::<ProfileAnnotatedComponent>(
        active(&["test"]),
        "profileAnnotatedComponent"
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_valid_meta_annotated_profile()
 {
    assert!(with_env::<ProfileMetaAnnotatedComponent>(
        active(&["dev"]),
        "profileMetaAnnotatedComponent"
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_invalid_profile()
 {
    assert!(!with_env::<ProfileAnnotatedComponent>(
        active(&["other"]),
        "profileAnnotatedComponent"
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_invalid_meta_annotated_profile()
 {
    assert!(!with_env::<ProfileMetaAnnotatedComponent>(
        active(&["other"]),
        "profileMetaAnnotatedComponent"
    ));
}

fn default_env(active_profiles: &[&str]) -> StandardEnvironment {
    let e = StandardEnvironment::empty();
    e.set_default_profiles(&[TEST_DEFAULT_PROFILE_NAME])
        .unwrap();
    e.set_active_profiles(active_profiles).unwrap();
    e
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_default_profile()
 {
    assert!(with_env::<DefaultProfileAnnotatedComponent>(
        default_env(&[]),
        "defaultProfileAnnotatedComponent"
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_default_and_dev_profile()
 {
    let n = "defaultAndDevProfileAnnotatedComponent";
    assert!(with_env::<DefaultAndDevProfileAnnotatedComponent>(
        default_env(&[]),
        n
    ));
    assert!(with_env::<DefaultAndDevProfileAnnotatedComponent>(
        default_env(&["dev"]),
        n
    ));
    assert!(!with_env::<DefaultAndDevProfileAnnotatedComponent>(
        default_env(&["other"]),
        n
    ));
}

#[test]
fn class_path_scanning_candidate_component_provider_tests__integration_with_annotation_config_application_context_meta_profile()
 {
    let n = "metaProfileAnnotatedComponent";
    assert!(with_env::<MetaProfileAnnotatedComponent>(
        default_env(&[]),
        n
    ));
    assert!(with_env::<MetaProfileAnnotatedComponent>(
        default_env(&["dev"]),
        n
    ));
    assert!(!with_env::<MetaProfileAnnotatedComponent>(
        default_env(&["other"]),
        n
    ));
}

// ------------------------------------------------------ PropertySourcesPlaceholderConfigurerTests

#[component("testBean")]
pub struct NameBean {
    #[value("${my.name}")]
    pub name: String,
}

#[test]
fn property_sources_placeholder_configurer_tests__replacement_from_environment_properties() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[("my.name", "myValue")]))
        .register::<NameBean>()
        .refresh()
        .unwrap();
    assert_eq!(ctx.get_bean::<NameBean>().unwrap().name, "myValue");
}

#[component("prototypeBean")]
#[ultrafast_macros::scope("prototype")]
pub struct PrototypeBean {
    #[value("${foo}")]
    pub name: String,
    #[value("${jedi:false}")]
    pub jedi: bool,
}

#[test]
fn property_sources_placeholder_configurer_tests__replacement_from_environment_properties_with_late_binding()
 {
    let env = Arc::new(StandardEnvironment::empty());
    env.property_sources()
        .add_first(MapPropertySource::new("early properties").with_property("foo", "bar"));
    let ctx = ApplicationContext::builder()
        .shared_environment(env.clone())
        .register::<PrototypeBean>()
        .refresh()
        .unwrap();
    let b = ctx.get_bean::<PrototypeBean>().unwrap();
    assert_eq!(b.name, "bar");
    assert!(!b.jedi);
    env.property_sources()
        .add_first(MapPropertySource::new("late properties").with_property("jedi", "true"));
    let b = ctx.get_bean::<PrototypeBean>().unwrap();
    assert_eq!(b.name, "bar");
    assert!(b.jedi);
    env.property_sources()
        .add_first(MapPropertySource::new("even later properties").with_property("foo", "enigma"));
    let b = ctx.get_bean::<PrototypeBean>().unwrap();
    assert_eq!(b.name, "enigma");
    assert!(b.jedi);
}

#[test]
fn property_sources_placeholder_configurer_tests__ignore_unresolvable_placeholders_false_is_default()
 {
    let err = ApplicationContext::builder()
        .environment(StandardEnvironment::empty())
        .register::<NameBean>()
        .refresh()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(
            "IllegalArgumentException: Could not resolve placeholder 'my.name' in value \"${my.name}\""
        ),
        "{err}"
    );
}

#[component]
pub struct IgnoreUnresolvablePlaceholdersFalseConfig {
    #[value("${my.key}")]
    pub value: String,
}

#[test]
fn property_sources_placeholder_configurer_tests__ignore_unresolvable_placeholders_in_at_value_annotation_false_is_default()
 {
    let err = ApplicationContext::builder()
        .environment(env_with(&[("my.key", "${enigma}")]))
        .register::<IgnoreUnresolvablePlaceholdersFalseConfig>()
        .refresh()
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("BeanCreationException"), "{err}");
    assert!(
        err.contains(
            "Could not resolve placeholder 'enigma' in value \"${enigma}\" <-- \"${my.key}\""
        ),
        "{err}"
    );
}

#[test]
fn property_sources_placeholder_configurer_tests__nested_unresolvable_placeholder() {
    let r = ApplicationContext::builder()
        .environment(env_with(&[("my.name", "${bogus}")]))
        .register::<NameBean>()
        .refresh();
    assert!(r.is_err());
}

#[test]
fn property_sources_placeholder_configurer_tests__trim_values_is_off_by_default() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[("my.name", " myValue  ")]))
        .register::<NameBean>()
        .refresh()
        .unwrap();
    assert_eq!(ctx.get_bean::<NameBean>().unwrap().name, " myValue  ");
}

#[component("testBean")]
pub struct JediBean {
    #[value("${jedi:false}")]
    pub jedi: bool,
}

#[test]
fn property_sources_placeholder_configurer_tests__multiple_locations_with_default_resolved_value() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[("jedi", "true")]))
        .register::<JediBean>()
        .refresh()
        .unwrap();
    assert!(ctx.get_bean::<JediBean>().unwrap().jedi);
}

#[component("testBean")]
pub struct OptionalTestBean {
    #[value("${my.name}")]
    pub name: Option<String>,
}

#[test]
fn property_sources_placeholder_configurer_tests__optional_property_with_value() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[("my.name", "myValue")]))
        .register::<OptionalTestBean>()
        .refresh()
        .unwrap();
    assert_eq!(
        ctx.get_bean::<OptionalTestBean>().unwrap().name.as_deref(),
        Some("myValue")
    );
}

#[component("testBean")]
pub struct OptionalIntBean {
    #[value("${my.count}")]
    pub count: Option<i32>,
}

#[test]
fn property_sources_placeholder_configurer_tests__optional_property_without_value() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[("my.count", "")]))
        .register::<OptionalIntBean>()
        .refresh()
        .unwrap();
    assert_eq!(ctx.get_bean::<OptionalIntBean>().unwrap().count, None);
}

#[component("escaped")]
pub struct EscapedBean {
    #[value("${my.property}")]
    pub value: String,
}

#[test]
fn property_sources_placeholder_configurer_tests__escaped_nested_placeholders_tests__single_escape_with_default_escape_character()
 {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[
            ("user.home", "admin"),
            ("my.property", "\\DOMAIN\\${user.home}"),
        ]))
        .register::<EscapedBean>()
        .refresh()
        .unwrap();
    assert_eq!(
        ctx.get_bean::<EscapedBean>().unwrap().value,
        "\\DOMAIN${user.home}"
    );
}

#[test]
fn property_sources_placeholder_configurer_tests__escaped_nested_placeholders_tests__triple_escape_with_default_escape_character()
 {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[
            ("user.home", "admin"),
            ("my.property", "DOMAIN\\\\\\${user.home}"),
        ]))
        .register::<EscapedBean>()
        .refresh()
        .unwrap();
    assert_eq!(
        ctx.get_bean::<EscapedBean>().unwrap().value,
        "DOMAIN\\\\${user.home}"
    );
}

// ------------------------------------------- spring-ultrafast: @Value / @Profile / @ConfigurationProperties

#[derive(Debug, PartialEq, serde::Deserialize)]
pub enum Mode {
    Fast,
    Slow,
}

#[configuration_properties(prefix = "app")]
#[derive(Debug)]
pub struct AppProperties {
    pub name: String,
    pub max_size: u32,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[component]
pub struct ValueHolder {
    #[value("${server.port:8080}")]
    pub port: u16,
    #[value("${app.ratio:0.5}")]
    pub ratio: f64,
    #[value("${app.hosts:a,b}")]
    pub hosts: Vec<String>,
    #[value("${app.missing:${app.name}-fallback}")]
    pub nested_default: String,
    pub props: Arc<AppProperties>,
}

#[test]
fn value_injection_converts_and_uses_nested_defaults() {
    let ctx = ApplicationContext::builder()
        .environment(env_with(&[
            ("app.name", "demo"),
            ("app.max-size", "42"),
            ("app.tags[0]", "x"),
            ("app.tags[1]", "y"),
            ("server.port", "9090"),
        ]))
        .register::<AppProperties>()
        .register::<ValueHolder>()
        .refresh()
        .unwrap();
    let v = ctx.get_bean::<ValueHolder>().unwrap();
    assert_eq!(v.port, 9090);
    assert_eq!(v.ratio, 0.5);
    assert_eq!(v.hosts, ["a", "b"]);
    assert_eq!(v.nested_default, "demo-fallback");
    assert_eq!(v.props.name, "demo");
    assert_eq!(v.props.max_size, 42);
    assert_eq!(v.props.tags, ["x", "y"]);
}

#[test]
fn value_conversion_failure_names_spring_exception() {
    let err = ApplicationContext::builder()
        .environment(env_with(&[
            ("server.port", "not-a-number"),
            ("app.name", "a"),
            ("app.max-size", "1"),
        ]))
        .register::<AppProperties>()
        .register::<ValueHolder>()
        .refresh()
        .unwrap_err()
        .to_string();
    assert!(err.contains("ConversionFailedException"), "{err}");
}

pub trait Greeter: Send + Sync {
    fn greet(&self) -> String;
}

pub struct English;
impl Greeter for English {
    fn greet(&self) -> String {
        "hello".into()
    }
}

pub struct Korean;
impl Greeter for Korean {
    fn greet(&self) -> String {
        "annyeong".into()
    }
}

#[configuration]
pub struct GreetingConfig;

#[configuration]
impl GreetingConfig {
    #[ultrafast_macros::bean]
    #[ultrafast_macros::profile("!ko")]
    fn english() -> Arc<dyn Greeter> {
        Arc::new(English)
    }

    #[ultrafast_macros::bean]
    #[ultrafast_macros::profile("ko")]
    fn korean() -> Arc<dyn Greeter> {
        Arc::new(Korean)
    }

    #[ultrafast_macros::bean]
    fn banner(#[value("${banner.text:hi}")] text: String, g: Arc<dyn Greeter>) -> String {
        format!("{text}/{}", g.greet())
    }
}

#[test]
fn profile_on_bean_methods_selects_one_implementation() {
    let ctx = ApplicationContext::builder()
        .environment(StandardEnvironment::empty())
        .register::<GreetingConfig>()
        .refresh()
        .unwrap();
    assert_eq!(*ctx.get_bean::<String>().unwrap(), "hi/hello");
    let env = StandardEnvironment::empty();
    env.set_active_profiles(&["ko"]).unwrap();
    env.property_sources()
        .add_first(MapPropertySource::new("p").with_property("banner.text", "yo"));
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<GreetingConfig>()
        .refresh()
        .unwrap();
    assert_eq!(*ctx.get_bean::<String>().unwrap(), "yo/annyeong");
}

#[component]
pub struct EnvAware {
    pub env: Arc<StandardEnvironment>,
}

#[test]
fn environment_is_injectable_and_required_properties_are_validated() {
    let env = env_with(&[("x", "1")]);
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<EnvAware>()
        .refresh()
        .unwrap();
    let e = ctx.get_bean::<EnvAware>().unwrap();
    assert_eq!(e.env.get_property("x").unwrap().as_deref(), Some("1"));
    assert!(Arc::ptr_eq(&e.env, &ctx.get_environment()));

    let env = StandardEnvironment::empty();
    env.set_required_properties(&["db.url"]);
    let err = ApplicationContext::builder()
        .environment(env)
        .refresh()
        .unwrap_err()
        .to_string();
    assert!(
        err.starts_with("MissingRequiredPropertiesException"),
        "{err}"
    );
}

#[test]
fn child_context_merges_parent_environment() {
    let parent = ApplicationContext::builder()
        .environment(env_with(&[("p", "parent")]))
        .refresh()
        .unwrap();
    let child = ApplicationContext::builder()
        .parent(&parent)
        .environment(StandardEnvironment::empty())
        .refresh()
        .unwrap();
    assert_eq!(
        child
            .get_environment()
            .get_property("p")
            .unwrap()
            .as_deref(),
        Some("parent")
    );
}
