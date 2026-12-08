//! Ported from `org.springframework.context.annotation.configuration.ConfigurationClassProcessingTests`.
//!
//! Spring's `initBeanFactory(allowOverriding, Config.class)` (a bean factory post-processed by
//! `ConfigurationClassPostProcessor`) is `ApplicationContext::builder().register::<Config>()`.
//! Inter-bean method calls (`foo.setSpouse(bar())`, routed through the CGLIB proxy) are `#[bean]`
//! parameters resolved by name, which gives the same singleton/prototype semantics.
#![allow(non_snake_case)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use ultrafast_context::{
    ApplicationContext, BeanDefinition, BeanPostProcessor, BeansError, ContextClosedEvent,
    ContextRefreshedEvent, MapPropertySource, StandardEnvironment, beans::Instance,
};
use ultrafast_macros::{component, configuration};

pub struct TestBean {
    name: Mutex<String>,
    spouse: Option<Arc<TestBean>>,
}

impl TestBean {
    fn new(name: &str) -> TestBean {
        TestBean {
            name: Mutex::new(name.to_string()),
            spouse: None,
        }
    }
    fn with_spouse(name: &str, spouse: Arc<TestBean>) -> TestBean {
        TestBean {
            name: Mutex::new(name.to_string()),
            spouse: Some(spouse),
        }
    }
    fn name(&self) -> String {
        self.name.lock().unwrap().clone()
    }
}

fn ctx_with(
    f: impl FnOnce(
        ultrafast_context::ApplicationContextBuilder,
    ) -> ultrafast_context::ApplicationContextBuilder,
) -> ApplicationContext {
    f(ApplicationContext::builder()).refresh().unwrap()
}

fn assert_no_bean(ctx: &ApplicationContext, name: &str) {
    let err = ctx.get_bean_instance(name).err().unwrap();
    assert!(
        matches!(err, BeansError::NoSuchBeanDefinition { .. }),
        "{err}"
    );
}

// ---------------------------------------------------------------- custom names and aliases

static CUSTOM_NAME_BEAN: OnceLock<Arc<TestBean>> = OnceLock::new();
static ENIGMA_BEAN: OnceLock<Arc<TestBean>> = OnceLock::new();
static ALIASES_BEAN: OnceLock<Arc<TestBean>> = OnceLock::new();
static ALIASES_VALUE_BEAN: OnceLock<Arc<TestBean>> = OnceLock::new();

fn shared(cell: &'static OnceLock<Arc<TestBean>>, name: &str) -> Arc<TestBean> {
    cell.get_or_init(|| Arc::new(TestBean::new(name))).clone()
}

#[configuration]
pub struct ConfigWithBeanWithCustomName;

#[configuration]
impl ConfigWithBeanWithCustomName {
    #[bean(name = "customName")]
    fn method_name(&self) -> Arc<TestBean> {
        shared(&CUSTOM_NAME_BEAN, "ConfigWithBeanWithCustomName")
    }
}

#[configuration]
pub struct ConfigWithBeanWithCustomNameConfiguredViaValueAttribute;

#[configuration]
impl ConfigWithBeanWithCustomNameConfiguredViaValueAttribute {
    #[bean("enigma")]
    fn method_name(&self) -> Arc<TestBean> {
        shared(
            &ENIGMA_BEAN,
            "ConfigWithBeanWithCustomNameConfiguredViaValueAttribute",
        )
    }
}

#[configuration]
pub struct ConfigWithBeanWithAliases;

#[configuration]
impl ConfigWithBeanWithAliases {
    #[bean(name = "name1", alias("alias1", "alias2", "alias3"))]
    fn method_name(&self) -> Arc<TestBean> {
        shared(&ALIASES_BEAN, "ConfigWithBeanWithAliases")
    }
}

#[configuration]
pub struct ConfigWithBeanWithAliasesConfiguredViaValueAttribute;

#[configuration]
impl ConfigWithBeanWithAliasesConfiguredViaValueAttribute {
    #[bean("enigma", alias("alias1", "alias2", "alias3"))]
    fn method_name(&self) -> Arc<TestBean> {
        shared(
            &ALIASES_VALUE_BEAN,
            "ConfigWithBeanWithAliasesConfiguredViaValueAttribute",
        )
    }
}

fn custom_bean_name_is_respected<C: ultrafast_context::Component>(
    expected: &'static OnceLock<Arc<TestBean>>,
    bean_name: &str,
) {
    let ctx = ctx_with(|b| b.register::<C>());
    let bean = ctx.get_bean_named::<TestBean>(bean_name).unwrap();
    assert!(Arc::ptr_eq(&bean, expected.get().unwrap()));
    // method name should not be registered
    assert_no_bean(&ctx, "methodName");
    ctx.close();
}

#[test]
fn configuration_class_processing_tests__custom_bean_name_is_respected_when_configured_via_name_attribute()
 {
    custom_bean_name_is_respected::<ConfigWithBeanWithCustomName>(&CUSTOM_NAME_BEAN, "customName");
}

#[test]
fn configuration_class_processing_tests__custom_bean_name_is_respected_when_configured_via_value_attribute()
 {
    custom_bean_name_is_respected::<ConfigWithBeanWithCustomNameConfiguredViaValueAttribute>(
        &ENIGMA_BEAN,
        "enigma",
    );
}

fn aliases_are_respected<C: ultrafast_context::Component>(
    expected: &'static OnceLock<Arc<TestBean>>,
    bean_name: &str,
) {
    let ctx = ctx_with(|b| b.register::<C>());
    let bean = ctx.get_bean_named::<TestBean>(bean_name).unwrap();
    let tb = expected.get().unwrap();
    assert!(Arc::ptr_eq(&bean, tb));
    let aliases = ctx.get_aliases(bean_name);
    assert_eq!(aliases.len(), 3, "{aliases:?}");
    for a in &aliases {
        assert!(Arc::ptr_eq(&ctx.get_bean_named::<TestBean>(a).unwrap(), tb));
    }
    // method name should not be registered
    assert_no_bean(&ctx, "methodName");
    ctx.close();
}

#[test]
fn configuration_class_processing_tests__aliases_are_respected_when_configured_via_name_attribute()
{
    aliases_are_respected::<ConfigWithBeanWithAliases>(&ALIASES_BEAN, "name1");
}

#[test]
fn configuration_class_processing_tests__aliases_are_respected_when_configured_via_value_attribute()
{
    aliases_are_respected::<ConfigWithBeanWithAliasesConfiguredViaValueAttribute>(
        &ALIASES_VALUE_BEAN,
        "enigma",
    );
}

// ---------------------------------------------------------------- Provider implementations

static PROVIDER_BEAN: OnceLock<Arc<TestBean>> = OnceLock::new();
static PROVIDER_SET: OnceLock<Arc<HashSet<String>>> = OnceLock::new();

/// Spring's `ConfigWithBeanWithProviderImplementation implements Provider<TestBean>`: the `@Bean`
/// method is the provider's `get()`.
#[configuration]
pub struct ConfigWithBeanWithProviderImplementation;

#[configuration]
impl ConfigWithBeanWithProviderImplementation {
    #[bean("customName")]
    fn get(&self) -> Arc<TestBean> {
        shared(&PROVIDER_BEAN, "ConfigWithBeanWithProviderImplementation")
    }
}

#[configuration]
pub struct ConfigWithSetWithProviderImplementation;

#[configuration]
impl ConfigWithSetWithProviderImplementation {
    #[bean("customName")]
    fn get(&self) -> Arc<HashSet<String>> {
        PROVIDER_SET
            .get_or_init(|| Arc::new(HashSet::from(["value".to_string()])))
            .clone()
    }
}

#[test]
fn configuration_class_processing_tests__config_with_bean_with_provider_implementation() {
    let ctx = ctx_with(|b| b.register::<ConfigWithBeanWithProviderImplementation>());
    assert!(Arc::ptr_eq(
        PROVIDER_BEAN.get().unwrap(),
        &ctx.get_bean_named::<TestBean>("customName").unwrap()
    ));
    ctx.close();
}

#[test]
fn configuration_class_processing_tests__config_with_set_with_provider_implementation() {
    let ctx = ctx_with(|b| b.register::<ConfigWithSetWithProviderImplementation>());
    let set = ctx.get_bean_named::<HashSet<String>>("customName").unwrap();
    assert!(Arc::ptr_eq(PROVIDER_SET.get().unwrap(), &set));
    assert!(set.contains("value"));
    ctx.close();
}

// ---------------------------------------------------------------- simple configs

#[configuration]
pub struct SimplestPossibleConfig;

#[configuration]
impl SimplestPossibleConfig {
    #[bean]
    fn string_bean(&self) -> String {
        "foo".into()
    }
}

#[test]
fn configuration_class_processing_tests__simplest_possible_config() {
    let ctx = ctx_with(|b| b.register::<SimplestPossibleConfig>());
    assert_eq!(*ctx.get_bean_named::<String>("stringBean").unwrap(), "foo");
    ctx.close();
}

#[configuration]
pub struct ConfigWithPrototypeBean;

#[configuration]
impl ConfigWithPrototypeBean {
    #[bean]
    fn foo(&self, bar: Arc<TestBean>) -> TestBean {
        TestBean::with_spouse("foo", bar)
    }

    #[bean]
    fn bar(&self, #[qualifier("baz")] spouse: Arc<TestBean>) -> TestBean {
        TestBean::with_spouse("bar", spouse)
    }

    #[bean]
    #[scope("prototype")]
    fn baz(&self) -> TestBean {
        TestBean::new("baz")
    }
}

#[test]
fn configuration_class_processing_tests__configuration_with_prototype_scoped_beans() {
    let ctx = ctx_with(|b| b.register::<ConfigWithPrototypeBean>());
    let foo = ctx.get_bean_named::<TestBean>("foo").unwrap();
    let bar = ctx.get_bean_named::<TestBean>("bar").unwrap();
    let baz = ctx.get_bean_named::<TestBean>("baz").unwrap();
    assert!(Arc::ptr_eq(&bar, foo.spouse.as_ref().unwrap()));
    assert!(!Arc::ptr_eq(&baz, bar.spouse.as_ref().unwrap()));
    assert_eq!(baz.name(), "baz");
    ctx.close();
}

/// Spring's `bar()` returning `null`: an `Option<TestBean>` bean that is `None` (Rust has no null
/// bean); `foo` reads its spouse from it.
#[configuration]
pub struct ConfigWithNullReference;

pub struct NullableTestBean {
    pub spouse: Option<Arc<TestBean>>,
}

#[configuration]
impl ConfigWithNullReference {
    #[bean]
    fn foo(&self, bar: Arc<Option<TestBean>>) -> NullableTestBean {
        NullableTestBean {
            spouse: (*bar)
                .as_ref()
                .map(|_| Arc::new(TestBean::new("unexpected"))),
        }
    }

    #[bean]
    fn bar(&self) -> Option<TestBean> {
        None
    }
}

#[test]
fn configuration_class_processing_tests__configuration_with_null_reference() {
    let ctx = ctx_with(|b| b.register::<ConfigWithNullReference>());
    let foo = ctx.get_bean_named::<NullableTestBean>("foo").unwrap();
    assert!(
        ctx.get_bean_named::<Option<TestBean>>("bar")
            .unwrap()
            .is_none()
    );
    assert!(foo.spouse.is_none());
    ctx.close();
}

#[configuration]
pub struct ConfigWithMethodNameMismatch;

#[configuration]
impl ConfigWithMethodNameMismatch {
    #[bean("foo")]
    fn foo1(&self) -> TestBean {
        TestBean::new("foo1")
    }

    #[bean("foo")]
    fn foo2(&self) -> TestBean {
        TestBean::new("foo2")
    }
}

#[test]
fn configuration_class_processing_tests__configuration_with_method_name_mismatch() {
    let err = ApplicationContext::builder()
        .allow_bean_definition_overriding(false)
        .register::<ConfigWithMethodNameMismatch>()
        .refresh()
        .err()
        .unwrap();
    assert!(
        matches!(err.as_beans(), Some(BeansError::BeanDefinitionOverride { name }) if name == "foo"),
        "{err}"
    );
}

#[test]
fn configuration_class_processing_tests__configuration_with_method_name_mismatch_and_overriding_allowed()
 {
    let ctx = ctx_with(|b| {
        b.allow_bean_definition_overriding(true)
            .register::<ConfigWithMethodNameMismatch>()
    });
    let foo = ctx.get_bean_named::<TestBean>("foo").unwrap();
    assert!(
        ["foo1", "foo2"].contains(&foo.name().as_str()),
        "{}",
        foo.name()
    );
    ctx.close();
}

// ---------------------------------------------------------------- post processor in a config

/// Spring's `ConfigWithPostProcessor extends ConfigWithPrototypeBean` with `@Value("${myProp}")`.
#[configuration]
pub struct ConfigWithPostProcessor {
    #[value("${myProp}")]
    pub my_prop: String,
}

struct SuffixingBpp {
    name_suffix: String,
}

impl BeanPostProcessor for SuffixingBpp {
    fn post_process_before_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if let Some(tb) = ultrafast_context::beans::downcast::<TestBean>(&bean) {
            let n = tb.name() + &self.name_suffix;
            *tb.name.lock().unwrap() = n;
        }
        Ok(bean)
    }
}

#[configuration]
impl ConfigWithPostProcessor {
    #[bean]
    fn foo(&self, bar: Arc<TestBean>) -> TestBean {
        TestBean::with_spouse("foo", bar)
    }

    #[bean]
    fn bar(&self, #[qualifier("baz")] spouse: Arc<TestBean>) -> TestBean {
        TestBean::with_spouse("bar", spouse)
    }

    #[bean]
    #[scope("prototype")]
    fn baz(&self) -> TestBean {
        TestBean::new("baz")
    }

    #[bean]
    fn bean_post_processor(&self) -> Arc<dyn BeanPostProcessor> {
        Arc::new(SuffixingBpp {
            name_suffix: format!("-processed-{}", self.my_prop),
        })
    }
}

/// Spring's `SpousyTestBean implements ApplicationListener<ContextRefreshedEvent>`.
#[component("listenerTestBean")]
pub struct SpousyListener {
    #[default]
    pub refreshed: AtomicBool,
}

#[component]
impl SpousyListener {
    #[event_listener]
    fn on_refresh(&self, _event: &ContextRefreshedEvent) {
        self.refreshed.store(true, Ordering::SeqCst);
    }
}

#[test]
fn configuration_class_processing_tests__configuration_with_post_processor() {
    let env = StandardEnvironment::empty();
    env.property_sources().add_first(
        MapPropertySource::new("placeholderConfigurer").with_property("myProp", "myValue"),
    );
    let ctx = ctx_with(|b| {
        b.environment(env)
            .register::<ConfigWithPostProcessor>()
            .register::<SpousyListener>()
    });
    let foo = ctx.get_bean_named::<TestBean>("foo").unwrap();
    let bar = ctx.get_bean_named::<TestBean>("bar").unwrap();
    let baz = ctx.get_bean_named::<TestBean>("baz").unwrap();
    assert_eq!(foo.name(), "foo-processed-myValue");
    assert_eq!(bar.name(), "bar-processed-myValue");
    assert_eq!(baz.name(), "baz-processed-myValue");
    let listener = ctx
        .get_bean_named::<SpousyListener>("listenerTestBean")
        .unwrap();
    assert!(listener.refreshed.load(Ordering::SeqCst));
    ctx.close();
}

/// Spring's `@Bean ApplicationListener<ContextClosedEvent> listener()` that flips a flag on the
/// config: an `#[event_listener]` method on the configuration.
#[configuration]
pub struct ConfigWithApplicationListener {
    #[default]
    pub closed: AtomicBool,
}

#[configuration]
impl ConfigWithApplicationListener {
    #[event_listener]
    fn listener(&self, _event: &ContextClosedEvent) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[test]
fn configuration_class_processing_tests__configuration_with_application_listener() {
    let ctx = ctx_with(|b| b.register::<ConfigWithApplicationListener>());
    let config = ctx.get_bean::<ConfigWithApplicationListener>().unwrap();
    assert!(!config.closed.load(Ordering::SeqCst));
    ctx.close();
    assert!(config.closed.load(Ordering::SeqCst));
}
