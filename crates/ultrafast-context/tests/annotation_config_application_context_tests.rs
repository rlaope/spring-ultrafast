//! Ported from `org.springframework.context.annotation.AnnotationConfigApplicationContextTests`.
//!
//! Spring's `register(Config.class)` is `builder().register::<Config>()`; `scan("pkg")` is
//! `builder().scan(module_path)`; `getBeansWithAnnotation(Configuration.class)` is
//! `get_beans_with_annotation("configuration")`.
#![allow(non_snake_case)]

use std::sync::{Arc, Mutex};

use ultrafast_context::{
    ApplicationContext, BeanDefinition, BeanPostProcessor, BeansError, beans::Instance,
};
use ultrafast_macros::{component, configuration};

pub struct TestBean {
    pub name: Mutex<String>,
}

impl TestBean {
    fn named(n: &str) -> TestBean {
        TestBean {
            name: Mutex::new(n.to_string()),
        }
    }
    fn name(&self) -> String {
        self.name.lock().unwrap().clone()
    }
}

#[configuration]
pub struct Config;

#[configuration]
impl Config {
    #[bean]
    fn test_bean(&self) -> TestBean {
        TestBean::named("foo")
    }
}

#[configuration("customConfigBeanName")]
pub struct ConfigWithCustomName;

#[configuration]
pub struct NameConfig;

#[configuration]
impl NameConfig {
    #[bean]
    fn name(&self) -> String {
        "foo".into()
    }
}

pub struct PrefixName(pub String);

#[configuration]
pub struct PrefixConfig;

#[configuration]
impl PrefixConfig {
    #[bean]
    fn prefix_name(&self, name: Arc<String>) -> PrefixName {
        PrefixName(format!("bar{name}"))
    }
}

#[configuration]
pub struct TwoTestBeanConfig;

#[configuration]
impl TwoTestBeanConfig {
    #[bean]
    fn tb1(&self) -> TestBean {
        TestBean::named("tb1")
    }
    #[bean]
    fn tb2(&self) -> TestBean {
        TestBean::named("tb2")
    }
}

#[configuration]
pub struct AutowiredConfig {
    pub autowired_name: Arc<String>,
}

#[configuration]
impl AutowiredConfig {
    #[bean]
    fn test_bean(&self) -> TestBean {
        TestBean::named(&self.autowired_name)
    }
    // Static (no `&self`): Spring injects `autowiredName` into the config after construction;
    // with constructor-only injection the `name` bean must not depend on the config itself.
    #[bean]
    fn name() -> String {
        "foo".into()
    }
}

pub mod annotation6 {
    use ultrafast_macros::{component, configuration};

    use super::TestBean;

    #[configuration]
    pub struct ConfigForScanning;

    #[configuration]
    impl ConfigForScanning {
        #[bean("testBean")]
        fn test_bean(&self) -> TestBean {
            TestBean::named("scanned")
        }
    }

    #[component]
    pub struct ComponentForScanning;

    #[component("jsr330NamedForScanning")]
    pub struct Jsr330NamedForScanning;
}

pub struct BeanC;

#[component]
pub struct BeanB {
    pub application_context: Arc<ApplicationContext>,
}

#[component]
pub struct BeanA {
    pub b: Arc<BeanB>,
    pub c: Arc<BeanC>,
}

#[component]
pub struct BeanCComponent;

fn ctx_of(
    f: impl FnOnce(
        ultrafast_context::ApplicationContextBuilder,
    ) -> ultrafast_context::ApplicationContextBuilder,
) -> ApplicationContext {
    f(ApplicationContext::builder()).refresh().unwrap()
}

#[test]
fn annotation_config_application_context_tests__scan_and_refresh() {
    let context = ApplicationContext::builder()
        .scan(concat!(module_path!(), "::annotation6"))
        .refresh()
        .unwrap();
    context.get_bean_instance("configForScanning").unwrap();
    context.get_bean_instance("testBean").unwrap();
    context.get_bean_instance("componentForScanning").unwrap();
    context.get_bean_instance("jsr330NamedForScanning").unwrap();
    assert_eq!(
        context
            .get_beans_with_annotation("configuration")
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn annotation_config_application_context_tests__register_and_refresh() {
    let context = ctx_of(|b| {
        b.register::<Config>()
            .register::<NameConfig>()
            .register::<PrefixConfig>()
    });
    context.get_bean_instance("testBean").unwrap();
    assert_eq!(*context.get_bean_named::<String>("name").unwrap(), "foo");
    assert_eq!(
        context
            .get_bean_named::<PrefixName>("prefixName")
            .unwrap()
            .0,
        "barfoo"
    );
    assert_eq!(
        context
            .get_beans_with_annotation("configuration")
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn annotation_config_application_context_tests__get_beans_with_annotation() {
    let context = ctx_of(|b| {
        b.register::<Config>()
            .register::<NameConfig>()
            .register::<BeanCComponent>()
    });
    context.get_bean_instance("testBean").unwrap();
    context.get_bean_instance("name").unwrap();
    assert_eq!(
        context
            .get_beans_with_annotation("configuration")
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn annotation_config_application_context_tests__get_bean_by_type() {
    let context = ctx_of(|b| b.register::<Config>());
    assert_eq!(context.get_bean::<TestBean>().unwrap().name(), "foo");
}

#[test]
fn annotation_config_application_context_tests__get_bean_by_type_raises_no_such_bean_definition_exception()
 {
    let context = ctx_of(|b| b.register::<Config>());
    let err = context.get_bean::<BeanC>().err().unwrap();
    assert!(matches!(err, BeansError::NoSuchBeanDefinition { .. }));
    assert!(
        err.to_string().contains(&format!(
            "No qualifying bean of type '{}'",
            std::any::type_name::<BeanC>()
        )),
        "{err}"
    );
}

#[test]
fn annotation_config_application_context_tests__get_bean_by_type_ambiguity_raises_exception() {
    let context = ctx_of(|b| b.register::<TwoTestBeanConfig>());
    let err = context.get_bean::<TestBean>().err().unwrap();
    let msg = err.to_string();
    assert!(err.is_no_such_bean_definition());
    assert!(
        msg.contains(&format!(
            "No qualifying bean of type '{}'",
            std::any::type_name::<TestBean>()
        )),
        "{msg}"
    );
    assert!(msg.contains("tb1") && msg.contains("tb2"), "{msg}");
}

#[test]
fn annotation_config_application_context_tests__default_config_class_bean_name_is_generated_properly()
 {
    let context = ctx_of(|b| b.register::<Config>());
    context.get_bean_named::<Config>("config").unwrap();
}

#[test]
fn annotation_config_application_context_tests__explicit_config_class_bean_name_is_respected() {
    let context = ctx_of(|b| b.register::<ConfigWithCustomName>());
    context
        .get_bean_named::<ConfigWithCustomName>("customConfigBeanName")
        .unwrap();
}

#[test]
fn annotation_config_application_context_tests__autowiring_is_enabled_by_default() {
    let context = ctx_of(|b| b.register::<AutowiredConfig>());
    assert_eq!(context.get_bean::<TestBean>().unwrap().name(), "foo");
}

struct RenamingBpp;

impl BeanPostProcessor for RenamingBpp {
    fn post_process_before_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if let Some(tb) = ultrafast_context::beans::downcast::<TestBean>(&bean) {
            let n = tb.name() + "-before";
            *tb.name.lock().unwrap() = n;
        }
        Ok(bean)
    }
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if let Some(tb) = ultrafast_context::beans::downcast::<TestBean>(&bean) {
            let n = tb.name() + "-after";
            *tb.name.lock().unwrap() = n;
        }
        Ok(bean)
    }
}

/// Spring's second BPP returns `null` for a `TestBean`, which keeps the previous bean. A Rust
/// post processor cannot return "nothing"; the pass-through below is its equivalent.
struct PassThroughBpp;

impl BeanPostProcessor for PassThroughBpp {}

#[test]
fn annotation_config_application_context_tests__null_returning_bean_post_processor() {
    let context = ctx_of(|b| {
        b.register::<AutowiredConfig>()
            .bean_post_processor(Arc::new(RenamingBpp))
            .bean_post_processor(Arc::new(PassThroughBpp))
    });
    assert_eq!(
        context.get_bean::<TestBean>().unwrap().name(),
        "foo-before-after"
    );
}

fn bean_c_def(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanC>(name)
        .supplier(|| Arc::new(BeanC))
        .build()
}

#[test]
fn annotation_config_application_context_tests__individual_beans() {
    let context = ctx_of(|b| {
        b.register::<BeanA>()
            .register::<BeanB>()
            .register_definition(bean_c_def("beanC"))
    });
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    let b = context.get_bean::<BeanB>().unwrap();
    assert_eq!(
        b.application_context.get_bean_definition_count(),
        context.get_bean_definition_count()
    );
}

fn bean_a_named(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanA>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanA {
                b: bf.get_bean::<BeanB>()?,
                c: bf.get_bean::<BeanC>()?,
            }))
        })
        .build()
}

fn bean_b_named(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanB>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanB {
                application_context: bf.inject::<ApplicationContext>(None, None)?,
            }))
        })
        .build()
}

#[test]
fn annotation_config_application_context_tests__individual_named_beans() {
    let context = ctx_of(|b| {
        b.register_definition(bean_a_named("a"))
            .register_definition(bean_b_named("b"))
            .register_definition(bean_c_def("c"))
    });
    let a = context.get_bean_named::<BeanA>("a").unwrap();
    assert!(Arc::ptr_eq(
        &a.b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &a.c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
}

#[test]
fn annotation_config_application_context_tests__individual_bean_with_supplier() {
    let context = ctx_of(|b| {
        b.register_definition(bean_a_named(
            "annotationConfigApplicationContextTests.BeanA",
        ))
        .register_definition(bean_b_named(
            "annotationConfigApplicationContextTests.BeanB",
        ))
        .register_definition(bean_c_def("annotationConfigApplicationContextTests.BeanC"))
    });
    let bf = context.bean_factory();
    assert!(bf.contains_singleton("annotationConfigApplicationContextTests.BeanA"));
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    assert_eq!(
        bf.get_dependent_beans("annotationConfigApplicationContextTests.BeanB"),
        vec!["annotationConfigApplicationContextTests.BeanA"]
    );
    assert_eq!(
        bf.get_dependent_beans("annotationConfigApplicationContextTests.BeanC"),
        vec!["annotationConfigApplicationContextTests.BeanA"]
    );
}

#[test]
fn annotation_config_application_context_tests__individual_named_bean_with_supplier() {
    let context = ctx_of(|b| {
        b.register_definition(bean_a_named("a"))
            .register_definition(bean_b_named("b"))
            .register_definition(bean_c_def("c"))
    });
    assert!(context.bean_factory().contains_singleton("a"));
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(
        &a.b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &a.c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
}

#[test]
fn annotation_config_application_context_tests__individual_bean_with_null_returning_supplier() {
    // Spring's `null` bean is an `Option` that is `None`; it is registered (by name and type)
    // but carries no value.
    let context = ctx_of(|b| {
        b.register_bean::<Option<BeanA>>("a", || Arc::new(None))
            .register_definition(bean_b_named("b"))
            .register_definition(bean_c_def("c"))
    });
    assert!(
        context
            .get_bean_names_for_type::<Option<BeanA>>()
            .contains(&"a".to_string())
    );
    assert!(
        context
            .get_bean_names_for_type::<BeanB>()
            .contains(&"b".to_string())
    );
    assert!(
        context
            .get_bean_names_for_type::<BeanC>()
            .contains(&"c".to_string())
    );
    assert!(context.get_bean::<Option<BeanA>>().unwrap().is_none());
    assert!(context.get_beans_of_type::<BeanA>().unwrap().is_empty());
    assert_eq!(context.get_beans_of_type::<BeanB>().unwrap().len(), 1);
    assert!(
        context
            .get_bean::<BeanA>()
            .err()
            .unwrap()
            .is_no_such_bean_definition()
    );
}
