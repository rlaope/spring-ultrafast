//! Ported from `org.springframework.context.annotation.ConfigurationClassPostProcessorTests`
//! (bean-method semantics: generics-based injection, cycles, collection arguments, overriding).
//!
//! Spring's `beanFactory.registerBeanDefinition("config", new RootBeanDefinition(Config.class))`
//! plus `ConfigurationClassPostProcessor#postProcessBeanFactory` is `builder().register::<Config>()`;
//! `beanFactory.preInstantiateSingletons()` without up-front graph validation is
//! `skip_validation().refresh()`. Java generic types are distinct Rust types
//! (`Repository<String>` / `Repository<i32>`), so generics-based matching is by `TypeKey`.
#![allow(non_snake_case)]

use std::marker::PhantomData;
use std::sync::Arc;

use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError, ObjectProvider};
use ultrafast_macros::{component, configuration};

fn ctx_with(
    f: impl FnOnce(
        ultrafast_context::ApplicationContextBuilder,
    ) -> ultrafast_context::ApplicationContextBuilder,
) -> ApplicationContext {
    f(ApplicationContext::builder()).refresh().unwrap()
}

// ---------------------------------------------------------------- generics-based injection

pub struct Repository<T> {
    label: &'static str,
    _t: PhantomData<fn(T)>,
}

impl<T> Repository<T> {
    fn new(label: &'static str) -> Repository<T> {
        Repository {
            label,
            _t: PhantomData,
        }
    }
}

impl<T> std::fmt::Display for Repository<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

#[configuration]
pub struct RepositoryConfiguration;

#[configuration]
impl RepositoryConfiguration {
    #[bean]
    fn string_repo(&self) -> Repository<String> {
        Repository::new("Repository<String>")
    }

    #[bean]
    fn integer_repo(&self) -> Repository<i32> {
        Repository::new("Repository<Integer>")
    }

    #[bean]
    fn generic_repo(&self) -> Repository<()> {
        Repository::new("Repository<Object>")
    }
}

#[configuration]
pub struct ScopedRepositoryConfiguration;

#[configuration]
impl ScopedRepositoryConfiguration {
    #[bean]
    #[scope("prototype")]
    fn string_repo(&self) -> Repository<String> {
        Repository::new("Repository<String>")
    }

    #[bean]
    #[scope("prototype")]
    fn integer_repo(&self) -> Repository<i32> {
        Repository::new("Repository<Integer>")
    }

    #[bean]
    #[scope("prototype")]
    fn generic_repo(&self) -> Repository<()> {
        Repository::new("Repository<Object>")
    }
}

#[component("annotatedBean")]
#[scope("prototype")]
pub struct RepositoryInjectionBean {
    pub string_repository: Arc<Repository<String>>,
    pub integer_repository: Arc<Repository<i32>>,
}

#[test]
fn configuration_class_post_processor_tests__generics_based_injection() {
    let ctx = ctx_with(|b| {
        b.register::<RepositoryInjectionBean>()
            .register::<RepositoryConfiguration>()
    });
    let bean = ctx
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert_eq!(bean.string_repository.to_string(), "Repository<String>");
    assert_eq!(bean.integer_repository.to_string(), "Repository<Integer>");
    ctx.close();
}

#[test]
fn configuration_class_post_processor_tests__generics_based_injection_with_scoped() {
    let ctx = ctx_with(|b| {
        b.register::<RepositoryInjectionBean>()
            .register::<ScopedRepositoryConfiguration>()
    });
    let bean = ctx
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert_eq!(bean.string_repository.to_string(), "Repository<String>");
    assert_eq!(bean.integer_repository.to_string(), "Repository<Integer>");
    let again = ctx
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert!(!Arc::ptr_eq(
        &bean.string_repository,
        &again.string_repository
    ));
    ctx.close();
}

// ---------------------------------------------------------------- circular dependencies

pub mod circular {
    use std::sync::Arc;

    use ultrafast_macros::configuration;

    pub struct Z;

    pub struct B {
        pub z: Arc<Z>,
    }

    /// Spring's `A` with `@Autowired Z z` and `@Bean B b()` using it.
    #[configuration("configClass1")]
    pub struct A {
        pub z: Arc<Z>,
    }

    #[configuration]
    impl A {
        #[bean]
        fn b(&self) -> B {
            B { z: self.z.clone() }
        }
    }

    /// Spring's `AStrich` with `@Autowired B b` and `@Bean Z z()`.
    #[configuration("configClass2")]
    pub struct AStrich {
        pub b: Arc<B>,
    }

    #[configuration]
    impl AStrich {
        #[bean]
        fn z(&self) -> Z {
            Z
        }
    }
}

fn assert_circular(err: ultrafast_context::ContextError) {
    let beans = err.as_beans().expect("bean error");
    assert!(matches!(beans, BeansError::BeanCreation { .. }), "{err}");
    assert!(
        matches!(
            beans.root_cause(),
            BeansError::BeanCurrentlyInCreation { .. }
        ),
        "{err}"
    );
    assert!(
        err.to_string()
            .to_lowercase()
            .contains("circular reference"),
        "{err}"
    );
}

#[test]
fn configuration_class_post_processor_tests__circular_dependency() {
    let err = ApplicationContext::builder()
        .register::<circular::A>()
        .register::<circular::AStrich>()
        .skip_validation()
        .refresh()
        .err()
        .unwrap();
    assert_circular(err);
}

#[test]
fn configuration_class_post_processor_tests__circular_dependency_with_application_context() {
    let err = ApplicationContext::builder()
        .register::<circular::A>()
        .register::<circular::AStrich>()
        .refresh()
        .err()
        .unwrap();
    assert_circular(err);
}

// ---------------------------------------------------------------- failing init

pub struct ServiceBeanProvider;

/// Spring's `ConcreteConfigWithFailingInit`: its `@PostConstruct` looks up `provider` and throws.
#[configuration("configClass")]
pub struct ConcreteConfigWithFailingInit {
    pub provider: ObjectProvider<ServiceBeanProvider>,
}

#[configuration]
impl ConcreteConfigWithFailingInit {
    #[bean]
    fn provider() -> ServiceBeanProvider {
        ServiceBeanProvider
    }

    #[post_construct]
    fn validate(&self) -> Result<(), ultrafast_context::core::BoxError> {
        self.provider.get_object()?;
        Err("IllegalStateException".into())
    }
}

#[test]
fn configuration_class_post_processor_tests__config_with_failing_init() {
    let builder = ApplicationContext::builder().register::<ConcreteConfigWithFailingInit>();
    let bf = builder.bean_factory().clone();
    let err = builder.refresh().err().unwrap();
    assert!(
        matches!(err.as_beans(), Some(BeansError::BeanCreation { name, .. }) if name == "configClass"),
        "{err}"
    );
    assert!(!bf.contains_singleton("configClass"));
    assert!(!bf.contains_singleton("provider"));
}

// ---------------------------------------------------------------- collection arguments

pub mod vararg {
    use std::sync::{Arc, Mutex};

    use ultrafast_macros::{component, configuration};

    #[component]
    pub struct TestBean;

    /// Spring's `VarargConfiguration` / `CollectionArgumentConfiguration`: a non-candidate
    /// `@Bean TestBean thing(TestBean... testBeans)` that records its argument.
    #[configuration]
    pub struct VarargConfiguration {
        #[default]
        pub test_beans: Mutex<Option<Vec<Arc<TestBean>>>>,
    }

    #[configuration]
    impl VarargConfiguration {
        #[bean(autowire_candidate = false)]
        fn thing(&self, test_beans: Vec<Arc<TestBean>>) -> TestBean {
            *self.test_beans.lock().unwrap() = Some(test_beans);
            TestBean
        }
    }
}

fn recorded(ctx: &ApplicationContext) -> Vec<Arc<vararg::TestBean>> {
    ctx.get_bean::<vararg::VarargConfiguration>()
        .unwrap()
        .test_beans
        .lock()
        .unwrap()
        .clone()
        .expect("thing() was called")
}

fn with_test_bean_component() -> ApplicationContext {
    ctx_with(|b| {
        b.register::<vararg::VarargConfiguration>()
            .register::<vararg::TestBean>()
    })
}

fn without_test_bean_component() -> ApplicationContext {
    ctx_with(|b| b.register::<vararg::VarargConfiguration>())
}

#[test]
fn configuration_class_post_processor_tests__vararg_on_bean_method() {
    let ctx = with_test_bean_component();
    let beans = recorded(&ctx);
    assert_eq!(beans.len(), 1);
    assert!(Arc::ptr_eq(
        &beans[0],
        &ctx.get_bean::<vararg::TestBean>().unwrap()
    ));
    ctx.close();
}

#[test]
fn configuration_class_post_processor_tests__empty_vararg_on_bean_method() {
    let ctx = without_test_bean_component();
    assert!(recorded(&ctx).is_empty());
    ctx.close();
}

#[test]
fn configuration_class_post_processor_tests__collection_argument_on_bean_method() {
    let ctx = with_test_bean_component();
    let beans = recorded(&ctx);
    assert_eq!(beans.len(), 1);
    assert!(Arc::ptr_eq(
        &beans[0],
        &ctx.get_bean::<vararg::TestBean>().unwrap()
    ));
    ctx.close();
}

#[test]
fn configuration_class_post_processor_tests__empty_collection_argument_on_bean_method() {
    let ctx = without_test_bean_component();
    assert!(recorded(&ctx).is_empty());
    ctx.close();
}

pub struct CTestBean;

/// Spring's `CollectionInjectionConfiguration`: `@Autowired List<TestBean>` on a config that
/// also declares the `TestBean` (`thing()` is a static bean method here: with constructor
/// injection the bean must not need the half-built configuration).
#[configuration]
pub struct CollectionInjectionConfiguration {
    pub test_beans: Vec<Arc<CTestBean>>,
}

#[configuration]
impl CollectionInjectionConfiguration {
    #[bean]
    fn thing() -> CTestBean {
        CTestBean
    }
}

#[test]
fn configuration_class_post_processor_tests__collection_injection_from_same_configuration_class() {
    let ctx = ctx_with(|b| b.register::<CollectionInjectionConfiguration>());
    let bean = ctx.get_bean::<CollectionInjectionConfiguration>().unwrap();
    assert_eq!(bean.test_beans.len(), 1);
    assert!(Arc::ptr_eq(
        &bean.test_beans[0],
        &ctx.get_bean::<CTestBean>().unwrap()
    ));
    ctx.close();
}

// ---------------------------------------------------------------- overriding

pub struct Foo;

pub struct Bar {
    pub foo: Arc<Foo>,
}

pub struct XmlTestBean;

#[configuration("config")]
pub struct SingletonBeanConfig;

#[configuration]
impl SingletonBeanConfig {
    #[bean]
    fn foo(&self) -> Foo {
        Foo
    }

    #[bean]
    fn bar(&self, #[qualifier("foo")] dep: Arc<Foo>) -> Bar {
        Bar { foo: dep }
    }
}

#[test]
fn configuration_class_post_processor_tests__post_processor_overrides_non_application_bean_definitions()
 {
    let ctx = ctx_with(|b| {
        b.allow_bean_definition_overriding(true)
            .register_definition(
                BeanDefinition::builder::<XmlTestBean>("bar")
                    .supplier(|| Arc::new(XmlTestBean))
                    .build(),
            )
            .register::<SingletonBeanConfig>()
    });
    let foo = ctx.get_bean_named::<Foo>("foo").unwrap();
    let bar = ctx.get_bean_named::<Bar>("bar").unwrap();
    assert!(Arc::ptr_eq(&bar.foo, &foo));
    ctx.close();
}
