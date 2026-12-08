//! Ported from `org.springframework.beans.factory.DefaultListableBeanFactoryTests` (the methods
//! not covered by `default_listable_bean_factory_tests.rs`).
//!
//! Spring's `RootBeanDefinition(X.class)` with property values / autowire modes becomes a
//! `BeanDefinition` whose factory resolves its collaborators the way generated code does
//! (`inject` = by type, `inject` with a field name = by type with name fallback,
//! `get_bean_named` = `RuntimeBeanReference` by name, `inject_all` = array/collection autowiring).
//! Spring's `getBean(Class, Object... args)` overloads have no equivalent (see the gaps file);
//! only the no-args assertions of those tests are ported.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_beans::spec::{DestroySpecific, Probe};
use ultrafast_beans::{
    BeanDefinition, BeanPostProcessor, BeansError, BoxError, DefaultListableBeanFactory,
    DefinitionBuilder, DisposableBean, Instance, instance,
};
use ultrafast_core::TypeKey;
use ultrafast_core::order::{HIGHEST_PRECEDENCE, LOWEST_PRECEDENCE};

fn lbf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

#[derive(Default)]
struct TestBean {
    name: String,
}

fn test_bean(name: &str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name).supplier(TestBean::default_arc)
}

impl TestBean {
    fn default_arc() -> Arc<TestBean> {
        Arc::new(TestBean::default())
    }
}

#[derive(Default)]
struct NestedTestBean {
    company: String,
}

/// `TestBean` with a `spouse`/`doctor` collaborator.
struct RefBean {
    _spouse: Option<Arc<TestBean>>,
    doctor: Option<Arc<NestedTestBean>>,
}

/// Spring: `ConstructorDependency` (bean name via `BeanNameAware`, spouse age from the
/// constructor argument).
struct ConstructorDependency {
    bean_name: Mutex<Option<String>>,
    spouse_age: i32,
}

impl ConstructorDependency {
    fn name(&self) -> Option<String> {
        self.bean_name.lock().unwrap().clone()
    }
}

fn constructor_dependency(name: &str, age: i32) -> DefinitionBuilder<ConstructorDependency> {
    BeanDefinition::builder::<ConstructorDependency>(name)
        .supplier(move || {
            Arc::new(ConstructorDependency {
                bean_name: Mutex::new(None),
                spouse_age: age,
            })
        })
        .aware(|t: &ConstructorDependency, n: &str| {
            *t.bean_name.lock().unwrap() = Some(n.to_string())
        })
}

#[test]
fn default_listable_bean_factory_tests__empty() {
    let bf = lbf();
    assert!(bf.get_bean_definition_names().is_empty());
    assert_eq!(bf.get_bean_definition_count(), 0);
}

#[test]
fn default_listable_bean_factory_tests__concurrent_bean_definition_removal() {
    const MAX: usize = 200;
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(false);
    for i in 0..MAX {
        bf.register_bean_definition(test_bean(&format!("test{i}")).build())
            .unwrap();
    }
    bf.pre_instantiate_singletons().unwrap();
    let errors = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for t in 0..8 {
            let bf = bf.clone();
            let errors = &errors;
            s.spawn(move || {
                for i in (t..MAX).step_by(8) {
                    if bf.remove_bean_definition(&format!("test{i}")).is_err() {
                        errors.fetch_add(1, Ordering::SeqCst);
                    }
                }
            });
        }
    });
    assert_eq!(errors.load(Ordering::SeqCst), 0);
    assert_eq!(bf.get_bean_definition_count(), 0);
}

fn ref_bean(
    name: &str,
    doctor: fn(&DefaultListableBeanFactory) -> Result<Arc<NestedTestBean>, BeansError>,
) -> BeanDefinition {
    BeanDefinition::builder::<RefBean>(name)
        .factory(move |bf| {
            Ok(Arc::new(RefBean {
                _spouse: None,
                doctor: Some(doctor(bf)?),
            }))
        })
        .build()
}

fn doc(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>("doc")
            .supplier(|| Arc::new(NestedTestBean::default()))
            .build(),
    )
    .unwrap();
}

#[test]
fn default_listable_bean_factory_tests__reference_by_name() {
    let bf = lbf();
    bf.register_bean_definition(ref_bean("self", |bf| {
        bf.get_bean_named::<NestedTestBean>("doc")
    }))
    .unwrap();
    doc(&bf);
    let me = bf.get_bean_named::<RefBean>("self").unwrap();
    let d = bf.get_bean_named::<NestedTestBean>("doc").unwrap();
    assert!(Arc::ptr_eq(me.doctor.as_ref().unwrap(), &d));
}

#[test]
fn default_listable_bean_factory_tests__reference_by_type() {
    let bf = lbf();
    bf.register_bean_definition(ref_bean("self", |bf| {
        bf.inject::<NestedTestBean>(None, None)
    }))
    .unwrap();
    doc(&bf);
    let me = bf.get_bean_named::<RefBean>("self").unwrap();
    let d = bf.get_bean_named::<NestedTestBean>("doc").unwrap();
    assert!(Arc::ptr_eq(me.doctor.as_ref().unwrap(), &d));
}

#[test]
fn default_listable_bean_factory_tests__reference_by_autowire() {
    let bf = lbf();
    bf.register_bean_definition(ref_bean("self", |bf| {
        bf.inject::<NestedTestBean>(None, Some("doctor"))
    }))
    .unwrap();
    doc(&bf);
    let me = bf.get_bean_named::<RefBean>("self").unwrap();
    let d = bf.get_bean_named::<NestedTestBean>("doc").unwrap();
    assert!(Arc::ptr_eq(me.doctor.as_ref().unwrap(), &d));
}

struct ArrayHolder {
    string_array: Vec<Arc<String>>,
}

#[test]
fn default_listable_bean_factory_tests__array_reference_by_autowire() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<ArrayHolder>("self")
            .factory(|bf| {
                Ok(Arc::new(ArrayHolder {
                    string_array: bf.inject_all::<String>(None)?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_singleton("string1", Arc::new("A".to_string()))
        .unwrap();
    bf.register_singleton("string2", Arc::new("B".to_string()))
        .unwrap();
    let me = bf.get_bean_named::<ArrayHolder>("self").unwrap();
    let mut values: Vec<&str> = me.string_array.iter().map(|s| s.as_str()).collect();
    values.sort();
    assert_eq!(values, ["A", "B"]);
}

#[test]
fn default_listable_bean_factory_tests__unresolved_reference() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<RefBean>("kerry")
            .factory(|bf| {
                Ok(Arc::new(RefBean {
                    _spouse: Some(bf.get_bean_named::<TestBean>("rod")?),
                    doctor: None,
                }))
            })
            .build(),
    )
    .unwrap();
    let err = bf
        .get_bean_instance("kerry")
        .expect_err("unresolved reference");
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(err.is_no_such_bean_definition());
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_with_none_found() {
    let bf = lbf();
    let err = bf.get_bean::<ConstructorDependency>().err().unwrap();
    assert!(matches!(err, BeansError::NoSuchBeanDefinition { .. }));
    let provider = bf.get_bean_provider::<ConstructorDependency>();
    assert!(matches!(
        provider.get_object().err().unwrap(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
    assert!(provider.get_if_available().unwrap().is_none());
    assert!(provider.get_if_unique().unwrap().is_none());
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_defined_in_parent() {
    let parent = lbf();
    parent
        .register_bean_definition(constructor_dependency("bd1", 99).build())
        .unwrap();
    let bf = DefaultListableBeanFactory::with_parent(parent);
    let bean = bf.get_bean::<ConstructorDependency>().unwrap();
    assert_eq!(bean.name().as_deref(), Some("bd1"));
    assert_eq!(bean.spouse_age, 99);
    let provider = bf.get_bean_provider::<ConstructorDependency>();
    for b in [
        provider.get_object().unwrap(),
        provider.get_if_available().unwrap().unwrap(),
        provider.get_if_unique().unwrap().unwrap(),
    ] {
        assert_eq!(b.name().as_deref(), Some("bd1"));
        assert_eq!(b.spouse_age, 99);
    }
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_with_ambiguity() {
    let bf = lbf();
    bf.register_bean_definition(constructor_dependency("bd1", 99).build())
        .unwrap();
    bf.register_bean_definition(constructor_dependency("bd2", 43).build())
        .unwrap();
    assert!(matches!(
        bf.get_bean::<ConstructorDependency>().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    let provider = bf.get_bean_provider::<ConstructorDependency>();
    assert!(matches!(
        provider.get_object().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(matches!(
        provider.get_if_available().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(provider.get_if_unique().unwrap().is_none());
    let resolved = provider.stream().unwrap();
    assert_eq!(resolved.len(), 2);
    let bd1 = bf.get_bean_named::<ConstructorDependency>("bd1").unwrap();
    let bd2 = bf.get_bean_named::<ConstructorDependency>("bd2").unwrap();
    assert!(resolved.iter().any(|r| Arc::ptr_eq(r, &bd1)));
    assert!(resolved.iter().any(|r| Arc::ptr_eq(r, &bd2)));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_with_primary() {
    let bf = lbf();
    bf.register_bean_definition(constructor_dependency("bd1", 99).build())
        .unwrap();
    bf.register_bean_definition(constructor_dependency("bd2", 43).primary().build())
        .unwrap();
    let bean = bf.get_bean::<ConstructorDependency>().unwrap();
    assert_eq!(bean.name().as_deref(), Some("bd2"));
    assert_eq!(bean.spouse_age, 43);
    let provider = bf.get_bean_provider::<ConstructorDependency>();
    for b in [
        provider.get_object().unwrap(),
        provider.get_if_available().unwrap().unwrap(),
        provider.get_if_unique().unwrap().unwrap(),
    ] {
        assert_eq!(b.name().as_deref(), Some("bd2"));
        assert_eq!(b.spouse_age, 43);
    }
    let resolved = provider.stream().unwrap();
    assert_eq!(resolved.len(), 2);
    let bd1 = bf.get_bean_named::<ConstructorDependency>("bd1").unwrap();
    assert!(resolved.iter().any(|r| Arc::ptr_eq(r, &bd1)));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_with_multiple_primary() {
    let bf = lbf();
    bf.register_bean_definition(constructor_dependency("bd1", 99).primary().build())
        .unwrap();
    bf.register_bean_definition(constructor_dependency("bd2", 43).primary().build())
        .unwrap();
    let err = bf.get_bean::<ConstructorDependency>().err().unwrap();
    assert!(matches!(err, BeansError::NoUniqueBeanDefinition { .. }));
    assert!(
        err.to_string()
            .ends_with("more than one 'primary' bean found among candidates: [bd1, bd2]"),
        "{err}"
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_instance_filters_out_non_autowire_candidates()
 {
    let bf = lbf();
    bf.register_bean_definition(constructor_dependency("bd1", 99).build())
        .unwrap();
    bf.register_bean_definition(
        constructor_dependency("na1", 21)
            .autowire_candidate(false)
            .build(),
    )
    .unwrap();
    let actual = bf.get_bean::<ConstructorDependency>().unwrap();
    assert_eq!(actual.name().as_deref(), Some("bd1"));
    bf.register_bean_definition(constructor_dependency("bd2", 43).build())
        .unwrap();
    assert!(matches!(
        bf.get_bean::<TestBean>().err().unwrap(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

/// Spring: `DependenciesBean` autowired by type (`spouse`).
struct DependenciesBean {
    spouse: Option<Arc<TestBean>>,
}

fn dependencies_bean(name: &str, required: bool) -> BeanDefinition {
    BeanDefinition::builder::<DependenciesBean>(name)
        .factory(move |bf| {
            let spouse = if required {
                Some(bf.inject::<TestBean>(None, Some("spouse"))?)
            } else {
                bf.inject_optional::<TestBean>(None, Some("spouse"))?
            };
            Ok(Arc::new(DependenciesBean { spouse }))
        })
        .build()
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_bean_definition(dependencies_bean("bean", true))
        .unwrap();
    let bean = bf.get_bean_named::<DependenciesBean>("bean").unwrap();
    let test = bf.get_bean_named::<TestBean>("test").unwrap();
    assert!(Arc::ptr_eq(bean.spouse.as_ref().unwrap(), &test));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_dependency_check() {
    let bf = lbf();
    bf.register_bean_definition(dependencies_bean("bean", true))
        .unwrap();
    let err = bf.get_bean_named::<DependenciesBean>("bean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_no_dependency_check() {
    let bf = lbf();
    bf.register_bean_definition(dependencies_bean("bean", false))
        .unwrap();
    let bean = bf.get_bean_named::<DependenciesBean>("bean").unwrap();
    assert!(bean.spouse.is_none());
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_two_primary_candidates_in_one_ancestor()
 {
    let parent = lbf();
    parent
        .register_bean_definition(test_bean("test").primary().build())
        .unwrap();
    parent
        .register_bean_definition(test_bean("spouse").primary().build())
        .unwrap();
    let bf = DefaultListableBeanFactory::with_parent(parent);
    bf.register_bean_definition(dependencies_bean("bean", true))
        .unwrap();
    let err = bf.get_bean_named::<DependenciesBean>("bean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
}

/// Spring: `ConstructorDependenciesBean(TestBean spouse1, TestBean spouse2)`.
struct ConstructorDependenciesBean {
    spouse1: Arc<TestBean>,
    spouse2: Option<Arc<TestBean>>,
}

#[test]
fn default_listable_bean_factory_tests__autowire_constructor() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("spouse").build())
        .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<ConstructorDependenciesBean>("bean")
            .factory(|bf| {
                Ok(Arc::new(ConstructorDependenciesBean {
                    spouse1: bf.inject::<TestBean>(None, Some("spouse1"))?,
                    spouse2: None,
                }))
            })
            .build(),
    )
    .unwrap();
    let bean = bf
        .get_bean_named::<ConstructorDependenciesBean>("bean")
        .unwrap();
    let spouse = bf.get_bean_named::<TestBean>("spouse").unwrap();
    assert!(Arc::ptr_eq(&bean.spouse1, &spouse));
    assert!(Arc::ptr_eq(&bf.get_bean::<TestBean>().unwrap(), &spouse));
}

#[test]
fn default_listable_bean_factory_tests__autowire_preferred_constructors() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("spouse1").build())
        .unwrap();
    bf.register_bean_definition(test_bean("spouse2").build())
        .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<ConstructorDependenciesBean>("bean")
            .factory(|bf| {
                Ok(Arc::new(ConstructorDependenciesBean {
                    spouse1: bf.inject::<TestBean>(None, Some("spouse1"))?,
                    spouse2: Some(bf.inject::<TestBean>(None, Some("spouse2"))?),
                }))
            })
            .build(),
    )
    .unwrap();
    let bean = bf.get_bean::<ConstructorDependenciesBean>().unwrap();
    let spouse1 = bf.get_bean_named::<TestBean>("spouse1").unwrap();
    let spouse2 = bf.get_bean_named::<TestBean>("spouse2").unwrap();
    assert!(Arc::ptr_eq(&bean.spouse1, &spouse1));
    assert!(Arc::ptr_eq(bean.spouse2.as_ref().unwrap(), &spouse2));
}

#[test]
fn default_listable_bean_factory_tests__register_existing_singleton_with_autowire() {
    let bf = lbf();
    bf.register_bean_definition(dependencies_bean("test", true))
        .unwrap();
    let singleton = Arc::new(TestBean::default());
    bf.register_singleton("singletonObject", singleton.clone())
        .unwrap();
    assert!(bf.contains_bean("singletonObject"));
    assert!(bf.is_singleton("singletonObject").unwrap());
    assert_eq!(
        bf.get_type("singletonObject"),
        Some(TypeKey::of::<TestBean>())
    );
    assert!(bf.get_aliases("singletonObject").is_empty());
    let test = bf.get_bean_named::<DependenciesBean>("test").unwrap();
    assert!(Arc::ptr_eq(
        &bf.get_bean_named::<TestBean>("singletonObject").unwrap(),
        &singleton
    ));
    assert!(Arc::ptr_eq(test.spouse.as_ref().unwrap(), &singleton));
}

#[test]
fn default_listable_bean_factory_tests__bean_definition_overriding_with_constructor_argument_mismatch()
 {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(true);
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>("test")
            .supplier(|| {
                Arc::new(NestedTestBean {
                    company: "value1".into(),
                })
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>("test")
            .supplier(|| {
                Arc::new(NestedTestBean {
                    company: "value0".into(),
                })
            })
            .build(),
    )
    .unwrap();
    assert_eq!(bf.get_type("test"), Some(TypeKey::of::<NestedTestBean>()));
    assert_eq!(
        bf.get_bean_named::<NestedTestBean>("test").unwrap().company,
        "value0"
    );
}

#[test]
fn default_listable_bean_factory_tests__prototype_string_created_repeatedly() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<String>("string")
            .prototype()
            .supplier(|| Arc::new("value".to_string()))
            .build(),
    )
    .unwrap();
    let v1 = bf.get_bean_named::<String>("string").unwrap();
    let v2 = bf.get_bean_named::<String>("string").unwrap();
    assert_eq!(*v1, "value");
    assert_eq!(*v2, "value");
    assert!(!Arc::ptr_eq(&v1, &v2));
}

static DISPOSABLE_CLOSED: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct BeanWithDisposableBean;

impl DisposableBean for BeanWithDisposableBean {
    fn destroy(&self) -> Result<(), BoxError> {
        DISPOSABLE_CLOSED.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Returns a different object of the bean's type from `postProcessBeforeInitialization`.
struct Wrapping<T: Default + Send + Sync + 'static>(std::marker::PhantomData<T>);

impl<T: Default + Send + Sync + 'static> BeanPostProcessor for Wrapping<T> {
    fn post_process_before_initialization(
        &self,
        _bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        Ok(instance(Arc::new(T::default())))
    }
}

#[test]
fn default_listable_bean_factory_tests__bean_post_processor_with_wrapped_object_and_disposable_bean()
 {
    let bf = lbf();
    let destroy = Probe::<BeanWithDisposableBean>::new()
        .destroy_callback()
        .expect("DisposableBean detected");
    bf.register_bean_definition(
        BeanDefinition::builder::<BeanWithDisposableBean>("test")
            .supplier(|| Arc::new(BeanWithDisposableBean))
            .destroy(destroy)
            .build(),
    )
    .unwrap();
    bf.add_bean_post_processor(Arc::new(Wrapping::<BeanWithDisposableBean>(
        std::marker::PhantomData,
    )));
    DISPOSABLE_CLOSED.store(0, Ordering::SeqCst);
    bf.pre_instantiate_singletons().unwrap();
    assert!(bf.destroy_singletons().is_empty());
    assert_eq!(
        DISPOSABLE_CLOSED.load(Ordering::SeqCst),
        1,
        "Destroy method invoked"
    );
}

static CLOSE_COUNT: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct BeanWithDestroyMethod;

impl BeanWithDestroyMethod {
    fn close(&self) -> Result<(), BoxError> {
        CLOSE_COUNT.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn default_listable_bean_factory_tests__bean_post_processor_with_wrapped_object_and_destroy_method()
{
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<BeanWithDestroyMethod>("test")
            .supplier(|| Arc::new(BeanWithDestroyMethod))
            .destroy_fn(BeanWithDestroyMethod::close)
            .build(),
    )
    .unwrap();
    bf.add_bean_post_processor(Arc::new(Wrapping::<BeanWithDestroyMethod>(
        std::marker::PhantomData,
    )));
    CLOSE_COUNT.store(0, Ordering::SeqCst);
    bf.pre_instantiate_singletons().unwrap();
    assert!(bf.destroy_singletons().is_empty());
    assert_eq!(
        CLOSE_COUNT.load(Ordering::SeqCst),
        1,
        "Destroy methods invoked"
    );
}

#[test]
fn default_listable_bean_factory_tests__order_from_attribute() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("bean1")
            .supplier(|| {
                Arc::new(TestBean {
                    name: "lowest".into(),
                })
            })
            .order(LOWEST_PRECEDENCE)
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("bean2")
            .prototype()
            .supplier(|| {
                Arc::new(TestBean {
                    name: "highest".into(),
                })
            })
            .order(HIGHEST_PRECEDENCE)
            .build(),
    )
    .unwrap();
    let names: Vec<String> = bf
        .get_bean_provider::<TestBean>()
        .ordered_stream()
        .unwrap()
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(names, ["highest", "lowest"]);
}
