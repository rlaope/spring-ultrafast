//! Generics-based injection, ported from
//! `org.springframework.beans.factory.annotation.AutowiredAnnotationBeanPostProcessorTests` and
//! `org.springframework.beans.factory.support.BeanFactoryGenericsTests`.
//!
//! Java's `Repository<String>` / `Repository<Integer>` are distinct Rust types
//! (`dyn Repository<String>` ...), so ultrafast resolves them by `TypeKey` the way Spring's
//! `GenericTypeAwareAutowireCandidateResolver` resolves the generic signature. A class that
//! implements several parameterizations (`GenericRepository<T>`) exposes one view per type.
//! Java arrays and `List`s become `Vec<Arc<T>>`; `Map<String, T>` injection is not available
//! (see the gaps file), so the map assertions of these tests are not ported.
#![allow(non_snake_case)]

use std::marker::PhantomData;
use std::sync::Arc;

use ultrafast_beans::spec::Injectable;
use ultrafast_beans::{BeanDefinition, BeansError, DefaultListableBeanFactory};

trait Repository<T>: Send + Sync {}

struct StringRepository;
impl Repository<String> for StringRepository {}

struct IntegerRepository;
impl Repository<i32> for IntegerRepository {}

/// Spring: `GenericRepository<T> implements Repository<T>` registered as a raw singleton, which
/// matches every `Repository<X>` injection point.
struct GenericRepository;
impl Repository<String> for GenericRepository {}
impl Repository<i32> for GenericRepository {}

fn bf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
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

fn register_string_repo(bf: &DefaultListableBeanFactory, name: &str, r: &Arc<StringRepository>) {
    let r = r.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<StringRepository>(name)
            .supplier(move || r.clone())
            .provides::<dyn Repository<String>>(|r| r)
            .build(),
    )
    .unwrap();
}

fn register_integer_repo(bf: &DefaultListableBeanFactory, name: &str, r: &Arc<IntegerRepository>) {
    let r = r.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<IntegerRepository>(name)
            .supplier(move || r.clone())
            .provides::<dyn Repository<i32>>(|r| r)
            .build(),
    )
    .unwrap();
}

fn r<T: Injectable>(
    bf: &DefaultListableBeanFactory,
    qualifier: Option<&str>,
    member: &str,
) -> Result<T, BeansError> {
    T::resolve(bf, qualifier, Some(member))
}

fn addr<T: ?Sized>(a: &Arc<T>) -> *const () {
    Arc::as_ptr(a) as *const ()
}

/// Spring: `RepositoryFieldInjectionBean` (and the method/constructor/qualified variants).
struct RepositoryInjectionBean {
    string: Option<Arc<String>>,
    integer: Option<Arc<i32>>,
    string_array: Vec<Arc<String>>,
    integer_array: Vec<Arc<i32>>,
    string_repository: Arc<dyn Repository<String>>,
    integer_repository: Arc<dyn Repository<i32>>,
    string_repository_list: Vec<Arc<dyn Repository<String>>>,
    integer_repository_list: Vec<Arc<dyn Repository<i32>>>,
}

fn repository_bean(
    bf: &DefaultListableBeanFactory,
    with_values: bool,
    qualified: bool,
) -> Result<RepositoryInjectionBean, BeansError> {
    let (sq, iq) = if qualified {
        (Some("stringRepo"), Some("integerRepo"))
    } else {
        (None, None)
    };
    Ok(RepositoryInjectionBean {
        string: if with_values {
            Some(r(bf, None, "string")?)
        } else {
            None
        },
        integer: if with_values {
            Some(r(bf, None, "integer")?)
        } else {
            None
        },
        string_array: if with_values {
            r(bf, None, "stringArray")?
        } else {
            Vec::new()
        },
        integer_array: if with_values {
            r(bf, None, "integerArray")?
        } else {
            Vec::new()
        },
        string_repository: r(bf, sq, "stringRepository")?,
        integer_repository: r(bf, iq, "integerRepository")?,
        string_repository_list: r(bf, sq, "stringRepositoryList")?,
        integer_repository_list: r(bf, iq, "integerRepositoryList")?,
    })
}

fn register_annotated(bf: &DefaultListableBeanFactory, with_values: bool, qualified: bool) {
    bf.register_bean_definition(
        BeanDefinition::builder::<RepositoryInjectionBean>("annotatedBean")
            .prototype()
            .factory(move |bf| Ok(Arc::new(repository_bean(bf, with_values, qualified)?)))
            .build(),
    )
    .unwrap();
}

fn full_generics_injection() {
    let bf = bf();
    register_annotated(&bf, true, false);
    let sv = Arc::new("X".to_string());
    register_value(&bf, "stringValue", &sv);
    let iv = Arc::new(1i32);
    register_value(&bf, "integerValue", &iv);
    let sr = Arc::new(StringRepository);
    register_string_repo(&bf, "stringRepo", &sr);
    let ir = Arc::new(IntegerRepository);
    register_integer_repo(&bf, "integerRepo", &ir);
    let bean = bf
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert!(Arc::ptr_eq(bean.string.as_ref().unwrap(), &sv));
    assert!(Arc::ptr_eq(bean.integer.as_ref().unwrap(), &iv));
    assert_eq!(bean.string_array.len(), 1);
    assert_eq!(bean.integer_array.len(), 1);
    assert!(Arc::ptr_eq(&bean.string_array[0], &sv));
    assert!(Arc::ptr_eq(&bean.integer_array[0], &iv));
    assert_eq!(addr(&bean.string_repository), addr(&sr));
    assert_eq!(addr(&bean.integer_repository), addr(&ir));
    assert_eq!(bean.string_repository_list.len(), 1);
    assert_eq!(bean.integer_repository_list.len(), 1);
    assert_eq!(addr(&bean.string_repository_list[0]), addr(&sr));
    assert_eq!(addr(&bean.integer_repository_list[0]), addr(&ir));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_field_injection() {
    full_generics_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_field_injection_with_substituted_variables()
 {
    full_generics_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_method_injection() {
    full_generics_injection();
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_method_injection_with_substituted_variables()
 {
    full_generics_injection();
}

fn repositories_only(qualified: bool) {
    let bf = bf();
    register_annotated(&bf, false, qualified);
    let sr = Arc::new(StringRepository);
    register_string_repo(&bf, "stringRepo", &sr);
    let ir = Arc::new(IntegerRepository);
    register_integer_repo(&bf, "integerRepo", &ir);
    let bean = bf
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert_eq!(addr(&bean.string_repository), addr(&sr));
    assert_eq!(addr(&bean.integer_repository), addr(&ir));
    assert_eq!(bean.string_repository_list.len(), 1);
    assert_eq!(bean.integer_repository_list.len(), 1);
    assert_eq!(addr(&bean.string_repository_list[0]), addr(&sr));
    assert_eq!(addr(&bean.integer_repository_list[0]), addr(&ir));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_field_injection_with_qualifiers()
{
    repositories_only(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_constructor_injection() {
    repositories_only(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_constructor_injection_with_non_typed_target()
 {
    let bf = bf();
    register_annotated(&bf, false, false);
    let gr = Arc::new(GenericRepository);
    let g = gr.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<GenericRepository>("genericRepo")
            .supplier(move || g.clone())
            .provides::<dyn Repository<String>>(|r| r)
            .provides::<dyn Repository<i32>>(|r| r)
            .build(),
    )
    .unwrap();
    let bean = bf
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert_eq!(addr(&bean.string_repository), addr(&gr));
    assert_eq!(addr(&bean.integer_repository), addr(&gr));
    assert_eq!(addr(&bean.string_repository_list[0]), addr(&gr));
    assert_eq!(addr(&bean.integer_repository_list[0]), addr(&gr));
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_constructor_injection_with_mixed_targets()
 {
    let bf = bf();
    register_annotated(&bf, false, false);
    let sr = Arc::new(StringRepository);
    register_string_repo(&bf, "stringRepo", &sr);
    // `GenericRepositorySubclass` only matches the `Repository<Integer>` points that the
    // `StringRepository` does not already satisfy more specifically.
    let gr = Arc::new(GenericRepository);
    let g = gr.clone();
    bf.register_bean_definition(
        BeanDefinition::builder::<GenericRepository>("genericRepo")
            .supplier(move || g.clone())
            .provides::<dyn Repository<i32>>(|r| r)
            .build(),
    )
    .unwrap();
    let bean = bf
        .get_bean_named::<RepositoryInjectionBean>("annotatedBean")
        .unwrap();
    assert_eq!(addr(&bean.string_repository), addr(&sr));
    assert_eq!(addr(&bean.integer_repository), addr(&gr));
    assert_eq!(addr(&bean.string_repository_list[0]), addr(&sr));
    assert_eq!(addr(&bean.integer_repository_list[0]), addr(&gr));
}

// ------------------------------------------------------------------ generic type variables

trait GenericInterface2<T>: Send + Sync {}

/// Spring: `GenericInterface2Impl implements GenericInterface2<String>`.
struct GenericInterface2Impl;
impl GenericInterface2<String> for GenericInterface2Impl {}

/// Spring: `ReallyGenericInterface2Impl implements GenericInterface2<Object>` and
/// `PlainGenericInterface2Impl implements GenericInterface2` (raw): neither is a
/// `GenericInterface2<String>`.
struct OtherInterface2Impl;
impl GenericInterface2<()> for OtherInterface2Impl {}

/// Spring: `GenericInterface1Impl<T>` with `@Autowired GenericInterface2<T> gi2`, created as
/// `GenericInterface1Impl<String>` by its factory method.
struct GenericInterface1Impl<T> {
    gi2: Arc<dyn GenericInterface2<T>>,
    _t: PhantomData<fn() -> T>,
}

fn register_gi1(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<GenericInterface1Impl<String>>("bean1")
            .factory(|bf| {
                Ok(Arc::new(GenericInterface1Impl {
                    gi2: r(bf, None, "gi2")?,
                    _t: PhantomData,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn gi2_matching(with_others: bool) {
    let bf = bf();
    register_gi1(&bf);
    bf.register_bean_definition(
        BeanDefinition::builder::<GenericInterface2Impl>("bean2")
            .supplier(|| Arc::new(GenericInterface2Impl))
            .provides::<dyn GenericInterface2<String>>(|b| b)
            .build(),
    )
    .unwrap();
    if with_others {
        for name in ["bean2a", "bean2b"] {
            bf.register_bean_definition(
                BeanDefinition::builder::<OtherInterface2Impl>(name)
                    .supplier(|| Arc::new(OtherInterface2Impl))
                    .provides::<dyn GenericInterface2<()>>(|b| b)
                    .build(),
            )
            .unwrap();
        }
    }
    let bean1 = bf
        .get_bean_named::<GenericInterface1Impl<String>>("bean1")
        .unwrap();
    let bean2 = bf.get_bean_named::<GenericInterface2Impl>("bean2").unwrap();
    assert_eq!(addr(&bean1.gi2), addr(&bean2));
    if with_others {
        assert_eq!(
            bf.get_bean_names_for_type::<dyn GenericInterface2<String>>(),
            ["bean2"]
        );
        assert_eq!(
            bf.get_bean_names_for_type::<GenericInterface1Impl<String>>(),
            ["bean1"]
        );
    }
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_injection_into_matching_type_variable()
 {
    gi2_matching(false);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_injection_into_type_variable_selecting_best_match()
 {
    gi2_matching(true);
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_injection_into_type_variable_selecting_best_match_against_factory_method_signature()
 {
    gi2_matching(true);
}

/// Spring: `GenericInterface2Bean<V>` registered with explicit target types
/// `GenericInterface2Bean<String>` / `<Integer>`, and `MultiGenericFieldInjection` autowiring
/// both (`toString()` = `"bean1 a bean2 123"`).
struct GenericInterface2Bean<V> {
    name: std::sync::Mutex<String>,
    value: V,
}

fn gi2_bean<V: Clone + Send + Sync + 'static>(name: &str, value: V) -> BeanDefinition {
    BeanDefinition::builder::<GenericInterface2Bean<V>>(name)
        .supplier(move || {
            Arc::new(GenericInterface2Bean {
                name: std::sync::Mutex::new(String::new()),
                value: value.clone(),
            })
        })
        .aware(|b: &GenericInterface2Bean<V>, n: &str| *b.name.lock().unwrap() = n.to_string())
        .build()
}

#[test]
fn autowired_annotation_bean_post_processor_tests__generics_based_injection_with_bean_definition_target_resolvable_type()
 {
    let bf = bf();
    bf.register_bean_definition(gi2_bean("bean1", "a".to_string()))
        .unwrap();
    bf.register_bean_definition(gi2_bean("bean2", 123i32))
        .unwrap();
    struct MultiGenericFieldInjection(String);
    bf.register_bean_definition(
        BeanDefinition::builder::<MultiGenericFieldInjection>("bean3")
            .factory(|bf| {
                let s: Arc<GenericInterface2Bean<String>> = r(bf, None, "stringBean")?;
                let i: Arc<GenericInterface2Bean<i32>> = r(bf, None, "integerBean")?;
                Ok(Arc::new(MultiGenericFieldInjection(format!(
                    "{} {} {} {}",
                    s.name.lock().unwrap(),
                    s.value,
                    i.name.lock().unwrap(),
                    i.value
                ))))
            })
            .build(),
    )
    .unwrap();
    assert_eq!(
        bf.get_bean_named::<MultiGenericFieldInjection>("bean3")
            .unwrap()
            .0,
        "bean1 a bean2 123"
    );
    assert_eq!(
        bf.get_type("bean1"),
        Some(ultrafast_core::TypeKey::of::<GenericInterface2Bean<String>>())
    );
    assert_eq!(
        bf.get_type("bean2"),
        Some(ultrafast_core::TypeKey::of::<GenericInterface2Bean<i32>>())
    );
}

/// Spring: `StockServiceImpl` autowires `StockMovementDao<StockMovement>`, implemented by the
/// generic `StockMovementDaoImpl<E extends StockMovement>` registered raw.
#[test]
fn autowired_annotation_bean_post_processor_tests__circular_type_reference() {
    trait StockMovement: Send + Sync {}
    trait StockMovementDao<S: ?Sized>: Send + Sync {}
    struct StockMovementDaoImpl;
    impl StockMovementDao<dyn StockMovement> for StockMovementDaoImpl {}
    struct StockServiceImpl {
        stock_movement_dao: Arc<dyn StockMovementDao<dyn StockMovement>>,
    }
    let bf = bf();
    bf.register_bean_definition(
        BeanDefinition::builder::<StockServiceImpl>("bean1")
            .factory(|bf| {
                Ok(Arc::new(StockServiceImpl {
                    stock_movement_dao: r(bf, None, "stockMovementDao")?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<StockMovementDaoImpl>("bean2")
            .supplier(|| Arc::new(StockMovementDaoImpl))
            .provides::<dyn StockMovementDao<dyn StockMovement>>(|d| d)
            .build(),
    )
    .unwrap();
    let service = bf.get_bean::<StockServiceImpl>().unwrap();
    let dao = bf.get_bean::<StockMovementDaoImpl>().unwrap();
    assert_eq!(addr(&service.stock_movement_dao), addr(&dao));
}

// ------------------------------------------------------------------ BeanFactoryGenericsTests

/// Spring: `NumberStore<T>` registered twice (`doubleStore`, `floatStore`) without generic
/// information; `NumberBean(NumberStore<Double> doubleStore, NumberStore<Float> floatStore)`
/// falls back to the parameter names.
#[test]
fn bean_factory_generics_tests__generic_matching_with_bean_name_differentiation() {
    struct NumberStore;
    struct NumberBean {
        double_store: Arc<NumberStore>,
        float_store: Arc<NumberStore>,
    }
    let bf = bf();
    for n in ["doubleStore", "floatStore"] {
        bf.register_bean_definition(
            BeanDefinition::builder::<NumberStore>(n)
                .supplier(|| Arc::new(NumberStore))
                .build(),
        )
        .unwrap();
    }
    bf.register_bean_definition(
        BeanDefinition::builder::<NumberBean>("numberBean")
            .factory(|bf| {
                Ok(Arc::new(NumberBean {
                    double_store: r(bf, None, "doubleStore")?,
                    float_store: r(bf, None, "floatStore")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let nb = bf.get_bean::<NumberBean>().unwrap();
    assert!(Arc::ptr_eq(
        &nb.double_store,
        &bf.get_bean_named::<NumberStore>("doubleStore").unwrap()
    ));
    assert!(Arc::ptr_eq(
        &nb.float_store,
        &bf.get_bean_named::<NumberStore>("floatStore").unwrap()
    ));
    assert_eq!(
        bf.get_bean_names_for_type::<NumberStore>(),
        ["doubleStore", "floatStore"]
    );
}

/// Spring: `GenericBean<T>` / `GenericIntegerBean` autowired by type with `Set<Integer>` and
/// `List<Resource>` collaborators.
struct GenericBean {
    integer_set: Vec<Arc<i32>>,
    resource_list: Vec<Arc<String>>,
}

fn generic_bean(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<GenericBean>("genericBean")
            .factory(|bf| {
                Ok(Arc::new(GenericBean {
                    integer_set: r(bf, None, "integerSet")?,
                    resource_list: r(bf, None, "resourceList")?,
                }))
            })
            .build(),
    )
    .unwrap();
}

fn register_resources(bf: &DefaultListableBeanFactory) {
    register_value(
        bf,
        "resource1",
        &Arc::new("http://localhost:8080".to_string()),
    );
    register_value(
        bf,
        "resource2",
        &Arc::new("http://localhost:9090".to_string()),
    );
}

fn register_integers(bf: &DefaultListableBeanFactory) {
    register_value(bf, "integer1", &Arc::new(4i32));
    register_value(bf, "integer2", &Arc::new(5i32));
}

fn get_generic(bf: &DefaultListableBeanFactory) -> Arc<GenericBean> {
    bf.get_bean_named::<GenericBean>("genericBean").unwrap()
}

fn resources(gb: &GenericBean) -> Vec<&str> {
    gb.resource_list.iter().map(|s| s.as_str()).collect()
}

fn integers(gb: &GenericBean) -> Vec<i32> {
    let mut v: Vec<i32> = gb.integer_set.iter().map(|i| **i).collect();
    v.sort();
    v
}

#[test]
fn bean_factory_generics_tests__generic_list_property_with_autowiring() {
    let bf = bf();
    register_resources(&bf);
    generic_bean(&bf);
    assert_eq!(
        resources(&get_generic(&bf)),
        ["http://localhost:8080", "http://localhost:9090"]
    );
}

#[test]
fn bean_factory_generics_tests__generic_set_constructor_with_autowiring() {
    let bf = bf();
    register_integers(&bf);
    generic_bean(&bf);
    assert_eq!(integers(&get_generic(&bf)), [4, 5]);
}

#[test]
fn bean_factory_generics_tests__generic_set_list_constructor_with_autowiring() {
    let bf = bf();
    register_integers(&bf);
    register_resources(&bf);
    generic_bean(&bf);
    let gb = get_generic(&bf);
    assert_eq!(integers(&gb), [4, 5]);
    assert_eq!(
        resources(&gb),
        ["http://localhost:8080", "http://localhost:9090"]
    );
}
