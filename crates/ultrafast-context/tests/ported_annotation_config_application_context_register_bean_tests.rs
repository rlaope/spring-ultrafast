//! Ported from `org.springframework.context.annotation.AnnotationConfigApplicationContextTests`
//! (the `registerBean` variants with a definition customizer or explicit constructor arguments).
//!
//! `registerBean(BeanA.class, supplier, bd -> bd.setLazyInit(true))` is a
//! `BeanDefinition::builder::<BeanA>(..).factory(..).lazy()`; the supplier resolves `BeanB` /
//! `BeanC` from the factory. Explicit constructor arguments (`registerBean(BeanA.class, b, c)`)
//! are captured by the supplier closure. `@Autowired ApplicationContext` is resolved like any
//! injection point (`bf.inject`), where the context is a resolvable dependency.
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, ApplicationContextBuilder, BeanDefinition};

pub struct BeanA {
    pub b: Arc<BeanB>,
    pub c: Arc<BeanC>,
}

pub struct BeanB {
    pub application_context: Option<Arc<ApplicationContext>>,
}

pub struct BeanC;

fn bean_a_lazy(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanA>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanA {
                b: bf.get_bean::<BeanB>()?,
                c: bf.get_bean::<BeanC>()?,
            }))
        })
        .lazy()
        .build()
}

fn bean_b(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanB>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanB {
                application_context: Some(bf.inject::<ApplicationContext>(None, None)?),
            }))
        })
        .build()
}

fn bean_c(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanC>(name)
        .supplier(|| Arc::new(BeanC))
        .build()
}

fn refresh(
    f: impl FnOnce(ApplicationContextBuilder) -> ApplicationContextBuilder,
) -> ApplicationContext {
    f(ApplicationContext::builder()).refresh().unwrap()
}

#[test]
fn annotation_config_application_context_tests__individual_bean_with_supplier_and_customizer() {
    let context = refresh(|b| {
        b.register_definition(bean_a_lazy("annotationConfigApplicationContextTests.BeanA"))
            .register_definition(bean_b("annotationConfigApplicationContextTests.BeanB"))
            .register_definition(bean_c("annotationConfigApplicationContextTests.BeanC"))
    });
    assert!(
        !context
            .bean_factory()
            .contains_singleton("annotationConfigApplicationContextTests.BeanA")
    );
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    let ac = context
        .get_bean::<BeanB>()
        .unwrap()
        .application_context
        .clone()
        .unwrap();
    assert!(ac.is_active());
    assert_eq!(
        ac.get_bean_definition_names(),
        context.get_bean_definition_names()
    );
    context.close();
}

#[test]
fn annotation_config_application_context_tests__individual_named_bean_with_supplier_and_customizer()
{
    let context = refresh(|b| {
        b.register_definition(bean_a_lazy("a"))
            .register_definition(bean_b("b"))
            .register_definition(bean_c("c"))
    });
    assert!(!context.bean_factory().contains_singleton("a"));
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(
        &a.b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &context.get_bean_named::<BeanA>("a").unwrap().c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
    assert!(
        context
            .get_bean_named::<BeanB>("b")
            .unwrap()
            .application_context
            .is_some()
    );
    context.close();
}

fn with_specified_arguments(name: &'static str) {
    let b = Arc::new(BeanB {
        application_context: None,
    });
    let c = Arc::new(BeanC);
    let (b2, c2) = (b.clone(), c.clone());
    let context = refresh(|builder| {
        builder.register_definition(
            BeanDefinition::builder::<BeanA>(name)
                .supplier(move || {
                    Arc::new(BeanA {
                        b: b2.clone(),
                        c: c2.clone(),
                    })
                })
                .build(),
        )
    });
    let a = context.get_bean_named::<BeanA>(name).unwrap();
    assert!(Arc::ptr_eq(&a.b, &b));
    assert!(Arc::ptr_eq(&a.c, &c));
    // The externally created BeanB was not autowired.
    assert!(b.application_context.is_none());
    context.close();
}

#[test]
fn annotation_config_application_context_tests__individual_bean_with_specified_constructor_arguments()
 {
    with_specified_arguments("annotationConfigApplicationContextTests.BeanA");
}

#[test]
fn annotation_config_application_context_tests__individual_named_bean_with_specified_constructor_arguments()
 {
    with_specified_arguments("a");
}

fn with_mixed_arguments(name: &'static str) {
    // One argument given explicitly, the other resolved from the context.
    let c = Arc::new(BeanC);
    let c2 = c.clone();
    let context = refresh(|builder| {
        builder
            .register_definition(bean_b("b"))
            .register_definition(
                BeanDefinition::builder::<BeanA>(name)
                    .factory(move |bf| {
                        Ok(Arc::new(BeanA {
                            b: bf.get_bean::<BeanB>()?,
                            c: c2.clone(),
                        }))
                    })
                    .build(),
            )
    });
    let a = context.get_bean_named::<BeanA>(name).unwrap();
    let b = context.get_bean::<BeanB>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &b));
    assert!(Arc::ptr_eq(&a.c, &c));
    assert!(b.application_context.is_some());
    context.close();
}

#[test]
fn annotation_config_application_context_tests__individual_bean_with_mixed_constructor_arguments() {
    with_mixed_arguments("annotationConfigApplicationContextTests.BeanA");
}

#[test]
fn annotation_config_application_context_tests__individual_named_bean_with_mixed_constructor_arguments()
 {
    with_mixed_arguments("a");
}
