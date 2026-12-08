//! Ported from `org.springframework.beans.factory.annotation.AutowiredAnnotationBeanPostProcessorTests`.
//!
//! Spring's annotated test beans become Rust structs whose bean factory resolves every
//! `@Autowired` member through `spec::Injectable`, exactly as `#[component]` generated code
//! does: `Arc<T>` for a required member, `Option<Arc<T>>` for `required = false` / `@Nullable` /
//! `Optional<T>`, `Vec<Arc<T>>` for arrays, lists and varargs, `ObjectProvider<T>` for
//! `ObjectFactory`/`ObjectProvider`. The member name is passed as the injection-point name.
//! `registerSingleton(name, obj)` becomes a definition whose supplier returns the same `Arc`
//! (so identity assertions hold) and that is exposed as `dyn ITestBean` where the Java class
//! implements `ITestBean`.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_beans::spec::{Injectable, InstanceOrder};
use ultrafast_beans::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, DefinitionBuilder, ObjectProvider,
};
use ultrafast_core::Order;

trait ITestBean: Send + Sync {}

#[derive(Default)]
struct TestBean {
    name: String,
}

impl ITestBean for TestBean {}

#[derive(Default)]
struct IndexedTestBean;

#[derive(Default)]
struct NestedTestBean {
    order: i32,
}

fn tb(name: &str) -> Arc<TestBean> {
    Arc::new(TestBean { name: name.into() })
}

fn bf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

/// Spring: `bf.registerSingleton(name, testBean)`.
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

/// Spring: `bf.registerBeanDefinition(name, new RootBeanDefinition(TestBean.class))`.
fn tb_def(name: &str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name)
        .supplier(|| Arc::new(TestBean::default()))
        .provides::<dyn ITestBean>(|t| t)
}

fn register_def<T: Send + Sync + 'static>(bf: &DefaultListableBeanFactory, name: &str, v: &Arc<T>) {
    let v = v.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<T>(name)
            .supplier(move || v.clone())
            .build(),
    )
    .unwrap();
}

/// A `NestedTestBean` singleton with a fixed `@Order` (Spring: `FixedOrder1NestedTestBean`).
fn register_fixed_order(
    bf: &DefaultListableBeanFactory,
    name: &str,
    v: &Arc<NestedTestBean>,
    o: i32,
) {
    let v = v.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>(name)
            .supplier(move || v.clone())
            .order(o)
            .build(),
    )
    .unwrap();
}

/// A `NestedTestBean` singleton implementing `Ordered` (Spring: `OrderedNestedTestBean`).
fn register_ordered(bf: &DefaultListableBeanFactory, name: &str, v: &Arc<NestedTestBean>) {
    let v = v.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<NestedTestBean>(name)
            .supplier(move || v.clone())
            .extension(InstanceOrder::new::<NestedTestBean>(|n| {
                Order::ordered(n.order)
            }))
            .build(),
    )
    .unwrap();
}

fn r<T: Injectable>(bf: &DefaultListableBeanFactory, member: &str) -> Result<T, BeansError> {
    T::resolve(bf, None, Some(member))
}

fn same<T: ?Sized>(a: &Option<Arc<T>>, b: &Arc<T>) -> bool {
    a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
}

fn same_dyn(a: &Option<Arc<dyn ITestBean>>, b: &Arc<TestBean>) -> bool {
    a.as_ref()
        .is_some_and(|a| std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)))
}

fn ptrs<T>(v: &[Arc<T>]) -> Vec<*const T> {
    v.iter().map(Arc::as_ptr).collect()
}

// ------------------------------------------------------------------ ResourceInjectionBean family

/// Spring: `ResourceInjectionBean` / `OptionalResourceInjectionBean` /
/// `OptionalCollectionResourceInjectionBean` / `TypedExtendedResourceInjectionBean`.
#[derive(Default)]
struct InjectionBean {
    test_bean: Option<Arc<TestBean>>,
    test_bean2: Option<Arc<TestBean>>,
    test_bean3: Option<Arc<dyn ITestBean>>,
    test_bean4: Option<Arc<dyn ITestBean>>,
    indexed_test_bean: Option<Arc<IndexedTestBean>>,
    nested_test_bean: Option<Arc<NestedTestBean>>,
    nested_test_beans: Vec<Arc<NestedTestBean>>,
    nested_test_beans_field: Vec<Arc<NestedTestBean>>,
    destroyed: AtomicBool,
}

/// `ResourceInjectionBean`: `@Autowired(required = false) TestBean testBean` and
/// `@Autowired setTestBean2(@Nullable TestBean)`.
fn resource_injection_bean(bf: &DefaultListableBeanFactory) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean: r(bf, "testBean")?,
        test_bean2: r(bf, "testBean2")?,
        ..Default::default()
    })
}

/// `OptionalResourceInjectionBean`: adds optional `ITestBean testBean3/testBean4`,
/// `IndexedTestBean`, `NestedTestBean[]` (method and field).
fn optional_resource_injection_bean(
    bf: &DefaultListableBeanFactory,
) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean3: r(bf, "testBean3")?,
        test_bean4: r(bf, "testBean4")?,
        indexed_test_bean: r(bf, "indexedTestBean")?,
        nested_test_beans: r(bf, "nestedTestBeans")?,
        nested_test_beans_field: r(bf, "nestedTestBeansField")?,
        ..resource_injection_bean(bf)?
    })
}

/// `TypedExtendedResourceInjectionBean`: required `ITestBean testBean3/testBean4` and a
/// required `NestedTestBean`.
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
    name: &str,
    f: fn(&DefaultListableBeanFactory) -> Result<InjectionBean, BeansError>,
) -> DefinitionBuilder<InjectionBean> {
    BeanDefinition::builder::<InjectionBean>(name).factory(move |bf| Ok(Arc::new(f(bf)?)))
}

fn get(bf: &DefaultListableBeanFactory) -> Arc<InjectionBean> {
    bf.get_bean_named::<InjectionBean>("annotatedBean").unwrap()
}

#[test]
fn autowired_annotation_bean_post_processor_tests__incomplete_bean_definition() {
    let bf = bf();
    bf.register_bean_definition(BeanDefinition::builder::<TestBean>("testBean").build())
        .unwrap();
    let err = bf.get_bean_instance("testBean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(err.root_cause(), BeansError::IllegalState(_)));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    for _ in 0..2 {
        let bean = get(&bf);
        assert!(same(&bean.test_bean, &t));
        assert!(same(&bean.test_bean2, &t));
    }
    assert_eq!(bf.get_dependent_beans("testBean"), ["annotatedBean"]);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__extended_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", extended_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let ntb = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean", &ntb);
    for _ in 0..2 {
        let bean = get(&bf);
        assert!(same(&bean.test_bean, &t));
        assert!(same(&bean.test_bean2, &t));
        assert!(same_dyn(&bean.test_bean3, &t));
        assert!(same_dyn(&bean.test_bean4, &t));
        assert!(same(&bean.nested_test_bean, &ntb));
    }
    assert_eq!(bf.get_dependent_beans("testBean"), ["annotatedBean"]);
    assert_eq!(bf.get_dependent_beans("nestedTestBean"), ["annotatedBean"]);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__extended_resource_injection_with_destruction() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", extended_resource_injection_bean)
            .destroy_fn(|b: &InjectionBean| {
                b.destroyed.store(true, Ordering::SeqCst);
                Ok(())
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    let ntb = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean", &ntb);
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    let bean = get(&bf);
    assert!(same(&bean.test_bean, &t));
    assert!(same(&bean.test_bean2, &t));
    assert!(same_dyn(&bean.test_bean3, &t));
    assert!(same_dyn(&bean.test_bean4, &t));
    assert!(same(&bean.nested_test_bean, &ntb));
    assert_eq!(bf.get_dependent_beans("testBean"), ["annotatedBean"]);
    assert!(bf.destroy_singleton("testBean").is_empty());
    assert!(!bf.contains_singleton("testBean"));
    assert!(!bf.contains_singleton("annotatedBean"));
    assert!(bean.destroyed.load(Ordering::SeqCst));
}

fn register_optional_fixture(
    bf: &DefaultListableBeanFactory,
) -> (
    Arc<TestBean>,
    Arc<IndexedTestBean>,
    Arc<NestedTestBean>,
    Arc<NestedTestBean>,
) {
    let t = tb("");
    register_tb(bf, "testBean", &t);
    let itb = Arc::new(IndexedTestBean);
    register_def(bf, "indexedTestBean", &itb);
    let n1 = Arc::new(NestedTestBean::default());
    register_def(bf, "nestedTestBean1", &n1);
    let n2 = Arc::new(NestedTestBean::default());
    register_def(bf, "nestedTestBean2", &n2);
    (t, itb, n1, n2)
}

fn assert_all_tb(bean: &InjectionBean, t: &Arc<TestBean>) {
    assert!(same(&bean.test_bean, t));
    assert!(same(&bean.test_bean2, t));
    assert!(same_dyn(&bean.test_bean3, t));
    assert!(same_dyn(&bean.test_bean4, t));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__optional_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", optional_resource_injection_bean).build(),
    )
    .unwrap();
    let (t, itb, n1, n2) = register_optional_fixture(&bf);
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(&bean.indexed_test_bean, &itb));
    assert_eq!(
        ptrs(&bean.nested_test_beans),
        [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
    );
    assert_eq!(
        ptrs(&bean.nested_test_beans_field),
        [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__optional_resource_injection_with_bean_definition_removal()
 {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", optional_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    let itb = Arc::new(IndexedTestBean);
    register_def(&bf, "indexedTestBean", &itb);
    let n1 = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean1", &n1);
    let n2 = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean2", &n2);
    let check = |bean: &InjectionBean, name: Option<&str>| {
        match name {
            Some(n) => assert_all_tb(bean, &bf.get_bean_named::<TestBean>(n).unwrap()),
            None => {
                assert!(bean.test_bean.is_none());
                assert!(bean.test_bean2.is_none());
                assert!(bean.test_bean3.is_none());
                assert!(bean.test_bean4.is_none());
            }
        }
        assert!(same(&bean.indexed_test_bean, &itb));
        assert_eq!(
            ptrs(&bean.nested_test_beans),
            [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
        );
        assert_eq!(
            ptrs(&bean.nested_test_beans_field),
            [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
        );
    };
    check(&get(&bf), Some("testBean"));
    bf.remove_bean_definition("testBean").unwrap();
    bf.register_bean_definition(tb_def("testBeanX").build())
        .unwrap();
    check(&get(&bf), Some("testBeanX"));
    bf.remove_bean_definition("testBeanX").unwrap();
    check(&get(&bf), None);
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    check(&get(&bf), Some("testBean"));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__optional_collection_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", optional_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let (t, itb, n1, n2) = register_optional_fixture(&bf);
    let _ = get(&bf);
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(&bean.indexed_test_bean, &itb));
    assert_eq!(
        ptrs(&bean.nested_test_beans),
        [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
    );
    assert_eq!(
        ptrs(&bean.nested_test_beans_field),
        [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__optional_collection_resource_injection_with_single_element()
 {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", optional_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let itb = Arc::new(IndexedTestBean);
    register_def(&bf, "indexedTestBean", &itb);
    let n1 = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean1", &n1);
    let _ = get(&bf);
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(&bean.indexed_test_bean, &itb));
    assert_eq!(ptrs(&bean.nested_test_beans), [Arc::as_ptr(&n1)]);
    assert_eq!(ptrs(&bean.nested_test_beans_field), [Arc::as_ptr(&n1)]);
}

fn ordered_fixture(
    bf: &DefaultListableBeanFactory,
    annotation_order: bool,
) -> (
    Arc<TestBean>,
    Arc<IndexedTestBean>,
    Arc<NestedTestBean>,
    Arc<NestedTestBean>,
) {
    let t = tb("");
    register_tb(bf, "testBean", &t);
    let itb = Arc::new(IndexedTestBean);
    register_def(bf, "indexedTestBean", &itb);
    let n1 = Arc::new(NestedTestBean { order: 2 });
    let n2 = Arc::new(NestedTestBean { order: 1 });
    if annotation_order {
        register_fixed_order(bf, "nestedTestBean1", &n1, 2);
        register_fixed_order(bf, "nestedTestBean2", &n2, 1);
    } else {
        register_ordered(bf, "nestedTestBean1", &n1);
        register_ordered(bf, "nestedTestBean2", &n2);
    }
    (t, itb, n1, n2)
}

fn check_ordered(scope_prototype: bool, annotation_order: bool) {
    let bf = bf();
    let mut def = annotated("annotatedBean", optional_resource_injection_bean);
    if scope_prototype {
        def = def.prototype();
    }
    bf.register_bean_definition(def.build()).unwrap();
    let (t, itb, n1, n2) = ordered_fixture(&bf, annotation_order);
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(&bean.indexed_test_bean, &itb));
    assert_eq!(
        ptrs(&bean.nested_test_beans),
        [Arc::as_ptr(&n2), Arc::as_ptr(&n1)]
    );
    assert_eq!(
        ptrs(&bean.nested_test_beans_field),
        [Arc::as_ptr(&n2), Arc::as_ptr(&n1)]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__ordered_resource_injection() {
    check_ordered(false, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__annotation_ordered_resource_injection() {
    check_ordered(false, true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__ordered_collection_resource_injection() {
    check_ordered(true, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__annotation_ordered_collection_resource_injection()
 {
    check_ordered(true, true);
}

// ------------------------------------------------------------------ constructor injection

/// `ConstructorResourceInjectionBean`'s `@Autowired` constructor:
/// `(@Autowired(required = false) ITestBean testBean4, @Autowired(required = false) NestedTestBean
/// nestedTestBean, ConfigurableListableBeanFactory beanFactory)` plus the inherited members.
fn constructor_resource_injection_bean(
    bf: &DefaultListableBeanFactory,
) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean3: r(bf, "testBean3")?,
        test_bean4: r(bf, "testBean4")?,
        nested_test_bean: r(bf, "nestedTestBean")?,
        ..resource_injection_bean(bf)?
    })
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", constructor_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let ntb = Arc::new(NestedTestBean::default());
    register_def(&bf, "nestedTestBean", &ntb);
    for _ in 0..2 {
        let bean = get(&bf);
        assert_all_tb(&bean, &t);
        assert!(same(&bean.nested_test_bean, &ntb));
    }
    assert_eq!(bf.get_dependent_beans("testBean"), ["annotatedBean"]);
    assert_eq!(bf.get_dependent_beans("nestedTestBean"), ["annotatedBean"]);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_bean_definition_removal()
 {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", constructor_resource_injection_bean)
            .prototype()
            .build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let nested = |name: &str| {
        BeanDefinition::builder::<NestedTestBean>(name)
            .supplier(|| Arc::new(NestedTestBean::default()))
            .build()
    };
    bf.register_bean_definition(nested("nestedTestBean"))
        .unwrap();
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(
        &bean.nested_test_bean,
        &bf.get_bean_named::<NestedTestBean>("nestedTestBean")
            .unwrap()
    ));
    bf.remove_bean_definition("nestedTestBean").unwrap();
    bf.register_bean_definition(nested("nestedTestBeanX"))
        .unwrap();
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(
        &bean.nested_test_bean,
        &bf.get_bean_named::<NestedTestBean>("nestedTestBeanX")
            .unwrap()
    ));
    bf.remove_bean_definition("nestedTestBeanX").unwrap();
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(bean.nested_test_bean.is_none());
    bf.register_bean_definition(nested("nestedTestBean"))
        .unwrap();
    let bean = get(&bf);
    assert_all_tb(&bean, &t);
    assert!(same(
        &bean.nested_test_bean,
        &bf.get_bean_named::<NestedTestBean>("nestedTestBean")
            .unwrap()
    ));
}

/// The constructor Spring selects on `ConstructorsResourceInjectionBean` when every argument is
/// available: `(ITestBean testBean4, NestedTestBean[] nestedTestBeans)`.
fn constructors_resource_injection_bean(
    bf: &DefaultListableBeanFactory,
) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean4: Some(r::<Arc<dyn ITestBean>>(bf, "testBean4")?),
        nested_test_beans: r(bf, "nestedTestBeans")?,
        ..Default::default()
    })
}

fn multiple_candidates(annotation_order: bool) {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", constructors_resource_injection_bean).build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let n1 = Arc::new(NestedTestBean::default());
    let n2 = Arc::new(NestedTestBean::default());
    if annotation_order {
        register_fixed_order(&bf, "nestedTestBean1", &n1, 2);
        register_fixed_order(&bf, "nestedTestBean2", &n2, 1);
    } else {
        register_def(&bf, "nestedTestBean1", &n1);
        register_def(&bf, "nestedTestBean2", &n2);
    }
    let bean = get(&bf);
    assert!(bean.test_bean3.is_none());
    assert!(same_dyn(&bean.test_bean4, &t));
    let expected = if annotation_order {
        [Arc::as_ptr(&n2), Arc::as_ptr(&n1)]
    } else {
        [Arc::as_ptr(&n1), Arc::as_ptr(&n2)]
    };
    assert_eq!(ptrs(&bean.nested_test_beans), expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates()
 {
    multiple_candidates(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_ordered_candidates()
 {
    multiple_candidates(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_as_collection()
 {
    multiple_candidates(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_as_ordered_collection()
 {
    multiple_candidates(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_no_candidates_and_no_fallback()
 {
    // `ConstructorWithoutFallbackBean(@Autowired(required = false) ITestBean testBean3)`: the
    // only constructor must be invoked, so its argument is required.
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", |bf| {
            Ok(InjectionBean {
                test_bean3: Some(r::<Arc<dyn ITestBean>>(bf, "testBean3")?),
                ..Default::default()
            })
        })
        .build(),
    )
    .unwrap();
    let err = bf.get_bean_instance("annotatedBean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { ref name, .. } if name == "annotatedBean"));
    assert!(matches!(
        err.root_cause(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

/// `SingleConstructorVarargBean(ITestBean testBean, NestedTestBean... nestedTestBeans)` and
/// `SingleConstructorRequiredCollectionBean(ITestBean, List<NestedTestBean>)`.
fn single_constructor_collection_bean(
    bf: &DefaultListableBeanFactory,
) -> Result<InjectionBean, BeansError> {
    Ok(InjectionBean {
        test_bean3: Some(r::<Arc<dyn ITestBean>>(bf, "testBean")?),
        nested_test_beans: r(bf, "nestedTestBeans")?,
        ..Default::default()
    })
}

fn single_constructor(with_candidates: bool) {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", single_constructor_collection_bean).build(),
    )
    .unwrap();
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let n1 = Arc::new(NestedTestBean::default());
    let n2 = Arc::new(NestedTestBean::default());
    if with_candidates {
        register_fixed_order(&bf, "nestedTestBean1", &n1, 2);
        register_fixed_order(&bf, "nestedTestBean2", &n2, 1);
    }
    let bean = get(&bf);
    assert!(same_dyn(&bean.test_bean3, &t));
    if with_candidates {
        assert_eq!(
            ptrs(&bean.nested_test_beans),
            [Arc::as_ptr(&n2), Arc::as_ptr(&n1)]
        );
    } else {
        assert!(bean.nested_test_beans.is_empty());
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_multiple_candidates_as_required_vararg()
 {
    single_constructor(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_empty_vararg()
{
    single_constructor(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_multiple_candidates_as_required_collection()
 {
    single_constructor(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_empty_collection()
 {
    single_constructor(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_multiple_candidates_as_ordered_collection()
 {
    single_constructor(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__single_constructor_injection_with_missing_dependency()
 {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", single_constructor_collection_bean).build(),
    )
    .unwrap();
    let err = bf.get_bean_instance("annotatedBean").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__annotated_default_constructor() {
    let bf = bf();
    bf.register_bean_definition(
        annotated("annotatedBean", |_| Ok(InjectionBean::default())).build(),
    )
    .unwrap();
    assert!(bf.get_bean_instance("annotatedBean").is_ok());
}

// ------------------------------------------------------------------ ObjectFactory / ObjectProvider

struct ProviderBean {
    test_bean: ObjectProvider<TestBean>,
}

fn provider_bean(
    name: &str,
    member: &'static str,
    qualifier: Option<&'static str>,
) -> BeanDefinition {
    BeanDefinition::builder::<ProviderBean>(name)
        .factory(move |bf| {
            Ok(Arc::new(ProviderBean {
                test_bean: ObjectProvider::<TestBean>::resolve(bf, qualifier, Some(member))?,
            }))
        })
        .build()
}

fn object_factory_injection(frozen: bool, prototype: bool) {
    let bf = bf();
    let mut def = provider_bean("annotatedBean", "testBeanFactory", None);
    if prototype {
        def.scope = "prototype".into();
    }
    bf.register_bean_definition(def).unwrap();
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    if frozen {
        bf.freeze_configuration();
    }
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    assert!(Arc::ptr_eq(&bean.test_bean.get_object().unwrap(), &t));
    assert!(Arc::ptr_eq(&bean.test_bean.get_object().unwrap(), &t));
    if prototype {
        let another = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
        assert!(!Arc::ptr_eq(&bean, &another));
        assert!(Arc::ptr_eq(&another.test_bean.get_object().unwrap(), &t));
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_field_injection() {
    object_factory_injection(false, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_field_injection_against_frozen() {
    object_factory_injection(true, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_constructor_injection() {
    object_factory_injection(false, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_constructor_injection_against_frozen()
 {
    object_factory_injection(true, false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_injection_into_prototype_bean() {
    object_factory_injection(false, true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_qualifier_injection() {
    let bf = bf();
    bf.register_bean_definition(provider_bean(
        "annotatedBean",
        "testBeanFactory",
        Some("testBean"),
    ))
    .unwrap();
    bf.register_bean_definition(tb_def("dependencyBean").qualifier("testBean").build())
        .unwrap();
    bf.register_bean_definition(tb_def("dependencyBean2").build())
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    assert!(Arc::ptr_eq(
        &bean.test_bean.get_object().unwrap(),
        &bf.get_bean_named::<TestBean>("dependencyBean").unwrap()
    ));
}

fn names(v: &[Arc<TestBean>]) -> Vec<&str> {
    v.iter().map(|t| t.name.as_str()).collect()
}

fn named_tb(name: &str, value: &'static str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name).supplier(move || tb(value))
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_prototype() {
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    bf.register_bean_definition(named_tb("testBean1", "tb1").prototype().build())
        .unwrap();
    bf.register_bean_definition(named_tb("testBean2", "tb2").prototype().primary().build())
        .unwrap();
    bf.register_alias("testBean2", "testBean").unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let p = &bean.test_bean;
    let first = p.get_object().unwrap();
    assert_eq!(first.name, "tb2");
    assert!(!Arc::ptr_eq(&first, &p.get_object().unwrap()));
    assert_eq!(p.get_if_available().unwrap().unwrap().name, "tb2");
    assert_eq!(p.get_if_unique().unwrap().unwrap().name, "tb2");
    assert_eq!(names(&p.stream().unwrap()), ["tb1", "tb2"]);
    assert_eq!(names(&p.ordered_stream().unwrap()), ["tb1", "tb2"]);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_singleton_target()
{
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    bf.register_bean_definition(tb_def("testBean").build())
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let t = bf.get_bean_named::<TestBean>("testBean").unwrap();
    let p = &bean.test_bean;
    assert!(Arc::ptr_eq(&p.get_object().unwrap(), &t));
    assert!(Arc::ptr_eq(&p.get_if_available().unwrap().unwrap(), &t));
    assert!(Arc::ptr_eq(&p.get_if_unique().unwrap().unwrap(), &t));
    for all in [p.stream().unwrap(), p.ordered_stream().unwrap()] {
        assert_eq!(all.len(), 1);
        assert!(Arc::ptr_eq(&all[0], &t));
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_target_not_available()
 {
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let p = &bean.test_bean;
    assert!(matches!(
        p.get_object().err().unwrap(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
    assert!(p.get_if_available().unwrap().is_none());
    assert!(p.get_if_unique().unwrap().is_none());
    assert!(p.stream().unwrap().is_empty());
    assert!(p.ordered_stream().unwrap().is_empty());
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_target_not_unique()
 {
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    bf.register_bean_definition(tb_def("testBean1").build())
        .unwrap();
    bf.register_bean_definition(tb_def("testBean2").build())
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let p = &bean.test_bean;
    assert!(matches!(
        p.get_object().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(matches!(
        p.get_if_available().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(p.get_if_unique().unwrap().is_none());
    let t1 = bf.get_bean_named::<TestBean>("testBean1").unwrap();
    let t2 = bf.get_bean_named::<TestBean>("testBean2").unwrap();
    for all in [p.stream().unwrap(), p.ordered_stream().unwrap()] {
        assert_eq!(ptrs(&all), [Arc::as_ptr(&t1), Arc::as_ptr(&t2)]);
    }
}

fn target_primary(late: bool) {
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    // `TestBeanFactory.newTestBean1()` is `@Order(1)`, `newTestBean2()` is `@Order(0)`.
    let mut tb1 = named_tb("testBean1", "tb1").order(1);
    if !late {
        tb1 = tb1.primary();
    }
    bf.register_bean_definition(tb1.build()).unwrap();
    bf.register_bean_definition(named_tb("testBean2", "tb2").order(0).lazy().build())
        .unwrap();
    bf.register_alias("testBean2", "testBean").unwrap();
    if late {
        bf.update_bean_definition("testBean1", |d| d.primary = true)
            .unwrap();
    }
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    let t1 = bf.get_bean_named::<TestBean>("testBean1").unwrap();
    let p = &bean.test_bean;
    assert!(Arc::ptr_eq(&p.get_object().unwrap(), &t1));
    assert!(Arc::ptr_eq(&p.get_if_available().unwrap().unwrap(), &t1));
    assert!(Arc::ptr_eq(&p.get_if_unique().unwrap().unwrap(), &t1));
    assert!(!bf.contains_singleton("testBean2"));
    let t2 = bf.get_bean_named::<TestBean>("testBean2").unwrap();
    assert_eq!(
        ptrs(&p.stream().unwrap()),
        [Arc::as_ptr(&t1), Arc::as_ptr(&t2)]
    );
    assert_eq!(
        ptrs(&p.ordered_stream().unwrap()),
        [Arc::as_ptr(&t2), Arc::as_ptr(&t1)]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_target_primary() {
    target_primary(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_late_marked_target_primary()
 {
    target_primary(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_unresolved_ordered_stream()
 {
    let bf = bf();
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    bf.register_bean_definition(named_tb("testBean1", "tb1").order(1).primary().build())
        .unwrap();
    bf.register_bean_definition(named_tb("testBean2", "tb2").order(0).prototype().build())
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    assert_eq!(
        names(&bean.test_bean.ordered_stream().unwrap()),
        ["tb2", "tb1"]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__object_provider_injection_with_non_candidates_in_stream()
 {
    let bf_parent = bf();
    bf_parent
        .register_bean_definition(
            named_tb("testBean3", "tb3")
                .autowire_candidate(false)
                .lazy()
                .build(),
        )
        .unwrap();
    bf_parent
        .register_bean_definition(
            named_tb("testBean4", "tb4")
                .default_candidate(false)
                .lazy()
                .build(),
        )
        .unwrap();
    let bf = DefaultListableBeanFactory::with_parent(bf_parent.clone());
    bf.register_bean_definition(provider_bean("annotatedBean", "testBean", None))
        .unwrap();
    bf.register_bean_definition(named_tb("testBean1", "tb1").order(1).build())
        .unwrap();
    bf.register_bean_definition(named_tb("testBean2", "tb2").order(0).prototype().build())
        .unwrap();
    let bean = bf.get_bean_named::<ProviderBean>("annotatedBean").unwrap();
    assert_eq!(names(&bean.test_bean.stream().unwrap()), ["tb1", "tb2"]);
    assert_eq!(
        names(&bean.test_bean.ordered_stream().unwrap()),
        ["tb2", "tb1"]
    );
    assert!(!bf_parent.contains_singleton("testBean3"));
    assert!(!bf_parent.contains_singleton("testBean4"));
}

// ------------------------------------------------------------------ mixed optional arguments

struct MixedInjectionBean {
    nullable_bean: Option<Arc<i32>>,
    non_null_bean: Option<Arc<String>>,
}

fn mixed(member: &'static str) {
    let bf = bf();
    bf.register_singleton("nonNullBean", Arc::new("Test".to_string()))
        .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<MixedInjectionBean>(member)
            .factory(|bf| {
                Ok(Arc::new(MixedInjectionBean {
                    nullable_bean: r(bf, "nullableBean")?,
                    non_null_bean: Some(r::<Arc<String>>(bf, "nonNullBean")?),
                }))
            })
            .build(),
    )
    .unwrap();
    let bean = bf.get_bean::<MixedInjectionBean>().unwrap();
    assert!(bean.non_null_bean.is_some());
    assert!(bean.nullable_bean.is_none());
    assert!(
        bf.get_dependent_beans("nonNullBean")
            .contains(&member.to_string())
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__mixed_nullable_arg_method_injection() {
    mixed("mixedNullableInjectionBean");
}

#[test]
fn autowired_annotation_bean_post_processor_tests__mixed_optional_arg_method_injection() {
    mixed("mixedOptionalInjectionBean");
}
