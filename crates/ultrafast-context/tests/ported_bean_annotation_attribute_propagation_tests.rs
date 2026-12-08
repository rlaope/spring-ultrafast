//! Ported from
//! `org.springframework.context.annotation.configuration.BeanAnnotationAttributePropagationTests`.
//!
//! The `@Bean` attributes and `@Primary` / `@Lazy` / `@DependsOn` on a `@Bean` method end up on
//! the generated bean definition: `#[bean(autowire_candidate = false)]`,
//! `#[depends_on("bar", "baz")]`, `#[primary]`, `#[lazy]`.
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, BeanDefinition, Component};
use ultrafast_macros::configuration;

pub struct Foo;

/// Spring's `beanDef(Config.class)`: registers the configuration and returns the "foo"
/// definition.
fn bean_def<C: Component>() -> Arc<BeanDefinition> {
    let ctx = ApplicationContext::builder()
        .register::<C>()
        .skip_validation()
        .refresh()
        .unwrap();
    let def = ctx.bean_factory().get_bean_definition("foo").unwrap();
    ctx.close();
    def
}

#[configuration]
pub struct AutowireCandidateConfig;

#[configuration]
impl AutowireCandidateConfig {
    #[bean(autowire_candidate = false)]
    fn foo(&self) -> Foo {
        Foo
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__autowire_candidate_metadata_is_propagated() {
    assert!(
        !bean_def::<AutowireCandidateConfig>().autowire_candidate,
        "autowire candidate flag was not propagated"
    );
}

#[configuration]
pub struct DependsOnConfig;

#[configuration]
impl DependsOnConfig {
    #[bean]
    #[depends_on("bar", "baz")]
    fn foo(&self) -> Foo {
        Foo
    }

    // ultrafast checks `depends_on` targets at refresh, so they exist here.
    #[bean]
    fn bar(&self) -> u8 {
        1
    }

    #[bean]
    fn baz(&self) -> u16 {
        2
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__depends_on_metadata_is_propagated() {
    assert_eq!(
        bean_def::<DependsOnConfig>().depends_on,
        vec!["bar".to_string(), "baz".to_string()],
        "dependsOn metadata was not propagated"
    );
}

#[configuration]
pub struct PrimaryConfig;

#[configuration]
impl PrimaryConfig {
    #[bean]
    #[primary]
    fn foo(&self) -> Foo {
        Foo
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__primary_metadata_is_propagated() {
    assert!(
        bean_def::<PrimaryConfig>().primary,
        "primary metadata was not propagated"
    );
}

#[configuration]
pub struct PlainConfig;

#[configuration]
impl PlainConfig {
    #[bean]
    fn foo(&self) -> Foo {
        Foo
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__primary_metadata_is_false_by_default() {
    assert!(
        !bean_def::<PlainConfig>().primary,
        "@Bean methods should be non-primary by default"
    );
}

#[configuration]
pub struct LazyConfig;

#[configuration]
impl LazyConfig {
    #[bean]
    #[lazy]
    fn foo(&self) -> Foo {
        Foo
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__lazy_metadata_is_propagated() {
    assert!(
        bean_def::<LazyConfig>().lazy,
        "lazy metadata was not propagated"
    );
}

#[test]
fn bean_annotation_attribute_propagation_tests__lazy_metadata_is_false_by_default() {
    assert!(
        !bean_def::<PlainConfig>().lazy,
        "@Bean methods should be non-lazy by default"
    );
}

#[configuration]
pub struct EagerBeanConfig;

#[configuration]
impl EagerBeanConfig {
    #[bean]
    #[lazy(false)]
    fn foo(&self) -> Foo {
        Foo
    }
}

#[test]
fn bean_annotation_attribute_propagation_tests__eager_configuration_produces_eager_bean_definitions()
 {
    assert!(
        !bean_def::<EagerBeanConfig>().lazy,
        "@Lazy(false) should produce eager bean definitions"
    );
}
