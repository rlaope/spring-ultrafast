//! Ported from `org.springframework.context.annotation.ConfigurationClassPostProcessorTests`
//! (bean definition registration from `@Bean` methods: names and aliases, overriding rules and
//! type-based name lookup). The bean-method semantics part lives in
//! `ported_configuration_class_post_processor_tests.rs`.
//!
//! `@Bean(name = {"a", "b", "c"})` is `#[bean(name = "a", alias("b", "c"))]`;
//! `beanFactory.setAllowBeanDefinitionOverriding(false)` is
//! `builder().allow_bean_definition_overriding(false)`.
#![allow(non_snake_case)]

use std::marker::PhantomData;
use std::sync::Arc;

use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError};
use ultrafast_macros::configuration;

// ---------------------------------------------------------------- bean names

#[configuration("config")]
pub struct BeanNamesConfig;

#[configuration]
impl BeanNamesConfig {
    #[bean]
    fn bean_without_name(&self) -> String {
        "beanWithoutName".into()
    }

    #[bean("specificName")]
    fn bean_with_name(&self) -> String {
        "beanWithName".into()
    }

    #[bean(name = "specificNames", alias("specificNames2", "specificNames3"))]
    fn bean_with_multiple_names(&self) -> String {
        "beanWithMultipleNames".into()
    }
}

#[test]
fn configuration_class_post_processor_tests__bean_definitions_from_bean_method_without_bean_name_generator()
 {
    let ctx = ApplicationContext::builder()
        .register::<BeanNamesConfig>()
        .refresh()
        .unwrap();
    let mut names = ctx.get_bean_definition_names();
    names.sort();
    assert_eq!(
        names,
        vec!["beanWithoutName", "config", "specificName", "specificNames"]
    );
    let get = |n: &str| ctx.get_bean_named::<String>(n).unwrap().as_str().to_owned();
    assert_eq!(get("beanWithoutName"), "beanWithoutName");
    assert_eq!(get("specificName"), "beanWithName");
    assert_eq!(get("specificNames"), "beanWithMultipleNames");
    assert_eq!(get("specificNames2"), "beanWithMultipleNames");
    assert_eq!(get("specificNames3"), "beanWithMultipleNames");
    ctx.close();
}

// ---------------------------------------------------------------- overriding

pub struct Foo;

pub struct Bar {
    pub foo: Arc<Foo>,
}

pub struct TestBean;

#[configuration]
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
fn configuration_class_post_processor_tests__post_processor_fails_on_implicit_override_if_overriding_is_not_allowed()
 {
    let err = ApplicationContext::builder()
        .register_definition(
            BeanDefinition::builder::<TestBean>("bar")
                .supplier(|| Arc::new(TestBean))
                .build(),
        )
        .register::<SingletonBeanConfig>()
        .allow_bean_definition_overriding(false)
        .refresh()
        .expect_err("implicit override must be rejected");
    let root = err.to_string();
    assert!(root.contains("bar"), "{root}");
    assert!(root.contains("BeanDefinitionOverride"), "{root}");
}

// ---------------------------------------------------------------- generics-based lookup

pub struct Repository<T>(PhantomData<fn(T)>);

#[configuration]
pub struct RepositoryConfiguration;

/// The same repositories, lazy: refresh instantiates neither (Spring's "early" matching runs
/// before `preInstantiateSingletons`).
#[configuration]
pub struct LazyRepositoryConfiguration;

#[configuration]
impl LazyRepositoryConfiguration {
    #[bean(lazy)]
    fn string_repo(&self) -> Repository<String> {
        Repository(PhantomData)
    }

    #[bean(lazy)]
    fn integer_repo(&self) -> Repository<i32> {
        Repository(PhantomData)
    }
}

#[configuration]
impl RepositoryConfiguration {
    #[bean]
    fn string_repo(&self) -> Repository<String> {
        Repository(PhantomData)
    }

    #[bean]
    fn integer_repo(&self) -> Repository<i32> {
        Repository(PhantomData)
    }
}

fn assert_string_repo_names(ctx: &ApplicationContext) {
    assert_eq!(
        ctx.get_bean_names_for_type::<Repository<String>>(),
        vec!["stringRepo".to_string()]
    );
    // Asked twice: the answer is stable (Spring checks the type cache).
    assert_eq!(
        ctx.get_bean_names_for_type::<Repository<String>>(),
        vec!["stringRepo".to_string()]
    );
    assert_eq!(
        ctx.get_bean_names_for_type::<Repository<i32>>(),
        vec!["integerRepo".to_string()]
    );
}

#[test]
fn configuration_class_post_processor_tests__generics_based_injection_with_early_generics_matching()
{
    let ctx = ApplicationContext::builder()
        .register::<LazyRepositoryConfiguration>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("stringRepo"));
    assert_string_repo_names(&ctx);
    ctx.close();
}

#[test]
fn configuration_class_post_processor_tests__generics_based_injection_with_late_generics_matching()
{
    let ctx = ApplicationContext::builder()
        .register::<RepositoryConfiguration>()
        .refresh()
        .unwrap();
    assert!(ctx.bean_factory().contains_singleton("stringRepo"));
    assert_string_repo_names(&ctx);
    let err: BeansError = ctx
        .get_bean::<Repository<u8>>()
        .err()
        .expect("no Repository<u8> bean");
    assert!(err.is_no_such_bean_definition(), "{err}");
    ctx.close();
}
