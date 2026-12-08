//! Ported from `org.springframework.beans.factory.annotation.InjectAnnotationBeanPostProcessorTests`
//! (JSR-330 `@Inject` / `@Named` / `jakarta.inject.Provider`).
//!
//! As in `ported_autowired_annotation_bean_post_processor_tests.rs`, every injection point is
//! resolved through `spec::Injectable` with the member name: `@Inject T` -> `Arc<T>`,
//! `@Nullable` / `Optional<T>` -> `Option<Arc<T>>`, arrays/collections -> `Vec<Arc<T>>`,
//! `Provider<T>` -> `ObjectProvider<T>` (with `@Named` as the qualifier).
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_beans::spec::Injectable;
use ultrafast_beans::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, DefinitionBuilder, ObjectProvider,
};

trait ITestBean: Send + Sync {}

#[derive(Default)]
struct TestBean;

impl ITestBean for TestBean {}

#[derive(Default)]
struct NestedTestBean;

fn bf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

/// Spring: `bf.registerSingleton(name, obj)` for a `TestBean`.
fn register_tb(bf: &DefaultListableBeanFactory, name: &str, t: &Arc<TestBean>) {
    let t = t.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>(name)
            .supplier(move || t.clone())
            .provides::<dyn ITestBean>(|t| t)
            .build(),
    )
    .unwrap();
}

fn register_nested(bf: &DefaultListableBeanFactory, name: &str, n: &Arc<NestedTestBean>) {
    let n = n.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>(name)
            .supplier(move || n.clone())
            .build(),
    )
    .unwrap();
}

/// Spring: `new RootBeanDefinition(TestBean.class)`.
fn tb_def(name: &str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name)
        .supplier(|| Arc::new(TestBean))
        .provides::<dyn ITestBean>(|t| t)
}

fn r<T: Injectable>(bf: &DefaultListableBeanFactory, member: &str) -> Result<T, BeansError> {
    T::resolve(bf, None, Some(member))
}

fn same_dyn(a: &Option<Arc<dyn ITestBean>>, b: &Arc<TestBean>) -> bool {
    a.as_ref()
        .is_some_and(|a| std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)))
}

fn same<T>(a: &Option<Arc<T>>, b: &Arc<T>) -> bool {
    a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
}

#[derive(Default)]
struct InjectionBean {
    test_bean: Option<Arc<TestBean>>,
    test_bean2: Option<Arc<TestBean>>,
    test_bean3: Option<Arc<dyn ITestBean>>,
    test_bean4: Option<Arc<dyn ITestBean>>,
    nested_test_bean: Option<Arc<NestedTestBean>>,
    nested_test_beans: Vec<Arc<NestedTestBean>>,
}

/// `ResourceInjectionBean`: `@Inject TestBean testBean`, `@Inject setTestBean2(TestBean)`.
fn resource_injection_bean(bf: &DefaultListableBeanFactory) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean: Some(r::<Arc<TestBean>>(bf, "testBean")?),
        test_bean2: Some(r::<Arc<TestBean>>(bf, "testBean2")?),
        ..Default::default()
    })
}

/// `TypedExtendedResourceInjectionBean`: adds `@Inject ITestBean testBean3`,
/// `@Inject setTestBean4(ITestBean)` and `@Inject NestedTestBean`.
fn extended_resource_injection_bean(
    bf: &DefaultListableBeanFactory,
) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean3: Some(r::<Arc<dyn ITestBean>>(bf, "testBean3")?),
        test_bean4: Some(r::<Arc<dyn ITestBean>>(bf, "testBean4")?),
        nested_test_bean: Some(r::<Arc<NestedTestBean>>(bf, "nestedTestBean")?),
        ..resource_injection_bean(bf)?
    })
}

fn annotated(
    f: fn(&DefaultListableBeanFactory) -> Result<InjectionBean, BeansError>,
) -> DefinitionBuilder<InjectionBean> {
    BeanDefinition::builder::<InjectionBean>("annotatedBean")
        .factory(move |bf| Ok(Arc::new(f(bf)?)))
}

fn get(bf: &DefaultListableBeanFactory) -> Arc<InjectionBean> {
    bf.get_bean_named::<InjectionBean>("annotatedBean").unwrap()
}

#[test]
fn inject_annotation_bean_post_processor_tests__incomplete_bean_definition() {
    let bf = bf();
    bf.register_bean_definition(BeanDefinition::builder::<TestBean>("testBean").build())
        .unwrap();
    let err = bf.get_bean_instance("testBean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(err.root_cause(), BeansError::IllegalState(_)));
}

#[test]
fn inject_annotation_bean_post_processor_tests__resource_injection() {
    let bf = bf();
    bf.register_bean_definition(annotated(resource_injection_bean).prototype().build())
        .unwrap();
    let t = Arc::new(TestBean);
    register_tb(&bf, "testBean", &t);
    for _ in 0..2 {
        let bean = get(&bf);
        assert!(same(&bean.test_bean, &t));
        assert!(same(&bean.test_bean2, &t));
    }
}

#[test]
fn inject_annotation_bean_post_processor_tests__extended_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated(extended_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = Arc::new(TestBean);
    register_tb(&bf, "testBean", &t);
    let ntb = Arc::new(NestedTestBean);
    register_nested(&bf, "nestedTestBean", &ntb);
    for _ in 0..2 {
        let bean = get(&bf);
        assert!(same(&bean.test_bean, &t));
        assert!(same(&bean.test_bean2, &t));
        assert!(same_dyn(&bean.test_bean3, &t));
        assert!(same_dyn(&bean.test_bean4, &t));
        assert!(same(&bean.nested_test_bean, &ntb));
    }
}

/// `ConstructorResourceInjectionBean`: `@Inject` constructor `(ITestBean testBean4,
/// NestedTestBean nestedTestBean, ConfigurableListableBeanFactory)`, plus `@Inject ITestBean
/// testBean3` and the inherited members.
#[test]
fn inject_annotation_bean_post_processor_tests__constructor_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated(|bf| {
            Ok(InjectionBean {
                test_bean3: Some(r::<Arc<dyn ITestBean>>(bf, "testBean3")?),
                test_bean4: Some(r::<Arc<dyn ITestBean>>(bf, "testBean4")?),
                nested_test_bean: Some(r::<Arc<NestedTestBean>>(bf, "nestedTestBean")?),
                ..resource_injection_bean(bf)?
            })
        })
        .prototype()
        .build(),
    )
    .unwrap();
    let t = Arc::new(TestBean);
    register_tb(&bf, "testBean", &t);
    let ntb = Arc::new(NestedTestBean);
    register_nested(&bf, "nestedTestBean", &ntb);
    for _ in 0..2 {
        let bean = get(&bf);
        assert!(same(&bean.test_bean, &t));
        assert!(same(&bean.test_bean2, &t));
        assert!(same_dyn(&bean.test_bean3, &t));
        assert!(same_dyn(&bean.test_bean4, &t));
        assert!(same(&bean.nested_test_bean, &ntb));
    }
}

#[test]
fn inject_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_as_collection()
 {
    // `ConstructorsCollectionResourceInjectionBean`: `@Inject (ITestBean testBean4,
    // List<NestedTestBean> nestedTestBeans)`.
    let bf = bf();
    bf.register_bean_definition(
        annotated(|bf| {
            Ok(InjectionBean {
                test_bean4: Some(r::<Arc<dyn ITestBean>>(bf, "testBean4")?),
                nested_test_beans: r(bf, "nestedTestBeans")?,
                ..Default::default()
            })
        })
        .build(),
    )
    .unwrap();
    let t = Arc::new(TestBean);
    register_tb(&bf, "testBean", &t);
    let n1 = Arc::new(NestedTestBean);
    register_nested(&bf, "nestedTestBean1", &n1);
    let n2 = Arc::new(NestedTestBean);
    register_nested(&bf, "nestedTestBean2", &n2);
    let bean = get(&bf);
    assert!(bean.test_bean3.is_none());
    assert!(same_dyn(&bean.test_bean4, &t));
    let got: Vec<_> = bean.nested_test_beans.iter().map(Arc::as_ptr).collect();
    assert_eq!(got, [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]);
}

#[test]
fn inject_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_and_fallback()
 {
    // `ConstructorsResourceInjectionBean`: the `@Inject` constructor is `(ITestBean testBean3)`.
    let bf = bf();
    bf.register_bean_definition(
        annotated(|bf| {
            Ok(InjectionBean {
                test_bean3: Some(r::<Arc<dyn ITestBean>>(bf, "testBean3")?),
                ..Default::default()
            })
        })
        .build(),
    )
    .unwrap();
    let t = Arc::new(TestBean);
    register_tb(&bf, "testBean", &t);
    let bean = get(&bf);
    assert!(same_dyn(&bean.test_bean3, &t));
    assert!(bean.test_bean4.is_none());
}

#[test]
fn inject_annotation_bean_post_processor_tests__annotated_default_constructor() {
    let bf = bf();
    bf.register_bean_definition(annotated(|_| Ok(InjectionBean::default())).build())
        .unwrap();
    assert!(bf.get_bean_instance("annotatedBean").is_ok());
}

// ------------------------------------------------------------------ Provider<T>

struct ProviderBean {
    provider: ObjectProvider<TestBean>,
}

fn provider_bean(qualifier: Option<&'static str>) -> DefinitionBuilder<ProviderBean> {
    BeanDefinition::builder::<ProviderBean>("annotatedBean").factory(move |bf| {
        Ok(Arc::new(ProviderBean {
            provider: ObjectProvider::<TestBean>::resolve(bf, qualifier, Some("testBeanFactory"))?,
        }))
    })
}

fn qualified_provider(with_second: bool, prototype: bool) {
    let bf = bf();
    let mut def = provider_bean(Some("testBean"));
    if prototype {
        def = def.prototype();
    }
    bf.register_bean_definition(def.build()).unwrap();
    bf.register_bean_definition(tb_def("testBean").qualifier("testBean").build())
        .unwrap();
    if with_second {
        bf.register_bean_definition(tb_def("testBean2").build())
            .unwrap();
    }
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    assert!(Arc::ptr_eq(&bean.provider.get_object().unwrap(), &t));
    if prototype {
        let another = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
        assert!(!Arc::ptr_eq(&bean, &another));
        assert!(Arc::ptr_eq(&another.provider.get_object().unwrap(), &t));
    }
}

#[test]
fn inject_annotation_bean_post_processor_tests__object_factory_injection() {
    qualified_provider(true, false);
}

#[test]
fn inject_annotation_bean_post_processor_tests__object_factory_qualifier_injection() {
    qualified_provider(false, false);
}

#[test]
fn inject_annotation_bean_post_processor_tests__object_factory_field_injection_into_prototype_bean()
{
    qualified_provider(true, true);
}

#[test]
fn inject_annotation_bean_post_processor_tests__object_factory_method_injection_into_prototype_bean()
 {
    qualified_provider(true, true);
}

// ------------------------------------------------------------------ @Nullable / Optional<T>

struct OptionalBean {
    test_bean: Option<Arc<TestBean>>,
}

fn optional_bean(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<OptionalBean>("annotatedBean")
            .factory(|bf| {
                Ok(Arc::new(OptionalBean {
                    test_bean: r(bf, "testBean")?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn optional_available() {
    let bf = bf();
    optional_bean(&bf);
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    let bean = bf.get_bean_named::<OptionalBean>("annotatedBean").unwrap();
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    assert!(same(&bean.test_bean, &t));
    assert!(
        bf.get_dependent_beans("testBean")
            .contains(&"annotatedBean".to_string())
    );
}

fn optional_not_available() {
    let bf = bf();
    optional_bean(&bf);
    let bean = bf.get_bean_named::<OptionalBean>("annotatedBean").unwrap();
    assert!(bean.test_bean.is_none());
}

#[test]
fn inject_annotation_bean_post_processor_tests__nullable_field_injection_with_bean_available() {
    optional_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__nullable_field_injection_with_bean_not_available() {
    optional_not_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__nullable_method_injection_with_bean_available() {
    optional_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__nullable_method_injection_with_bean_not_available()
{
    optional_not_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_field_injection_with_bean_available() {
    optional_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_field_injection_with_bean_not_available() {
    optional_not_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_method_injection_with_bean_available() {
    optional_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_method_injection_with_bean_not_available()
{
    optional_not_available();
}

// ------------------------------------------------------------------ Provider<Optional<T>>

fn provider_of_optional(available: bool) {
    let bf = bf();
    bf.register_bean_definition(provider_bean(None).build())
        .unwrap();
    if available {
        bf.register_bean_definition(tb_def("testBean").build())
            .unwrap();
    }
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let got = bean.provider.get_if_available().unwrap();
    if available {
        let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
        assert!(same(&got, &t));
        assert!(
            !bf.get_dependent_beans("testBean")
                .contains(&"annotatedBean".to_string())
        );
    } else {
        assert!(got.is_none());
    }
}

#[test]
fn inject_annotation_bean_post_processor_tests__provider_of_optional_field_injection_with_bean_available()
 {
    provider_of_optional(true);
}

#[test]
fn inject_annotation_bean_post_processor_tests__provider_of_optional_field_injection_with_bean_not_available()
 {
    provider_of_optional(false);
}

#[test]
fn inject_annotation_bean_post_processor_tests__provider_of_optional_method_injection_with_bean_available()
 {
    provider_of_optional(true);
}

#[test]
fn inject_annotation_bean_post_processor_tests__provider_of_optional_method_injection_with_bean_not_available()
 {
    provider_of_optional(false);
}

// ------------------------------------------------------------------ Optional<List<T>>

/// `Optional<List<TestBean>>` becomes `Vec<Arc<TestBean>>` (an absent list is an empty `Vec`;
/// the not-available variants are listed in the gaps file).
struct ListBean {
    test_beans: Vec<Arc<TestBean>>,
}

fn optional_list_available() {
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<ListBean>("annotatedBean")
            .factory(|bf| {
                Ok(Arc::new(ListBean {
                    test_beans: r(bf, "testBean")?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    let bean = bf.get_bean_named::<ListBean>("annotatedBean").unwrap();
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    assert_eq!(bean.test_beans.len(), 1);
    assert!(Arc::ptr_eq(&bean.test_beans[0], &t));
    assert!(
        bf.get_dependent_beans("testBean")
            .contains(&"annotatedBean".to_string())
    );
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_list_field_injection_with_bean_available()
{
    optional_list_available();
}

#[test]
fn inject_annotation_bean_post_processor_tests__optional_list_method_injection_with_bean_available()
{
    optional_list_available();
}
