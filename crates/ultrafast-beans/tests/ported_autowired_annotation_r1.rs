//! Ported from `org.springframework.beans.factory.annotation.AutowiredAnnotationBeanPostProcessorTests`
//! (repair round r1: methods the first pass left unclassified).
//!
//! As in `ported_autowired_annotation_bean_post_processor_tests.rs`, Spring's annotated test beans
//! become Rust structs whose factory resolves every injection point through `spec::Injectable`:
//! `Arc<T>` for a required point, `Option<Arc<T>>` for an optional one, `ObjectProvider<T>` for
//! `ObjectFactory`. Spring's custom `@MyAutowired(optional = ...)` annotation type only changes
//! which annotation marks an injection point; its `optional` attribute maps to `Option<Arc<T>>`
//! (optional) versus `Arc<T>` (required), which is how `#[component]` code expresses it.
//! A map- or set-typed bean (`Map<String, TestBean>` registered as a bean) is a bean of type
//! `HashMap<String, Arc<TestBean>>` / `Vec<Arc<TestBean>>` here.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::Arc;

use ultrafast_beans::spec::Injectable;
use ultrafast_beans::{BeanDefinition, BeansError, DefaultListableBeanFactory, ObjectProvider};

trait ITestBean: Send + Sync {}

#[derive(Default)]
struct TestBean {
    name: String,
}

impl ITestBean for TestBean {}

struct NestedTestBean;

fn bf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

fn tb(name: &str) -> Arc<TestBean> {
    Arc::new(TestBean { name: name.into() })
}

/// Spring: `bf.registerSingleton(name, testBean)` for a `TestBean` (also an `ITestBean`).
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

fn register_value<T: Send + Sync + 'static>(
    bf: &DefaultListableBeanFactory,
    name: &str,
    v: &Arc<T>,
) {
    let v = v.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<T>(name)
            .supplier(move || v.clone())
            .build(),
    )
    .unwrap();
}

fn r<T: Injectable>(bf: &DefaultListableBeanFactory, member: &str) -> Result<T, BeansError> {
    T::resolve(bf, None, Some(member))
}

fn same_dyn(a: &Option<Arc<dyn ITestBean>>, b: &Arc<TestBean>) -> bool {
    a.as_ref()
        .is_some_and(|a| std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)))
}

fn same<T: ?Sized>(a: &Option<Arc<T>>, b: &Arc<T>) -> bool {
    a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
}

fn is_unsatisfied(err: &BeansError) -> bool {
    matches!(err, BeansError::BeanCreation { name, .. } if name == "customBean")
        && err.is_no_such_bean_definition()
}

// ------------------------------------------------------------------ ConstructorsResourceInjectionBean

/// `ConstructorsResourceInjectionBean`: two optional `@Autowired(required = false)` constructors,
/// `(ITestBean testBean3)` and `(ITestBean testBean4, NestedTestBean[] nestedTestBeans)`; Spring
/// picks the one with the most satisfiable arguments, falling back to the default constructor.
struct ConstructorsBean {
    test_bean3: Option<Arc<dyn ITestBean>>,
    test_bean4: Option<Arc<dyn ITestBean>>,
    nested: Vec<Arc<NestedTestBean>>,
}

fn constructors_bean(bf: &DefaultListableBeanFactory) -> Result<ConstructorsBean, BeansError> {
    let nested: Vec<Arc<NestedTestBean>> = r(bf, "nestedTestBeans")?;
    if nested.is_empty() {
        Ok(ConstructorsBean {
            test_bean3: r(bf, "testBean3")?,
            test_bean4: None,
            nested,
        })
    } else {
        Ok(ConstructorsBean {
            test_bean3: None,
            test_bean4: r(bf, "testBean4")?,
            nested,
        })
    }
}

fn register_constructors_bean(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<ConstructorsBean>("annotatedBean")
            .factory(|bf| Ok(Arc::new(constructors_bean(bf)?)))
            .build(),
    )
    .unwrap();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_and_fallback()
 {
    let bf = bf();
    register_constructors_bean(&bf);
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let bean = bf
        .get_bean_named::<ConstructorsBean>("annotatedBean")
        .unwrap();
    assert!(same_dyn(&bean.test_bean3, &t));
    assert!(bean.test_bean4.is_none());
    assert!(bean.nested.is_empty());
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_resource_injection_with_multiple_candidates_and_default_fallback()
 {
    let bf = bf();
    register_constructors_bean(&bf);
    let bean = bf
        .get_bean_named::<ConstructorsBean>("annotatedBean")
        .unwrap();
    assert!(bean.test_bean3.is_none());
    assert!(bean.test_bean4.is_none());
}

// ------------------------------------------------------------------ ObjectFactory with qualifier

#[test]
fn autowired_annotation_bean_post_processor_tests__object_factory_qualifier_provider_injection() {
    // `@Autowired @Qualifier("testBean") ObjectFactory<?>`; `dependencyBean`'s qualifier comes from
    // its factory method's `@Qualifier("testBean")` (Spring: `setQualifiedElement`).
    struct ObjectFactoryQualifierInjectionBean {
        test_bean_factory: ObjectProvider<TestBean>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<ObjectFactoryQualifierInjectionBean>("annotatedBean")
            .factory(|bf| {
                Ok(Arc::new(ObjectFactoryQualifierInjectionBean {
                    test_bean_factory: ObjectProvider::<TestBean>::resolve(
                        bf,
                        Some("testBean"),
                        Some("testBeanFactory"),
                    )?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("dependencyBean")
            .supplier(|| tb("dependency"))
            .qualifier("testBean")
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("dependencyBean2")
            .supplier(|| tb("dependency2"))
            .build(),
    )
    .unwrap();
    let bean = bf
        .get_bean_named::<ObjectFactoryQualifierInjectionBean>("annotatedBean")
        .unwrap();
    let got = bean.test_bean_factory.get_object().unwrap();
    assert!(Arc::ptr_eq(
        &got,
        &bf.get_bean_named::<TestBean>("dependencyBean").unwrap()
    ));
    assert_eq!(got.name, "dependency");
}

// ------------------------------------------------------------------ custom autowired annotation

/// `CustomAnnotationRequired{Field,Method}ResourceInjectionBean`: `@MyAutowired(optional = false)
/// TestBean testBean` (field or setter).
struct RequiredBean {
    test_bean: Arc<TestBean>,
}

/// `CustomAnnotationOptional{Field,Method}ResourceInjectionBean extends ResourceInjectionBean`:
/// `@MyAutowired(optional = true) TestBean testBean3`; the inherited `@Autowired` members are not
/// processed once the autowired annotation type is replaced, so they stay null.
struct OptionalBean {
    test_bean: Option<Arc<TestBean>>,
    test_bean2: Option<Arc<TestBean>>,
    test_bean3: Option<Arc<TestBean>>,
}

fn register_required(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<RequiredBean>("customBean")
            .factory(|bf| {
                Ok(Arc::new(RequiredBean {
                    test_bean: r(bf, "testBean")?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn register_optional(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<OptionalBean>("customBean")
            .factory(|bf| {
                Ok(Arc::new(OptionalBean {
                    test_bean: None,
                    test_bean2: None,
                    test_bean3: r(bf, "testBean3")?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn required_injection() {
    let bf = bf();
    register_required(&bf);
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let bean = bf.get_bean_named::<RequiredBean>("customBean").unwrap();
    assert!(Arc::ptr_eq(&bean.test_bean, &t));
}

fn required_injection_fails_when_no_dependency_found() {
    let bf = bf();
    register_required(&bf);
    let err = bf.get_bean_instance("customBean").err().unwrap();
    assert!(is_unsatisfied(&err), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

fn required_injection_fails_when_multiple_dependencies_found() {
    let bf = bf();
    register_required(&bf);
    register_tb(&bf, "testBean1", &tb(""));
    register_tb(&bf, "testBean2", &tb(""));
    let err = bf.get_bean_instance("customBean").err().unwrap();
    assert!(is_unsatisfied(&err), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
}

fn optional_injection() {
    let bf = bf();
    register_optional(&bf);
    let t = tb("");
    register_tb(&bf, "testBean", &t);
    let bean = bf.get_bean_named::<OptionalBean>("customBean").unwrap();
    assert!(same(&bean.test_bean3, &t));
    assert!(bean.test_bean.is_none());
    assert!(bean.test_bean2.is_none());
}

fn optional_injection_when_no_dependency_found() {
    let bf = bf();
    register_optional(&bf);
    let bean = bf.get_bean_named::<OptionalBean>("customBean").unwrap();
    assert!(bean.test_bean3.is_none());
    assert!(bean.test_bean.is_none());
    assert!(bean.test_bean2.is_none());
}

fn optional_injection_when_multiple_dependencies_found() {
    let bf = bf();
    register_optional(&bf);
    register_tb(&bf, "testBean1", &tb(""));
    register_tb(&bf, "testBean2", &tb(""));
    let err = bf.get_bean_instance("customBean").err().unwrap();
    assert!(is_unsatisfied(&err), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_field_resource_injection()
 {
    required_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_field_resource_injection_fails_when_no_dependency_found()
 {
    required_injection_fails_when_no_dependency_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_field_resource_injection_fails_when_multiple_dependencies_found()
 {
    required_injection_fails_when_multiple_dependencies_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_method_resource_injection()
 {
    required_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_method_resource_injection_fails_when_no_dependency_found()
 {
    required_injection_fails_when_no_dependency_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_required_method_resource_injection_fails_when_multiple_dependencies_found()
 {
    required_injection_fails_when_multiple_dependencies_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_field_resource_injection()
 {
    optional_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_field_resource_injection_when_no_dependency_found()
 {
    optional_injection_when_no_dependency_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_field_resource_injection_when_multiple_dependencies_found()
 {
    optional_injection_when_multiple_dependencies_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_method_resource_injection()
 {
    optional_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_method_resource_injection_when_no_dependency_found()
 {
    optional_injection_when_no_dependency_found();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__custom_annotation_optional_method_resource_injection_when_multiple_dependencies_found()
 {
    optional_injection_when_multiple_dependencies_found();
}

// ------------------------------------------------------------------ map / set typed beans

type TestBeanMap = HashMap<String, Arc<TestBean>>;

/// A bean whose own type is the map (Spring: `MapConstructorInjectionBean(Map<String, TestBean>)`
/// / `NamedMap...` / `QualifiedMap...` / `CustomMap...`): the injection point gets that bean
/// itself, not a collection of `TestBean`s.
struct MapHolder {
    test_bean_map: Arc<TestBeanMap>,
}

fn register_map_holder(bf: &DefaultListableBeanFactory, qualifier: Option<&'static str>) {
    bf.register_bean_definition(
        BeanDefinition::builder::<MapHolder>("annotatedBean")
            .prototype()
            .factory(move |bf| {
                Ok(Arc::new(MapHolder {
                    test_bean_map: Arc::<TestBeanMap>::resolve(bf, qualifier, Some("testBeanMap"))?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn tb_map(entries: &[(&str, &str)]) -> Arc<TestBeanMap> {
    Arc::new(
        entries
            .iter()
            .map(|(k, n)| (k.to_string(), tb(n)))
            .collect(),
    )
}

fn assert_map_holder_twice(bf: &DefaultListableBeanFactory, expected: &Arc<TestBeanMap>) {
    for _ in 0..2 {
        let bean = bf.get_bean_named::<MapHolder>("annotatedBean").unwrap();
        assert!(Arc::ptr_eq(&bean.test_bean_map, expected));
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_typed_map_as_bean() {
    let bf = bf();
    register_map_holder(&bf, None);
    let tbm = tb_map(&[("testBean1", "tb1"), ("testBean2", "tb2")]);
    register_value(&bf, "testBeans", &tbm);
    // `otherMap` is a `Properties` (a `Map<Object, Object>`), not a `Map<String, TestBean>`.
    register_value(&bf, "otherMap", &Arc::new(HashMap::<String, String>::new()));
    assert_map_holder_twice(&bf, &tbm);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_plain_map_as_bean() {
    let bf = bf();
    register_map_holder(&bf, None);
    // `CollectionFactoryMethods.testBeanMap()` factory method.
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBeanMap>("myTestBeanMap")
            .supplier(|| tb_map(&[("testBean1", "tb1"), ("testBean2", "tb2")]))
            .build(),
    )
    .unwrap();
    register_value(&bf, "otherMap", &Arc::new(HashMap::<String, String>::new()));
    let expected = bf.get_bean_named::<TestBeanMap>("myTestBeanMap").unwrap();
    assert_map_holder_twice(&bf, &expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_custom_map_as_bean() {
    // `CustomMap<String, TestBean>` is its own type; plain `TestBean` singletons do not turn
    // into a map for that injection point.
    struct CustomMap(#[allow(dead_code)] TestBeanMap);
    struct CustomMapHolder {
        test_bean_map: Arc<CustomMap>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<CustomMapHolder>("annotatedBean")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(CustomMapHolder {
                    test_bean_map: r(bf, "testBeanMap")?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<CustomMap>("myTestBeanMap")
            .supplier(|| {
                Arc::new(CustomMap(
                    [("testBean1", "tb1"), ("testBean2", "tb2")]
                        .iter()
                        .map(|(k, n)| (k.to_string(), tb(n)))
                        .collect(),
                ))
            })
            .build(),
    )
    .unwrap();
    register_tb(&bf, "testBean1", &tb(""));
    register_tb(&bf, "testBean2", &tb(""));
    let expected = bf.get_bean_named::<CustomMap>("myTestBeanMap").unwrap();
    for _ in 0..2 {
        let bean = bf
            .get_bean_named::<CustomMapHolder>("annotatedBean")
            .unwrap();
        assert!(Arc::ptr_eq(&bean.test_bean_map, &expected));
    }
}

fn register_empty_map(bf: &DefaultListableBeanFactory, name: &str) {
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBeanMap>(name)
            .supplier(|| Arc::new(TestBeanMap::new()))
            .build(),
    )
    .unwrap();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_plain_hash_map_as_bean()
 {
    let bf = bf();
    register_map_holder(&bf, None);
    register_empty_map(&bf, "testBeanMap");
    let expected = bf.get_bean_named::<TestBeanMap>("testBeanMap").unwrap();
    assert_map_holder_twice(&bf, &expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_qualified_plain_hash_map_as_bean()
 {
    let bf = bf();
    register_map_holder(&bf, Some("myTestBeanMap"));
    register_empty_map(&bf, "myTestBeanMap");
    let expected = bf.get_bean_named::<TestBeanMap>("myTestBeanMap").unwrap();
    assert_map_holder_twice(&bf, &expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__method_injection_with_plain_hash_map_as_bean() {
    // `NamedMapMethodInjectionBean`: `@Autowired setTestBeanMap(Map<String, TestBean>)`.
    let bf = bf();
    register_map_holder(&bf, None);
    register_empty_map(&bf, "testBeanMap");
    let expected = bf.get_bean_named::<TestBeanMap>("testBeanMap").unwrap();
    assert_map_holder_twice(&bf, &expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__method_injection_with_qualified_plain_hash_map_as_bean()
 {
    let bf = bf();
    register_map_holder(&bf, Some("myTestBeanMap"));
    register_empty_map(&bf, "myTestBeanMap");
    let expected = bf.get_bean_named::<TestBeanMap>("myTestBeanMap").unwrap();
    assert_map_holder_twice(&bf, &expected);
}

/// A `Set<TestBean>`-typed bean (`MyTestBeanSet` / `CollectionFactoryMethods.testBeanSet()` /
/// `CustomSet`).
struct TestBeanSet(Vec<Arc<TestBean>>);

struct SetHolder {
    test_bean_set: Arc<TestBeanSet>,
}

fn register_set_holder(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<SetHolder>("annotatedBean")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(SetHolder {
                    test_bean_set: r(bf, "testBeanSet")?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn assert_set_holder_twice(bf: &DefaultListableBeanFactory, expected: &Arc<TestBeanSet>) {
    for _ in 0..2 {
        let bean = bf.get_bean_named::<SetHolder>("annotatedBean").unwrap();
        assert!(Arc::ptr_eq(&bean.test_bean_set, expected));
        assert_eq!(bean.test_bean_set.0.len(), 2);
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_typed_set_as_bean() {
    let bf = bf();
    register_set_holder(&bf);
    let tbs = Arc::new(TestBeanSet(vec![tb("tb1"), tb("tb2")]));
    register_value(&bf, "testBeans", &tbs);
    // `otherSet` is a raw `HashSet`, not a `Set<TestBean>`.
    register_value(&bf, "otherSet", &Arc::new(Vec::<String>::new()));
    assert_set_holder_twice(&bf, &tbs);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_plain_set_as_bean() {
    let bf = bf();
    register_set_holder(&bf);
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBeanSet>("myTestBeanSet")
            .supplier(|| Arc::new(TestBeanSet(vec![tb("tb1"), tb("tb2")])))
            .build(),
    )
    .unwrap();
    register_value(&bf, "otherSet", &Arc::new(Vec::<String>::new()));
    let expected = bf.get_bean_named::<TestBeanSet>("myTestBeanSet").unwrap();
    assert_set_holder_twice(&bf, &expected);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_custom_set_as_bean() {
    let bf = bf();
    register_set_holder(&bf);
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBeanSet>("myTestBeanSet")
            .supplier(|| Arc::new(TestBeanSet(vec![tb("tb1"), tb("tb2")])))
            .build(),
    )
    .unwrap();
    register_tb(&bf, "testBean1", &tb(""));
    register_tb(&bf, "testBean2", &tb(""));
    let expected = bf.get_bean_named::<TestBeanSet>("myTestBeanSet").unwrap();
    assert_set_holder_twice(&bf, &expected);
}

// ------------------------------------------------------------------ generics

trait Repository<T>: Send + Sync {}
/// Spring's `Repository<?>` injection point: any repository.
trait AnyRepository: Send + Sync {}

struct StringRepository;
impl Repository<String> for StringRepository {}
impl AnyRepository for StringRepository {}

/// Spring: `SimpleRepository implements Repository` (raw type): matches every
/// `Repository<X>` injection point.
struct SimpleRepository;
impl Repository<String> for SimpleRepository {}
impl Repository<i32> for SimpleRepository {}

fn addr<T: ?Sized>(a: &Arc<T>) -> *const () {
    Arc::as_ptr(a) as *const ()
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_field_injection_with_simple_match()
 {
    // `RepositoryFieldInjectionBeanWithSimpleMatch`: `Repository<?>` and `Repository<String>`
    // points (single, array, list). Its `Map<String, Repository<...>>` fields need map injection,
    // which ultrafast lacks (see the gaps file); those assertions are not ported.
    struct Bean {
        repository: Arc<dyn AnyRepository>,
        string_repository: Arc<dyn Repository<String>>,
        repository_array: Vec<Arc<dyn AnyRepository>>,
        string_repository_array: Vec<Arc<dyn Repository<String>>>,
        repository_list: Vec<Arc<dyn AnyRepository>>,
        string_repository_list: Vec<Arc<dyn Repository<String>>>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Bean>("annotatedBean")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(Bean {
                    repository: r(bf, "repository")?,
                    string_repository: r(bf, "stringRepository")?,
                    repository_array: r(bf, "repositoryArray")?,
                    string_repository_array: r(bf, "stringRepositoryArray")?,
                    repository_list: r(bf, "repositoryList")?,
                    string_repository_list: r(bf, "stringRepositoryList")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let sr = Arc::new(StringRepository);
    let sr2 = sr.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<StringRepository>("repo")
            .supplier(move || sr2.clone())
            .provides::<dyn Repository<String>>(|r| r)
            .provides::<dyn AnyRepository>(|r| r)
            .build(),
    )
    .unwrap();
    let bean = bf.get_bean_named::<Bean>("annotatedBean").unwrap();
    let repo = bf.get_bean_named::<dyn AnyRepository>("repo").unwrap();
    assert_eq!(addr(&repo), addr(&sr));
    assert_eq!(addr(&bean.repository), addr(&sr));
    assert_eq!(addr(&bean.string_repository), addr(&sr));
    assert_eq!(bean.repository_array.len(), 1);
    assert_eq!(addr(&bean.repository_array[0]), addr(&sr));
    assert_eq!(bean.string_repository_array.len(), 1);
    assert_eq!(addr(&bean.string_repository_array[0]), addr(&sr));
    assert_eq!(bean.repository_list.len(), 1);
    assert_eq!(addr(&bean.repository_list[0]), addr(&sr));
    assert_eq!(bean.string_repository_list.len(), 1);
    assert_eq!(addr(&bean.string_repository_list[0]), addr(&sr));
    assert_eq!(
        bf.get_bean_names_for_type::<dyn Repository<String>>(),
        ["repo"]
    );
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_constructor_injection_with_non_generic_target()
 {
    // `RepositoryConstructorInjectionBean` with only a raw `SimpleRepository` registered: it fills
    // both the `Repository<String>` and the `Repository<Integer>` points (single, array, list).
    struct Bean {
        string_repository: Arc<dyn Repository<String>>,
        integer_repository: Arc<dyn Repository<i32>>,
        string_repository_array: Vec<Arc<dyn Repository<String>>>,
        integer_repository_array: Vec<Arc<dyn Repository<i32>>>,
        string_repository_list: Vec<Arc<dyn Repository<String>>>,
        integer_repository_list: Vec<Arc<dyn Repository<i32>>>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Bean>("annotatedBean")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(Bean {
                    string_repository: r(bf, "stringRepository")?,
                    integer_repository: r(bf, "integerRepository")?,
                    string_repository_array: r(bf, "stringRepositoryArray")?,
                    integer_repository_array: r(bf, "integerRepositoryArray")?,
                    string_repository_list: r(bf, "stringRepositoryList")?,
                    integer_repository_list: r(bf, "integerRepositoryList")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let ngr = Arc::new(SimpleRepository);
    let ngr2 = ngr.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<SimpleRepository>("simpleRepo")
            .supplier(move || ngr2.clone())
            .provides::<dyn Repository<String>>(|r| r)
            .provides::<dyn Repository<i32>>(|r| r)
            .build(),
    )
    .unwrap();
    let bean = bf.get_bean_named::<Bean>("annotatedBean").unwrap();
    assert_eq!(addr(&bean.string_repository), addr(&ngr));
    assert_eq!(addr(&bean.integer_repository), addr(&ngr));
    for v in [&bean.string_repository_array, &bean.string_repository_list] {
        assert_eq!(v.len(), 1);
        assert_eq!(addr(&v[0]), addr(&ngr));
    }
    for v in [
        &bean.integer_repository_array,
        &bean.integer_repository_list,
    ] {
        assert_eq!(v.len(), 1);
        assert_eq!(addr(&v[0]), addr(&ngr));
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__constructor_injection_with_sorted_set_fallback()
{
    // `SortedSetConstructorInjectionBean(SortedSet<TestBean>)` with no set-typed bean registered:
    // the point falls back to the collection of every `TestBean` candidate.
    struct Bean {
        test_bean_set: Vec<Arc<TestBean>>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Bean>("annotatedBean")
            .factory(|bf| {
                Ok(Arc::new(Bean {
                    test_bean_set: r(bf, "testBeanSet")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let tb1 = tb("");
    let tb2 = tb("");
    register_tb(&bf, "testBean1", &tb1);
    register_tb(&bf, "testBean2", &tb2);
    let bean = bf.get_bean_named::<Bean>("annotatedBean").unwrap();
    assert_eq!(bean.test_bean_set.len(), 2);
    assert!(bean.test_bean_set.iter().any(|t| Arc::ptr_eq(t, &tb1)));
    assert!(bean.test_bean_set.iter().any(|t| Arc::ptr_eq(t, &tb2)));
}
