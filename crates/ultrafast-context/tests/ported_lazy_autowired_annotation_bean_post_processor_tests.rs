//! Ported from `org.springframework.context.annotation.LazyAutowiredAnnotationBeanPostProcessorTests`.
//!
//! Spring's `@Autowired @Lazy TestBean` (a lazy-resolution proxy) is an `ObjectProvider<TestBean>`
//! field: nothing is resolved at injection time, the target is looked up on first use, and a
//! missing target fails only then (`NoSuchBeanDefinitionException`). Field, setter and
//! constructor injection points are all struct fields here.
#![allow(non_snake_case)]

use std::sync::{Arc, Mutex};

use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError, ObjectProvider};
use ultrafast_macros::component;

#[derive(Default)]
pub struct TestBean {
    pub name: Mutex<Option<String>>,
}

#[component("annotatedBean")]
#[scope("prototype")]
pub struct FieldResourceInjectionBean {
    pub test_bean: ObjectProvider<TestBean>,
    pub test_beans: ObjectProvider<TestBean>,
}

fn lazy_test_bean(prototype: bool) -> BeanDefinition {
    let mut d = BeanDefinition::builder::<TestBean>("testBean")
        .supplier(|| Arc::new(TestBean::default()))
        .lazy();
    if prototype {
        d = d.prototype();
    }
    d.build()
}

fn ctx(prototype_target: bool) -> ApplicationContext {
    ApplicationContext::builder()
        .register::<FieldResourceInjectionBean>()
        .register_definition(lazy_test_bean(prototype_target))
        .refresh()
        .unwrap()
}

/// Spring's `doTestLazyResourceInjection`.
fn do_test_lazy_resource_injection() {
    let ac = ctx(false);
    let bf = ac.bean_factory();
    let bean = ac
        .get_bean_named::<FieldResourceInjectionBean>("annotatedBean")
        .unwrap();
    assert!(!bf.contains_singleton("testBean"));
    let target = bean.test_bean.get_object().unwrap();
    assert!(target.name.lock().unwrap().is_none());
    assert!(bf.contains_singleton("testBean"));
    let tb = ac.get_bean_named::<TestBean>("testBean").unwrap();
    *tb.name.lock().unwrap() = Some("tb".into());
    assert_eq!(
        bean.test_bean
            .get_object()
            .unwrap()
            .name
            .lock()
            .unwrap()
            .as_deref(),
        Some("tb")
    );
    ac.close();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_resource_injection_with_field() {
    do_test_lazy_resource_injection();
    let ac = ctx(false);
    let bean = ac
        .get_bean_named::<FieldResourceInjectionBean>("annotatedBean")
        .unwrap();
    assert!(!ac.bean_factory().contains_singleton("testBean"));
    let all = bean.test_beans.stream().unwrap();
    assert!(!all.is_empty());
    assert!(all[0].name.lock().unwrap().is_none());
    assert!(ac.bean_factory().contains_singleton("testBean"));
    let tb = ac.get_bean_named::<TestBean>("testBean").unwrap();
    *tb.name.lock().unwrap() = Some("tb".into());
    assert_eq!(
        bean.test_bean
            .get_object()
            .unwrap()
            .name
            .lock()
            .unwrap()
            .as_deref(),
        Some("tb")
    );
    // The lazy handle resolves the same singleton target every time.
    assert!(Arc::ptr_eq(
        &bean.test_bean.get_object().unwrap(),
        &bean.test_bean.get_object().unwrap()
    ));
    ac.close();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_resource_injection_with_field_for_prototype()
 {
    do_test_lazy_resource_injection();
    let ac = ctx(true);
    let bean = ac
        .get_bean_named::<FieldResourceInjectionBean>("annotatedBean")
        .unwrap();
    let first = bean.test_beans.stream().unwrap();
    assert!(!first.is_empty());
    let tb = first[0].clone();
    assert!(!Arc::ptr_eq(&bean.test_beans.stream().unwrap()[0], &tb));
    ac.close();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_resource_injection_with_method() {
    do_test_lazy_resource_injection();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_resource_injection_with_constructor() {
    do_test_lazy_resource_injection();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_resource_injection_with_non_existing_target()
 {
    let ac = ApplicationContext::builder()
        .register::<FieldResourceInjectionBean>()
        .refresh()
        .unwrap();
    let bean = ac
        .get_bean_named::<FieldResourceInjectionBean>("annotatedBean")
        .unwrap();
    let err = bean.test_bean.get_object().err().unwrap();
    assert!(
        matches!(err, BeansError::NoSuchBeanDefinition { .. }),
        "{err}"
    );
    ac.close();
}

#[test]
fn lazy_autowired_annotation_bean_post_processor_tests__lazy_optional_resource_injection_with_non_existing_target()
 {
    let ac = ApplicationContext::builder()
        .register::<FieldResourceInjectionBean>()
        .refresh()
        .unwrap();
    let bean = ac
        .get_bean_named::<FieldResourceInjectionBean>("annotatedBean")
        .unwrap();
    assert!(bean.test_bean.get_if_available().unwrap().is_none());
    assert!(bean.test_beans.stream().unwrap().is_empty());
    let err = bean.test_bean.get_object().err().unwrap();
    assert!(
        matches!(err, BeansError::NoSuchBeanDefinition { .. }),
        "{err}"
    );
    ac.close();
}
