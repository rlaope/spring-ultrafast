//! Ported from `org.springframework.context.support.GenericApplicationContextTests`.
//!
//! `registerBeanDefinition(name, new RootBeanDefinition(X.class))` is
//! `register_definition(BeanDefinition::builder::<X>(name)...)`; `registerBean(Class, Supplier)` is
//! a definition with a `factory`; Spring's `BeanRegistrar` is an `ApplicationContextInitializer`
//! that registers definitions on the builder's bean factory. `getBean(CharSequence.class)` /
//! `getBean(Object.class)` become extra views (`provides`) on the definition.
#![allow(non_snake_case)]

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, ApplicationContextInitializer, BeanDefinition,
    BeansError, ContextError,
};
use ultrafast_macros::component;

type AnyBean = dyn Any + Send + Sync;
type CharSequence = dyn AsRef<str> + Send + Sync;

fn string_def(name: &str, value: impl Fn() -> String + Send + Sync + 'static) -> BeanDefinition {
    BeanDefinition::builder::<String>(name)
        .supplier(move || Arc::new(value()))
        .provides::<CharSequence>(|s| s)
        .provides::<AnyBean>(|s| s)
        .build()
}

/// Spring's context always holds other `Object` beans (environment, system properties), so
/// `getBean(Object.class)` is ambiguous; this definition plays that part.
fn other_object_def() -> BeanDefinition {
    BeanDefinition::builder::<u32>("environmentLike")
        .supplier(|| Arc::new(0u32))
        .provides::<AnyBean>(|s| s)
        .build()
}

#[test]
fn generic_application_context_tests__get_bean_for_class() {
    let context = ApplicationContext::builder()
        .register_definition(string_def("testBean", String::new))
        .register_definition(other_object_def())
        .refresh()
        .unwrap();
    let named = context.get_bean_named::<String>("testBean").unwrap();
    assert_eq!(*named, "");
    assert!(Arc::ptr_eq(&context.get_bean::<String>().unwrap(), &named));
    let cs = context.get_bean::<CharSequence>().unwrap();
    assert_eq!((*cs).as_ref(), "");
    assert!(std::ptr::eq(
        Arc::as_ptr(&cs) as *const u8,
        Arc::as_ptr(&named) as *const u8
    ));
    let err = context.get_bean::<AnyBean>().err().unwrap();
    assert!(
        matches!(err, BeansError::NoUniqueBeanDefinition { .. }),
        "{err}"
    );
    context.close();
}

#[test]
fn generic_application_context_tests__with_singleton_supplier() {
    let context = ApplicationContext::builder()
        .register_definition(string_def("testBean", || "context-string".to_string()))
        .refresh()
        .unwrap();
    let a = context.get_bean_named::<String>("testBean").unwrap();
    let b = context.get_bean_named::<String>("testBean").unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&context.get_bean::<String>().unwrap(), &a));
    let cs = context.get_bean::<CharSequence>().unwrap();
    assert!(std::ptr::eq(
        Arc::as_ptr(&cs) as *const u8,
        Arc::as_ptr(&a) as *const u8
    ));
    assert_eq!(*a, "context-string");
    context.close();
}

#[test]
fn generic_application_context_tests__with_scoped_supplier() {
    let def = BeanDefinition::builder::<String>("testBean")
        .supplier(|| Arc::new("context-string".to_string()))
        .provides::<CharSequence>(|s| s)
        .prototype()
        .build();
    let context = ApplicationContext::builder()
        .register_definition(def)
        .refresh()
        .unwrap();
    let a = context.get_bean_named::<String>("testBean").unwrap();
    let b = context.get_bean_named::<String>("testBean").unwrap();
    assert!(!Arc::ptr_eq(&a, &b));
    assert_eq!(*context.get_bean::<String>().unwrap(), *a);
    assert_eq!(
        (*context.get_bean::<CharSequence>().unwrap()).as_ref(),
        a.as_str()
    );
    assert_eq!(*a, "context-string");
    context.close();
}

#[test]
fn generic_application_context_tests__individual_bean_with_null_returning_supplier() {
    // Spring's `null` bean is an `Option` that is `None`: registered by name and type, no value.
    let context = ApplicationContext::builder()
        .register_bean::<Option<BeanA>>("a", || Arc::new(None))
        .register_definition(bean_b("b"))
        .register_definition(bean_c("c"))
        .refresh()
        .unwrap();
    assert_eq!(
        context.get_bean_names_for_type::<Option<BeanA>>(),
        vec!["a"]
    );
    assert_eq!(context.get_bean_names_for_type::<BeanB>(), vec!["b"]);
    assert_eq!(context.get_bean_names_for_type::<BeanC>(), vec!["c"]);
    assert!(context.get_beans_of_type::<BeanA>().unwrap().is_empty());
    let bs = context.get_beans_of_type::<BeanB>().unwrap();
    assert_eq!(bs.len(), 1);
    assert!(Arc::ptr_eq(&bs[0].1, &context.get_bean::<BeanB>().unwrap()));
    let cs = context.get_beans_of_type::<BeanC>().unwrap();
    assert_eq!(cs.len(), 1);
    assert!(Arc::ptr_eq(&cs[0].1, &context.get_bean::<BeanC>().unwrap()));
    context.close();
}

// ---------------------------------------------------------------- individual beans

pub struct BeanC;

#[component]
pub struct BeanCComponent;

#[component]
pub struct BeanB {
    pub application_context: Arc<ApplicationContext>,
}

#[component]
pub struct BeanA {
    pub b: Arc<BeanB>,
    pub c: Arc<BeanC>,
}

fn bean_a(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanA>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanA {
                b: bf.get_bean::<BeanB>()?,
                c: bf.get_bean::<BeanC>()?,
            }))
        })
        .build()
}

fn lazy_bean_a(name: &str) -> BeanDefinition {
    let mut d = bean_a(name);
    d.lazy = true;
    d
}

fn bean_b(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanB>(name)
        .factory(|bf| {
            Ok(Arc::new(BeanB {
                application_context: bf.inject::<ApplicationContext>(None, None)?,
            }))
        })
        .build()
}

fn bean_c(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<BeanC>(name)
        .supplier(|| Arc::new(BeanC))
        .build()
}

/// `assertThat(b.applicationContext).isSameAs(context)`: the injected context resolves the very
/// same singletons as `context`.
fn same_context(b: &Arc<BeanB>, context: &ApplicationContext) {
    assert!(Arc::ptr_eq(
        &b.application_context.get_bean::<BeanB>().unwrap(),
        &context.get_bean::<BeanB>().unwrap()
    ));
}

#[test]
fn generic_application_context_tests__individual_beans() {
    let context = ApplicationContext::builder()
        .register::<BeanA>()
        .register::<BeanB>()
        .register_definition(bean_c("beanC"))
        .refresh()
        .unwrap();
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    same_context(&context.get_bean::<BeanB>().unwrap(), &context);
    context.close();
}

#[test]
fn generic_application_context_tests__individual_named_beans() {
    let context = ApplicationContext::builder()
        .register_definition(bean_a("a"))
        .register_definition(bean_b("b"))
        .register_definition(bean_c("c"))
        .refresh()
        .unwrap();
    let a = context.get_bean_named::<BeanA>("a").unwrap();
    assert!(Arc::ptr_eq(
        &a.b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &a.c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
    same_context(&context.get_bean_named::<BeanB>("b").unwrap(), &context);
    context.close();
}

fn tn<T>() -> &'static str {
    std::any::type_name::<T>()
}

#[test]
fn generic_application_context_tests__individual_bean_with_supplier() {
    let context = ApplicationContext::builder()
        .register_definition(bean_a(tn::<BeanA>()))
        .register_definition(bean_b(tn::<BeanB>()))
        .register_definition(bean_c(tn::<BeanC>()))
        .refresh()
        .unwrap();
    let bf = context.bean_factory();
    assert!(bf.contains_singleton(tn::<BeanA>()));
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    same_context(&context.get_bean::<BeanB>().unwrap(), &context);
    assert_eq!(bf.get_dependent_beans(tn::<BeanB>()), vec![tn::<BeanA>()]);
    assert_eq!(bf.get_dependent_beans(tn::<BeanC>()), vec![tn::<BeanA>()]);
    context.close();
}

#[test]
fn generic_application_context_tests__individual_bean_with_supplier_and_customizer() {
    let context = ApplicationContext::builder()
        .register_definition(lazy_bean_a(tn::<BeanA>()))
        .register_definition(bean_b(tn::<BeanB>()))
        .register_definition(bean_c(tn::<BeanC>()))
        .refresh()
        .unwrap();
    assert!(!context.bean_factory().contains_singleton(tn::<BeanA>()));
    let a = context.get_bean::<BeanA>().unwrap();
    assert!(Arc::ptr_eq(&a.b, &context.get_bean::<BeanB>().unwrap()));
    assert!(Arc::ptr_eq(&a.c, &context.get_bean::<BeanC>().unwrap()));
    same_context(&context.get_bean::<BeanB>().unwrap(), &context);
    context.close();
}

#[test]
fn generic_application_context_tests__individual_named_bean_with_supplier() {
    let context = ApplicationContext::builder()
        .register_definition(bean_a("a"))
        .register_definition(bean_b("b"))
        .register_definition(bean_c("c"))
        .refresh()
        .unwrap();
    assert!(context.bean_factory().contains_singleton("a"));
    assert!(Arc::ptr_eq(
        &context.get_bean::<BeanA>().unwrap().b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &context.get_bean_named::<BeanA>("a").unwrap().c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
    same_context(&context.get_bean_named::<BeanB>("b").unwrap(), &context);
    context.close();
}

#[test]
fn generic_application_context_tests__individual_named_bean_with_supplier_and_customizer() {
    let context = ApplicationContext::builder()
        .register_definition(lazy_bean_a("a"))
        .register_definition(bean_b("b"))
        .register_definition(bean_c("c"))
        .refresh()
        .unwrap();
    assert!(!context.bean_factory().contains_singleton("a"));
    assert!(Arc::ptr_eq(
        &context.get_bean::<BeanA>().unwrap().b,
        &context.get_bean_named::<BeanB>("b").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &context.get_bean_named::<BeanA>("a").unwrap().c,
        &context.get_bean_named::<BeanC>("c").unwrap()
    ));
    same_context(&context.get_bean_named::<BeanB>("b").unwrap(), &context);
    context.close();
}

// ---------------------------------------------------------------- refresh failure

#[derive(Default)]
pub struct BeanE {
    initialized: AtomicBool,
    destroyed: AtomicBool,
}

fn after_properties_set(e: &BeanE) -> Result<(), ultrafast_context::core::BoxError> {
    if e.initialized.swap(true, Ordering::SeqCst) {
        return Err("IllegalStateException: AfterPropertiesSet called twice".into());
    }
    Ok(())
}

fn destroy(e: &BeanE) -> Result<(), ultrafast_context::core::BoxError> {
    if e.destroyed.swap(true, Ordering::SeqCst) {
        return Err("IllegalStateException: Destroy called twice".into());
    }
    Ok(())
}

#[test]
fn generic_application_context_tests__refresh_with_runtime_failure_on_bean_creation_dispose_existing_beans()
 {
    let one = Arc::new(BeanE::default());
    let o = one.clone();
    let one_def = BeanDefinition::builder::<BeanE>("one")
        .supplier(move || o.clone())
        .init_fn(after_properties_set)
        .destroy_fn(destroy)
        .build();
    let two_def = BeanDefinition::builder::<BeanE>("two")
        .supplier(|| Arc::new(BeanE::default()))
        .init_fn(|_| Err("IllegalStateException: Expected".into()))
        .destroy_fn(destroy)
        .build();
    let err = ApplicationContext::builder()
        .register_definition(one_def)
        .register_definition(two_def)
        .refresh()
        .err()
        .unwrap();
    assert!(
        matches!(
            err.as_beans(),
            Some(BeansError::BeanCreation { name, .. }) if name == "two"
        ),
        "{err}"
    );
    assert!(err.to_string().contains("two"), "{err}");
    assert!(one.initialized.load(Ordering::SeqCst));
    assert!(one.destroyed.load(Ordering::SeqCst));
}

// ---------------------------------------------------------------- bean registrars

pub struct Foo;

pub struct Bar {
    pub foo: Arc<Foo>,
}

#[derive(Default)]
pub struct Init {
    pub initialized: AtomicBool,
}

/// Spring's `SampleBeanRegistrar`.
struct SampleBeanRegistrar;

impl ApplicationContextInitializer for SampleBeanRegistrar {
    fn initialize(&self, builder: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
        let bf = builder.bean_factory();
        bf.register_bean_definition(
            BeanDefinition::builder::<Foo>("foo")
                .supplier(|| Arc::new(Foo))
                .build(),
        )?;
        bf.register_alias("foo", "fooAlias")?;
        bf.register_bean_definition(
            BeanDefinition::builder::<Bar>("bar")
                .factory(|bf| {
                    Ok(Arc::new(Bar {
                        foo: bf.get_bean::<Foo>()?,
                    }))
                })
                .prototype()
                .lazy()
                .build(),
        )?;
        let env = builder.get_environment();
        if env.matches_profiles(&["baz"])? {
            builder.bean_factory().register_bean_definition(
                BeanDefinition::builder::<String>("baz")
                    .supplier(|| Arc::new("Hello World!".to_string()))
                    .build(),
            )?;
        }
        builder.bean_factory().register_bean_definition(
            BeanDefinition::builder::<Init>("init")
                .supplier(|| Arc::new(Init::default()))
                .init_fn(|i| {
                    i.initialized.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .build(),
        )?;
        Ok(())
    }
}

#[test]
fn generic_application_context_tests__bean_registrar() {
    let context = ApplicationContext::builder()
        .initializer(Arc::new(SampleBeanRegistrar))
        .refresh()
        .unwrap();
    assert!(Arc::ptr_eq(
        &context.get_bean::<Bar>().unwrap().foo,
        &context.get_bean::<Foo>().unwrap()
    ));
    context.close();
}

pub struct CFoo {
    pub bar: Arc<CBar>,
}

pub struct CBar {
    pub foo: Arc<CFoo>,
}

/// Spring's `CircularBeanRegistrar`.
struct CircularBeanRegistrar;

impl ApplicationContextInitializer for CircularBeanRegistrar {
    fn initialize(&self, builder: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
        let bf = builder.bean_factory();
        bf.register_bean_definition(
            BeanDefinition::builder::<CFoo>("foo")
                .factory(|bf| {
                    Ok(Arc::new(CFoo {
                        bar: bf.get_bean::<CBar>()?,
                    }))
                })
                .build(),
        )?;
        bf.register_alias("foo", "fooAlias")?;
        bf.register_bean_definition(
            BeanDefinition::builder::<CBar>("bar")
                .factory(|bf| {
                    Ok(Arc::new(CBar {
                        foo: bf.get_bean::<CFoo>()?,
                    }))
                })
                .prototype()
                .lazy()
                .build(),
        )?;
        Ok(())
    }
}

#[test]
fn generic_application_context_tests__bean_registrar_with_circular_reference() {
    let err = ApplicationContext::builder()
        .initializer(Arc::new(CircularBeanRegistrar))
        .refresh()
        .err()
        .unwrap();
    let beans = err.as_beans().expect("bean error");
    assert!(matches!(beans, BeansError::BeanCreation { .. }), "{err}");
    assert!(
        matches!(
            beans.root_cause(),
            BeansError::BeanCurrentlyInCreation { .. }
        ),
        "{err}"
    );
}

/// Spring's `OverridingBeanRegistrar`.
struct OverridingBeanRegistrar;

impl ApplicationContextInitializer for OverridingBeanRegistrar {
    fn initialize(&self, builder: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
        for _ in 0..2 {
            builder.bean_factory().register_bean_definition(
                BeanDefinition::builder::<Foo>("foo")
                    .supplier(|| Arc::new(Foo))
                    .build(),
            )?;
        }
        Ok(())
    }
}

#[test]
fn generic_application_context_tests__bean_registrar_with_definition_override() {
    let err = ApplicationContext::builder()
        .allow_bean_definition_overriding(false)
        .initializer(Arc::new(OverridingBeanRegistrar))
        .refresh()
        .err()
        .unwrap();
    assert!(
        matches!(
            err.as_beans(),
            Some(BeansError::BeanDefinitionOverride { name }) if name == "foo"
        ),
        "{err}"
    );
}
