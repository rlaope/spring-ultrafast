//! Ported from `org.springframework.beans.factory.DefaultListableBeanFactoryTests` and
//! `org.springframework.beans.factory.support.DefaultSingletonBeanRegistryTests`.
//!
//! Spring's `RootBeanDefinition(TestBean.class)` becomes a `BeanDefinition` built for a Rust
//! `TestBean`; `BeanNameAware` is the `aware` hook, `@Priority` is `priority(n)`.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_beans::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, DefinitionBuilder, Dependency,
    DependencyKind,
};

#[derive(Default)]
struct TestBean {
    bean_name: Mutex<Option<String>>,
    kind: &'static str,
}

impl TestBean {
    fn bean_name(&self) -> Option<String> {
        self.bean_name.lock().unwrap().clone()
    }
}

trait PriorityService: Send + Sync {
    fn id(&self) -> &'static str;
}

impl PriorityService for TestBean {
    fn id(&self) -> &'static str {
        self.kind
    }
}

fn tb_def(name: &str, kind: &'static str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name)
        .supplier(move || {
            Arc::new(TestBean {
                kind,
                ..Default::default()
            })
        })
        .aware(|t: &TestBean, n| *t.bean_name.lock().unwrap() = Some(n.to_string()))
        .provides::<dyn PriorityService>(|t| t)
}

fn test_bean(name: &str) -> DefinitionBuilder<TestBean> {
    tb_def(name, "TestBean")
}

fn nested_test_bean(name: &str) -> DefinitionBuilder<TestBean> {
    tb_def(name, "NestedTestBean")
}

fn kind(bf: &DefaultListableBeanFactory, name: &str) -> &'static str {
    bf.get_bean_named::<TestBean>(name).unwrap().kind
}

fn lbf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

static INSTANTIATED: AtomicBool = AtomicBool::new(false);
static KNOWS_LOCK: Mutex<()> = Mutex::new(());

struct KnowsIfInstantiated;

fn knows_def(name: &str) -> DefinitionBuilder<KnowsIfInstantiated> {
    BeanDefinition::builder::<KnowsIfInstantiated>(name).supplier(|| {
        INSTANTIATED.store(true, Ordering::SeqCst);
        Arc::new(KnowsIfInstantiated)
    })
}

#[test]
fn default_listable_bean_factory_tests__unreferenced_singleton_was_instantiated() {
    let _g = KNOWS_LOCK.lock().unwrap();
    INSTANTIATED.store(false, Ordering::SeqCst);
    let bf = lbf();
    bf.register_bean_definition(knows_def("x1").build())
        .unwrap();
    assert!(!INSTANTIATED.load(Ordering::SeqCst));
    bf.pre_instantiate_singletons().unwrap();
    assert!(INSTANTIATED.load(Ordering::SeqCst));
}

#[test]
fn default_listable_bean_factory_tests__lazy_initialization() {
    let _g = KNOWS_LOCK.lock().unwrap();
    INSTANTIATED.store(false, Ordering::SeqCst);
    let bf = lbf();
    bf.register_bean_definition(knows_def("x1").lazy().build())
        .unwrap();
    assert!(!INSTANTIATED.load(Ordering::SeqCst));
    bf.pre_instantiate_singletons().unwrap();
    assert!(!INSTANTIATED.load(Ordering::SeqCst));
    bf.get_bean_instance("x1").unwrap();
    assert!(INSTANTIATED.load(Ordering::SeqCst));
}

#[test]
fn default_listable_bean_factory_tests__prototype() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("kerry").build())
        .unwrap();
    let k1 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    let k2 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    assert!(Arc::ptr_eq(&k1, &k2), "Singletons equal");

    bf.register_bean_definition(test_bean("kerry").prototype().build())
        .unwrap();
    let k1 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    let k2 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    assert!(!Arc::ptr_eq(&k1, &k2), "Prototypes NOT equal");

    bf.register_bean_definition(test_bean("kerry").scope("singleton").build())
        .unwrap();
    let k1 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    let k2 = bf.get_bean_named::<TestBean>("kerry").unwrap();
    assert!(Arc::ptr_eq(&k1, &k2), "Specified singletons equal");
}

/// A bean whose `spouse` is another bean, resolved by name at creation time.
struct Spouse {
    _spouse: Arc<Spouse>,
}

fn spouse_def(name: &str, spouse: &'static str) -> BeanDefinition {
    BeanDefinition::builder::<Spouse>(name)
        .prototype()
        .factory(move |bf| {
            Ok(Arc::new(Spouse {
                _spouse: bf.get_bean_named::<Spouse>(spouse)?,
            }))
        })
        .build()
}

#[test]
fn default_listable_bean_factory_tests__prototype_circle_leads_to_exception() {
    let bf = lbf();
    bf.register_bean_definition(spouse_def("kerry", "rod"))
        .unwrap();
    bf.register_bean_definition(spouse_def("rod", "kerry"))
        .unwrap();
    let err = bf.get_bean_named::<Spouse>("kerry").err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }), "{err}");
    assert!(matches!(
        err.root_cause(),
        BeansError::BeanCurrentlyInCreation { .. }
    ));
    assert!(err.to_string().contains("kerry -> rod -> kerry"), "{err}");
}

#[test]
fn self_reference_in_constructor_is_a_cycle() {
    // Spring resolves a singleton self reference through an early reference. Rust beans are
    // immutable once constructed, so a self reference must go through `ObjectProvider` (or a
    // lookup after creation); the constructor-time self lookup is a cycle.
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Spouse>("self")
            .factory(|bf| {
                Ok(Arc::new(Spouse {
                    _spouse: bf.get_bean_named::<Spouse>("self")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let err = bf.get_bean_named::<Spouse>("self").err().unwrap();
    assert!(matches!(
        err.root_cause(),
        BeansError::BeanCurrentlyInCreation { .. }
    ));
}

#[test]
fn default_listable_bean_factory_tests__alias_circle() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(true);
    bf.register_alias("test", "test2").unwrap();
    bf.register_alias("test2", "test3").unwrap();
    assert!(matches!(
        bf.register_alias("test3", "test2"),
        Err(BeansError::IllegalState(_))
    ));
    assert!(matches!(
        bf.register_alias("test3", "test"),
        Err(BeansError::IllegalState(_))
    ));
    bf.register_alias("test", "test3").unwrap();
}

#[test]
fn default_listable_bean_factory_tests__alias_chaining() {
    let bf = lbf();
    bf.register_bean_definition(nested_test_bean("test").build())
        .unwrap();
    bf.register_alias("test", "testAlias").unwrap();
    bf.register_alias("testAlias", "testAlias2").unwrap();
    bf.register_alias("testAlias2", "testAlias3").unwrap();
    let bean = bf.get_bean_named::<TestBean>("test").unwrap();
    for a in ["testAlias", "testAlias2", "testAlias3"] {
        assert!(Arc::ptr_eq(
            &bf.get_bean_named::<TestBean>(a).unwrap(),
            &bean
        ));
    }
}

#[test]
fn default_listable_bean_factory_tests__bean_definition_overriding() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(true);
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_bean_definition(nested_test_bean("test").build())
        .unwrap();
    bf.register_alias("otherTest", "test2").unwrap();
    bf.register_alias("test", "test2").unwrap();
    bf.register_alias("test", "testX").unwrap();
    bf.register_bean_definition(test_bean("testX").build())
        .unwrap();
    assert_eq!(kind(&bf, "test"), "NestedTestBean");
    assert_eq!(kind(&bf, "test2"), "NestedTestBean");
    assert_eq!(kind(&bf, "testX"), "TestBean");
}

#[test]
fn default_listable_bean_factory_tests__bean_definition_overriding_not_allowed() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(false);
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_alias("test", "testX").unwrap();
    let err = bf
        .register_bean_definition(nested_test_bean("test").build())
        .unwrap_err();
    assert!(matches!(&err, BeansError::BeanDefinitionOverride { name } if name == "test"));
    let err = bf
        .register_bean_definition(nested_test_bean("testX").build())
        .unwrap_err();
    assert!(matches!(&err, BeansError::BeanDefinitionOverride { name } if name == "testX"));
}

#[test]
fn default_listable_bean_factory_tests__bean_definition_overriding_with_alias() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(true);
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_alias("test", "testAlias").unwrap();
    bf.register_bean_definition(nested_test_bean("test").build())
        .unwrap();
    bf.register_alias("test", "testAlias").unwrap();
    assert_eq!(kind(&bf, "test"), "NestedTestBean");
    assert_eq!(kind(&bf, "testAlias"), "NestedTestBean");
}

#[test]
fn default_listable_bean_factory_tests__bean_definition_removal() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(false);
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_alias("test", "test2").unwrap();
    bf.pre_instantiate_singletons().unwrap();
    assert_eq!(kind(&bf, "test"), "TestBean");
    assert_eq!(kind(&bf, "test2"), "TestBean");
    bf.remove_bean_definition("test").unwrap();
    bf.register_bean_definition(nested_test_bean("test").build())
        .unwrap();
    assert_eq!(kind(&bf, "test"), "NestedTestBean");
    assert_eq!(kind(&bf, "test2"), "NestedTestBean");
}

#[test]
fn default_listable_bean_factory_tests__reregister_bean_definition() {
    let bf = lbf();
    bf.set_allow_bean_definition_overriding(true);
    bf.register_bean_definition(test_bean("testBean").prototype().build())
        .unwrap();
    assert_eq!(kind(&bf, "testBean"), "TestBean");
    bf.register_bean_definition(nested_test_bean("testBean").prototype().build())
        .unwrap();
    assert_eq!(kind(&bf, "testBean"), "NestedTestBean");
}

#[test]
fn default_listable_bean_factory_tests__register_existing_singleton_with_already_bound() {
    let bf = lbf();
    let obj = Arc::new(TestBean::default());
    bf.register_singleton("singletonObject", obj.clone())
        .unwrap();
    assert!(matches!(
        bf.register_singleton("singletonObject", obj),
        Err(BeansError::IllegalState(_))
    ));
}

#[test]
fn default_listable_bean_factory_tests__depends_on_cycle() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("tb1").depends_on("tb2").build())
        .unwrap();
    bf.register_bean_definition(test_bean("tb2").depends_on("tb1").build())
        .unwrap();
    let err = bf.pre_instantiate_singletons().unwrap_err();
    let msg = err.to_string();
    assert!(msg.starts_with("BeanCreationException"), "{msg}");
    assert!(
        msg.contains("Circular") && msg.contains("'tb2'") && msg.contains("'tb1'"),
        "{msg}"
    );
}

#[test]
fn default_listable_bean_factory_tests__implicit_depends_on_cycle() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("tb1").depends_on("tb2").build())
        .unwrap();
    bf.register_bean_definition(test_bean("tb2").depends_on("tb3").build())
        .unwrap();
    bf.register_bean_definition(test_bean("tb3").depends_on("tb1").build())
        .unwrap();
    let msg = bf.pre_instantiate_singletons().unwrap_err().to_string();
    assert!(
        msg.contains("Circular") && msg.contains("'tb3'") && msg.contains("'tb1'"),
        "{msg}"
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_none_found() {
    let err = lbf().get_bean::<TestBean>().err().unwrap();
    assert!(matches!(err, BeansError::NoSuchBeanDefinition { .. }));
    assert!(err.to_string().starts_with("NoSuchBeanDefinitionException"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_late_registration() {
    let bf = lbf();
    assert!(bf.get_bean::<TestBean>().is_err());
    bf.register_bean_definition(test_bean("bd1").build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_late_registration_against_frozen() {
    let bf = lbf();
    bf.freeze_configuration();
    assert!(bf.get_bean::<TestBean>().is_err());
    bf.register_bean_definition(test_bean("bd1").build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_defined_in_parent() {
    let parent = lbf();
    parent
        .register_bean_definition(test_bean("bd1").build())
        .unwrap();
    let bf = DefaultListableBeanFactory::with_parent(parent);
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_ambiguity() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").build())
        .unwrap();
    let err = bf.get_bean::<TestBean>().err().unwrap();
    assert!(matches!(err, BeansError::NoUniqueBeanDefinition { .. }));
    assert!(
        err.to_string()
            .contains("expected single matching bean but found 2: bd1,bd2")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_primary() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").lazy().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").primary().build())
        .unwrap();
    bf.register_singleton("bd3", Arc::new(TestBean::default()))
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd2")
    );
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_unique_non_fallback_definition() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").lazy().fallback().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").fallback().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd3").build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd3")
    );
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_primary_and_unique_non_fallback_definition()
 {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").lazy().fallback().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").primary().fallback().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd3").build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd2")
    );
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_unique_non_fallback_and_unique_non_default_definition()
 {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").lazy().fallback().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").fallback().default_candidate(false).build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd3").default_candidate(false).build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd3")
    );
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_unique_non_default_definition() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").default_candidate(false).lazy().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd2")
    );
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_unique_non_default_singleton() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").default_candidate(false).lazy().build())
        .unwrap();
    bf.register_singleton("bd2", Arc::new(TestBean::default()))
        .unwrap();
    assert_eq!(bf.get_bean::<TestBean>().unwrap().bean_name(), None);
    assert!(!bf.contains_singleton("bd1"));
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_multiple_primary() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").primary().build())
        .unwrap();
    bf.register_bean_definition(test_bean("bd2").primary().build())
        .unwrap();
    let err = bf.get_bean::<TestBean>().err().unwrap();
    assert!(matches!(err, BeansError::NoUniqueBeanDefinition { .. }));
    assert!(
        err.to_string()
            .ends_with("more than one 'primary' bean found among candidates: [bd1, bd2]"),
        "{err}"
    );
}

fn high(name: &str) -> DefinitionBuilder<TestBean> {
    tb_def(name, "HighPriorityTestBean").priority(5)
}

fn low(name: &str) -> DefinitionBuilder<TestBean> {
    tb_def(name, "LowPriorityTestBean").priority(500)
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_priority() {
    let bf = lbf();
    bf.register_bean_definition(high("bd1").build()).unwrap();
    bf.register_bean_definition(low("bd2").build()).unwrap();
    bf.pre_instantiate_singletons().unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_multiple_highest_priority_candidates()
{
    let bf = lbf();
    bf.register_bean_definition(high("bd1").build()).unwrap();
    bf.register_bean_definition(low("bd2").build()).unwrap();
    bf.register_bean_definition(high("bd3").build()).unwrap();
    let err = bf.get_bean::<TestBean>().err().unwrap();
    assert!(
        err.to_string()
            .contains("Multiple beans found with the same highest priority (5) among candidates: "),
        "{err}"
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_with_multiple_non_highest_priority_candidates()
 {
    let prio = |n: &str| match n {
        "PriorityService1" => 1,
        "PriorityService2A" | "PriorityService2B" => 2,
        _ => 3,
    };
    for order in [
        [
            "PriorityService1",
            "PriorityService2A",
            "PriorityService2B",
            "PriorityService3",
        ],
        [
            "PriorityService3",
            "PriorityService2B",
            "PriorityService2A",
            "PriorityService1",
        ],
        [
            "PriorityService2A",
            "PriorityService1",
            "PriorityService2B",
            "PriorityService3",
        ],
        [
            "PriorityService2A",
            "PriorityService3",
            "PriorityService1",
            "PriorityService2B",
        ],
    ] {
        let bf = lbf();
        for n in order {
            let kind: &'static str = Box::leak(n.to_string().into_boxed_str());
            bf.register_bean_definition(tb_def(n, kind).priority(prio(n)).build())
                .unwrap();
        }
        assert_eq!(
            bf.get_bean::<dyn PriorityService>().unwrap().id(),
            "PriorityService1"
        );
    }
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_primary_has_precedence_over_priority() {
    let bf = lbf();
    bf.register_bean_definition(high("bd1").build()).unwrap();
    bf.register_bean_definition(test_bean("bd2").primary().build())
        .unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd2")
    );
}

#[test]
fn default_listable_bean_factory_tests__get_bean_by_type_filters_out_non_autowire_candidates() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("bd1").build())
        .unwrap();
    bf.register_bean_definition(test_bean("na1").autowire_candidate(false).build())
        .unwrap();
    let actual = bf.get_bean::<TestBean>().unwrap();
    assert!(Arc::ptr_eq(
        &actual,
        &bf.get_bean_named::<TestBean>("bd1").unwrap()
    ));
    bf.register_bean_definition(test_bean("bd2").build())
        .unwrap();
    assert!(
        bf.get_bean::<TestBean>()
            .err()
            .unwrap()
            .is_no_such_bean_definition()
    );
}

/// Spring's `DependenciesBean`/`ConstructorDependency`: a bean with one `TestBean` dependency
/// injected by type (field name `spouse`).
struct DependenciesBean {
    spouse: Arc<TestBean>,
}

fn dependencies_bean(bf: &DefaultListableBeanFactory) -> Result<Arc<DependenciesBean>, BeansError> {
    bf.register_bean_definition(
        BeanDefinition::builder::<DependenciesBean>("dependencies")
            .factory(|bf| {
                Ok(Arc::new(DependenciesBean {
                    spouse: bf.inject::<TestBean>(None, Some("spouse"))?,
                }))
            })
            .dependency(Dependency::of::<TestBean>(DependencyKind::Required).named("spouse"))
            .build(),
    )?;
    bf.get_bean::<DependenciesBean>()
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_two_matches() {
    // Spring's AUTOWIRE_BY_TYPE ignores the property name: two `TestBean`s named `test` and
    // `rod` (not `spouse`, which would win by name in constructor injection) are ambiguous.
    let bf = lbf();
    bf.register_bean_definition(test_bean("test").build())
        .unwrap();
    bf.register_bean_definition(test_bean("rod").build())
        .unwrap();
    let err = dependencies_bean(&bf).err().unwrap();
    let msg = err.to_string();
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(msg.contains("test") && msg.contains("rod"), "{msg}");
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_two_matches_and_one_primary() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("test").primary().build())
        .unwrap();
    bf.register_bean_definition(test_bean("spouse").build())
        .unwrap();
    let bean = dependencies_bean(&bf).unwrap();
    assert!(Arc::ptr_eq(
        &bean.spouse,
        &bf.get_bean_named::<TestBean>("test").unwrap()
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_two_primary_candidates() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("test").primary().build())
        .unwrap();
    bf.register_bean_definition(test_bean("spouse").primary().build())
        .unwrap();
    let err = dependencies_bean(&bf).err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }));
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_two_matches_and_priority() {
    let bf = lbf();
    bf.register_bean_definition(high("test").build()).unwrap();
    bf.register_bean_definition(low("other").build()).unwrap();
    let bean = dependencies_bean(&bf).unwrap();
    assert!(Arc::ptr_eq(
        &bean.spouse,
        &bf.get_bean_named::<TestBean>("test").unwrap()
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_with_identical_priority_candidates() {
    let bf = lbf();
    bf.register_bean_definition(high("test").build()).unwrap();
    bf.register_bean_definition(high("other").build()).unwrap();
    let err = dependencies_bean(&bf).err().unwrap();
    assert!(matches!(
        err.root_cause(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(err.to_string().contains('5'));
}

#[test]
fn default_listable_bean_factory_tests__autowire_bean_by_type_primary_takes_precedence_over_priority()
 {
    let bf = lbf();
    bf.register_bean_definition(high("test").build()).unwrap();
    bf.register_bean_definition(test_bean("spouse").primary().build())
        .unwrap();
    let bean = dependencies_bean(&bf).unwrap();
    assert!(Arc::ptr_eq(
        &bean.spouse,
        &bf.get_bean_named::<TestBean>("spouse").unwrap()
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_with_satisfied_constructor_dependency() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("rod").build())
        .unwrap();
    assert_eq!(bf.get_bean_definition_count(), 1);
    let kerry = dependencies_bean(&bf).unwrap();
    assert!(Arc::ptr_eq(
        &kerry.spouse,
        &bf.get_bean_named::<TestBean>("rod").unwrap()
    ));
}

#[test]
fn default_listable_bean_factory_tests__autowire_with_two_matches_for_constructor_dependency() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("rod").build())
        .unwrap();
    bf.register_bean_definition(test_bean("rod2").build())
        .unwrap();
    let msg = dependencies_bean(&bf).err().unwrap().to_string();
    assert!(msg.contains("rod") && msg.contains("rod2"), "{msg}");
}

#[test]
fn default_listable_bean_factory_tests__autowire_with_unsatisfied_constructor_dependency() {
    let bf = lbf();
    let err = dependencies_bean(&bf).err().unwrap();
    assert!(matches!(err, BeansError::BeanCreation { .. }));
    assert!(matches!(
        err.root_cause(),
        BeansError::NoSuchBeanDefinition { .. }
    ));
}

#[test]
fn default_listable_bean_factory_tests__bean_provider_with_parent_bean_factory_detects_order() {
    let parent = lbf();
    parent
        .register_bean_definition(test_bean("regular").build())
        .unwrap();
    parent
        .register_bean_definition(high("test").build())
        .unwrap();
    let bf = DefaultListableBeanFactory::with_parent(parent);
    bf.register_bean_definition(low("low").build()).unwrap();
    let kinds: Vec<_> = bf
        .get_bean_provider::<TestBean>()
        .ordered_stream()
        .unwrap()
        .iter()
        .map(|b| b.kind)
        .collect();
    assert_eq!(
        kinds,
        vec!["HighPriorityTestBean", "LowPriorityTestBean", "TestBean"]
    );
}

#[test]
fn default_listable_bean_factory_tests__bean_provider_with_parent_bean_factory_and_mixed_order() {
    let parent = lbf();
    let bf = DefaultListableBeanFactory::with_parent(parent.clone());
    bf.register_singleton("plainTestBean", Arc::new(TestBean::default()))
        .unwrap();
    bf.register_bean_definition(low("lowPriorityTestBean").build())
        .unwrap();
    parent
        .register_bean_definition(high("highPriorityTestBean").build())
        .unwrap();
    let get = |n: &str| bf.get_bean_named::<TestBean>(n).unwrap();
    let provider = bf.get_bean_provider::<TestBean>();
    let ordered = provider.ordered_stream().unwrap();
    let expect = [
        get("highPriorityTestBean"),
        get("lowPriorityTestBean"),
        get("plainTestBean"),
    ];
    assert!(
        ordered
            .iter()
            .zip(expect.iter())
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    let stream = provider.stream().unwrap();
    let expect = [
        get("plainTestBean"),
        get("lowPriorityTestBean"),
        get("highPriorityTestBean"),
    ];
    assert_eq!(stream.len(), 3);
    assert!(
        stream
            .iter()
            .zip(expect.iter())
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
}

#[test]
fn default_listable_bean_factory_tests__map_injection_with_priority() {
    let bf = lbf();
    bf.register_bean_definition(high("bd1").build()).unwrap();
    bf.register_bean_definition(low("bd2").build()).unwrap();
    bf.pre_instantiate_singletons().unwrap();
    let all = bf.inject_all::<TestBean>(None).unwrap();
    assert_eq!(all[0].bean_name().as_deref(), Some("bd1"));
    assert_eq!(
        bf.inject::<TestBean>(None, None)
            .unwrap()
            .bean_name()
            .as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_listable_bean_factory_tests__lazy_init_flag() {
    let bf = lbf();
    bf.register_bean_definition(test_bean("tb1").lazy().build())
        .unwrap();
    bf.register_bean_definition(test_bean("tb2").build())
        .unwrap();
    bf.register_bean_definition(test_bean("tb3").build())
        .unwrap();
    assert!(bf.get_bean_definition("tb1").unwrap().lazy);
    assert!(!bf.get_bean_definition("tb2").unwrap().lazy);
    bf.pre_instantiate_singletons().unwrap();
    assert!(!bf.contains_singleton("tb1"));
    assert!(bf.contains_singleton("tb2"));
    assert!(bf.contains_singleton("tb3"));
}

#[test]
fn default_listable_bean_factory_tests__scoping_bean_to_unregistered_scope_results_in_an_exception()
{
    let bf = lbf();
    bf.register_bean_definition(
        test_bean("testBean")
            .scope("he put himself so low could hardly look me in the face")
            .build(),
    )
    .unwrap();
    assert!(matches!(
        bf.get_bean_instance("testBean"),
        Err(BeansError::IllegalState(_))
    ));
}

#[derive(Default)]
struct BeanWithInitAndDestroyMethods {
    init_methods: Mutex<Vec<&'static str>>,
    destroy_methods: Mutex<Vec<&'static str>>,
}

#[test]
fn default_listable_bean_factory_tests__multiple_init_and_destroy_methods() {
    let bf = lbf();
    let rec = |v: &'static str, init: bool| {
        move |b: &BeanWithInitAndDestroyMethods| {
            let m = if init {
                &b.init_methods
            } else {
                &b.destroy_methods
            };
            m.lock().unwrap().push(v);
            Ok(())
        }
    };
    bf.register_bean_definition(
        BeanDefinition::builder::<BeanWithInitAndDestroyMethods>("test")
            .supplier(|| Arc::new(BeanWithInitAndDestroyMethods::default()))
            .init_fn(rec("init", true))
            .init_fn(rec("init1", true))
            .init_fn(rec("init2", true))
            .destroy_fn(rec("destroy", false))
            .destroy_fn(rec("destroy2", false))
            .destroy_fn(rec("destroy1", false))
            .build(),
    )
    .unwrap();
    let bean = bf
        .get_bean_named::<BeanWithInitAndDestroyMethods>("test")
        .unwrap();
    assert_eq!(
        *bean.init_methods.lock().unwrap(),
        vec!["init", "init1", "init2"]
    );
    assert!(bean.destroy_methods.lock().unwrap().is_empty());
    assert!(bf.destroy_singletons().is_empty());
    assert_eq!(
        *bean.destroy_methods.lock().unwrap(),
        vec!["destroy", "destroy2", "destroy1"]
    );
}

#[test]
fn default_listable_bean_factory_tests__populated_java_util_optional_bean() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Option<String>>("optionalBean")
            .supplier(|| Arc::new(Some("CONTENT".to_string())))
            .build(),
    )
    .unwrap();
    assert_eq!(
        *bf.get_bean::<Option<String>>().unwrap(),
        Some("CONTENT".to_string())
    );
}

#[test]
fn default_listable_bean_factory_tests__empty_java_util_optional_bean() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Option<String>>("optionalBean")
            .supplier(|| Arc::new(None))
            .build(),
    )
    .unwrap();
    assert!(bf.get_bean::<Option<String>>().unwrap().is_none());
}

/// Spring's `ConstructorDependencyBean` depends on itself through its constructor.
struct ConstructorDependencyBean {
    _me: Arc<ConstructorDependencyBean>,
}

#[test]
fn default_listable_bean_factory_tests__circular_reference_through_autowiring() {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<ConstructorDependencyBean>("test")
            .factory(|bf| {
                Ok(Arc::new(ConstructorDependencyBean {
                    _me: bf.get_bean_named::<ConstructorDependencyBean>("test")?,
                }))
            })
            .build(),
    )
    .unwrap();
    let err = bf.pre_instantiate_singletons().unwrap_err();
    assert!(matches!(
        err.root_cause(),
        BeansError::BeanCurrentlyInCreation { .. }
    ));
}

#[test]
fn none_option_bean_is_not_a_type_candidate() {
    // Spring: a FactoryBean returning null is skipped; here an `Option` bean that is `None`
    // does not take part in `TestBean` resolution at all.
    let bf = lbf();
    bf.register_bean_definition(high("bd1").build()).unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<Option<TestBean>>("bd3")
            .supplier(|| Arc::new(None))
            .build(),
    )
    .unwrap();
    bf.pre_instantiate_singletons().unwrap();
    assert_eq!(
        bf.get_bean::<TestBean>().unwrap().bean_name().as_deref(),
        Some("bd1")
    );
}

#[test]
fn default_singleton_bean_registry_tests__singletons() {
    let bf = lbf();
    let tb = Arc::new(TestBean::default());
    bf.register_singleton("tb", tb.clone()).unwrap();
    assert!(Arc::ptr_eq(
        &bf.get_bean_named::<TestBean>("tb").unwrap(),
        &tb
    ));
    bf.register_bean_definition(test_bean("tb2").build())
        .unwrap();
    let tb2 = bf.get_bean_named::<TestBean>("tb2").unwrap();
    assert!(Arc::ptr_eq(
        &bf.get_bean_named::<TestBean>("tb2").unwrap(),
        &tb2
    ));
    bf.register_bean_definition(test_bean("tb3").build())
        .unwrap();
    bf.get_bean_named::<TestBean>("tb3").unwrap();
    assert_eq!(bf.get_singleton_names(), vec!["tb", "tb2", "tb3"]);
    bf.destroy_singletons();
    assert!(bf.get_singleton_names().is_empty());
}

#[test]
fn default_singleton_bean_registry_tests__disposable_bean() {
    let destroyed = Arc::new(AtomicUsize::new(0));
    let d = destroyed.clone();
    let bf = lbf();
    bf.register_bean_definition(
        test_bean("tb")
            .destroy_fn(move |_| {
                d.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .build(),
    )
    .unwrap();
    let tb = bf.get_bean_named::<TestBean>("tb").unwrap();
    assert!(Arc::ptr_eq(
        &tb,
        &bf.get_bean_named::<TestBean>("tb").unwrap()
    ));
    assert_eq!(bf.get_singleton_names(), vec!["tb"]);
    assert_eq!(destroyed.load(Ordering::SeqCst), 0);
    bf.destroy_singletons();
    assert!(bf.get_singleton_names().is_empty());
    assert_eq!(destroyed.load(Ordering::SeqCst), 1);
}

#[test]
fn default_singleton_bean_registry_tests__dependent_registration() {
    let bf = lbf();
    bf.register_dependent_bean("a", "b");
    bf.register_dependent_bean("b", "c");
    bf.register_dependent_bean("c", "b");
    assert!(bf.is_dependent("a", "b"));
    assert!(bf.is_dependent("b", "c"));
    assert!(bf.is_dependent("c", "b"));
    assert!(bf.is_dependent("a", "c"));
    assert!(!bf.is_dependent("c", "a"));
    assert!(!bf.is_dependent("b", "a"));
    assert!(!bf.is_dependent("a", "a"));
    assert!(bf.is_dependent("b", "b"));
    assert!(bf.is_dependent("c", "c"));
}
