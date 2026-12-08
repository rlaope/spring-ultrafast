//! Ported from `org.springframework.beans.factory.xml.AutowireWithExclusionTests`,
//! `org.springframework.beans.factory.support.QualifierAnnotationAutowireBeanFactoryTests`,
//! `org.springframework.beans.factory.BeanFactoryUtilsTests` (dependent beans) and
//! `org.springframework.beans.factory.config.SimpleScopeTests`.
//!
//! The XML fixtures (`autowire-with-exclusion.xml` ...) are rebuilt as programmatic definitions:
//! `autowire="byType"` becomes a factory resolving each property through `inject` with the
//! property name, `autowire-candidate="false"` (or not matching `default-autowire-candidates`)
//! becomes `autowire_candidate(false)`, a `PropertiesFactoryBean` becomes a `Props` bean. The
//! `CountingFactory` instance-count assertions (a `FactoryBean`) are not ported.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_beans::{
    BeanDefinition, BeansError, DefaultListableBeanFactory, DefinitionBuilder, Instance, Scope,
};

/// Spring: `java.util.Properties` produced by a `PropertiesFactoryBean`.
struct Props {
    name: &'static str,
}

/// Spring: `TestBean` with `spouse` and `someProperties` autowired by type.
struct TestBean {
    spouse: Option<Arc<TestBean>>,
    some_properties: Option<Arc<Props>>,
}

fn plain() -> Arc<TestBean> {
    Arc::new(TestBean {
        spouse: None,
        some_properties: None,
    })
}

fn props(name: &str, value: &'static str) -> DefinitionBuilder<Props> {
    BeanDefinition::builder::<Props>(name).supplier(move || Arc::new(Props { name: value }))
}

/// `autowire="byType"`: optional by-type resolution of every property.
fn by_type(name: &str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name).factory(|bf| {
        Ok(Arc::new(TestBean {
            spouse: bf.inject_optional::<TestBean>(None, Some("spouse"))?,
            some_properties: bf.inject_optional::<Props>(None, Some("someProperties"))?,
        }))
    })
}

fn sally(name: &str) -> DefinitionBuilder<TestBean> {
    BeanDefinition::builder::<TestBean>(name).supplier(plain)
}

/// `autowire-with-exclusion.xml`.
fn exclusion_factory() -> DefaultListableBeanFactory {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(by_type("rob").build()).unwrap();
    bf.register_bean_definition(sally("sally").build()).unwrap();
    bf.register_bean_definition(props("props1", "props1").build())
        .unwrap();
    bf.register_bean_definition(props("props2", "props2").autowire_candidate(false).build())
        .unwrap();
    bf
}

fn rob(bf: &DefaultListableBeanFactory, name: &str) -> Arc<TestBean> {
    bf.get_bean_named::<TestBean>(name).unwrap()
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_auto_self_exclusion() {
    let bf = exclusion_factory();
    bf.pre_instantiate_singletons().unwrap();
    let r = rob(&bf, "rob");
    let s = rob(&bf, "sally");
    assert!(Arc::ptr_eq(r.spouse.as_ref().unwrap(), &s));
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_exclusion() {
    let bf = exclusion_factory();
    bf.pre_instantiate_singletons().unwrap();
    assert_eq!(
        rob(&bf, "rob").some_properties.as_ref().unwrap().name,
        "props1"
    );
}

/// The child's `rob2`: `autowire="byType"` with an explicit `spouse` reference to `sally`.
fn rob2(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<TestBean>(name)
        .factory(|bf| {
            Ok(Arc::new(TestBean {
                spouse: Some(bf.get_bean_named::<TestBean>("sally")?),
                some_properties: bf.inject_optional::<Props>(None, Some("someProperties"))?,
            }))
        })
        .build()
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_exclusion_in_parent_factory() {
    let parent = exclusion_factory();
    parent.pre_instantiate_singletons().unwrap();
    let child = DefaultListableBeanFactory::with_parent(parent);
    child.register_bean_definition(rob2("rob2")).unwrap();
    assert_eq!(
        rob(&child, "rob2").some_properties.as_ref().unwrap().name,
        "props1"
    );
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_primary_overriding_parent_factory() {
    let parent = exclusion_factory();
    parent.pre_instantiate_singletons().unwrap();
    let child = DefaultListableBeanFactory::with_parent(parent);
    child.register_bean_definition(rob2("rob2")).unwrap();
    child
        .register_bean_definition(props("props3", "props3").primary().build())
        .unwrap();
    assert_eq!(
        rob(&child, "rob2").some_properties.as_ref().unwrap().name,
        "props3"
    );
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_primary_in_parent_and_child() {
    let parent = exclusion_factory();
    parent
        .update_bean_definition("props1", |d| d.primary = true)
        .unwrap();
    parent.pre_instantiate_singletons().unwrap();
    let child = DefaultListableBeanFactory::with_parent(parent);
    child.register_bean_definition(rob2("rob2")).unwrap();
    child
        .register_bean_definition(props("props3", "props3").primary().build())
        .unwrap();
    assert_eq!(
        rob(&child, "rob2").some_properties.as_ref().unwrap().name,
        "props3"
    );
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_inclusion() {
    // `default-autowire-candidates=""`: only beans marked `autowire-candidate="true"` qualify.
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(by_type("rob").autowire_candidate(false).build())
        .unwrap();
    bf.register_bean_definition(sally("sally").build()).unwrap();
    bf.register_bean_definition(props("props1", "props1").build())
        .unwrap();
    bf.register_bean_definition(props("props2", "props2").autowire_candidate(false).build())
        .unwrap();
    bf.pre_instantiate_singletons().unwrap();
    assert_eq!(
        rob(&bf, "rob").some_properties.as_ref().unwrap().name,
        "props1"
    );
}

#[test]
fn autowire_with_exclusion_tests__by_type_autowire_with_selective_inclusion() {
    // `default-autowire-candidates="props*,*ly"`: `rob` and `someProps` do not match.
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(by_type("rob").autowire_candidate(false).build())
        .unwrap();
    bf.register_bean_definition(sally("sally").build()).unwrap();
    bf.register_bean_definition(props("props1", "props1").build())
        .unwrap();
    bf.register_bean_definition(props("props2", "props2").autowire_candidate(false).build())
        .unwrap();
    bf.register_bean_definition(
        props("someProps", "someProps")
            .autowire_candidate(false)
            .build(),
    )
    .unwrap();
    bf.pre_instantiate_singletons().unwrap();
    let r = rob(&bf, "rob");
    assert_eq!(r.some_properties.as_ref().unwrap().name, "props1");
    assert!(Arc::ptr_eq(r.spouse.as_ref().unwrap(), &rob(&bf, "sally")));
}

/// `autowire-constructor-with-exclusion.xml`: prototypes `rob` (constructor-autowired) and
/// `sally`.
fn constructor_exclusion_factory() -> DefaultListableBeanFactory {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("rob")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(TestBean {
                    spouse: Some(bf.inject::<TestBean>(None, Some("spouse"))?),
                    some_properties: Some(bf.inject::<Props>(None, Some("someProperties"))?),
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(sally("sally").prototype().build())
        .unwrap();
    bf.register_bean_definition(props("props1", "props1").build())
        .unwrap();
    bf.register_bean_definition(props("props2", "props2").autowire_candidate(false).build())
        .unwrap();
    bf
}

#[test]
fn autowire_with_exclusion_tests__constructor_autowire_with_auto_self_exclusion() {
    let bf = constructor_exclusion_factory();
    let r = rob(&bf, "rob");
    assert!(r.spouse.is_some());
    let r2 = rob(&bf, "rob");
    assert!(!Arc::ptr_eq(&r, &r2));
    assert!(!Arc::ptr_eq(
        r.spouse.as_ref().unwrap(),
        r2.spouse.as_ref().unwrap()
    ));
    assert_eq!(r.some_properties.as_ref().unwrap().name, "props1");
}

#[test]
fn autowire_with_exclusion_tests__constructor_autowire_with_exclusion() {
    let bf = constructor_exclusion_factory();
    assert_eq!(
        rob(&bf, "rob").some_properties.as_ref().unwrap().name,
        "props1"
    );
}

// ------------------------------------------------------------------ qualifier precedence

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_bean_by_type_with_qualifier_precedence()
 {
    // `@Qualifier("spouse") private TestBean testBean;`
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(sally("testBean").build())
        .unwrap();
    bf.register_bean_definition(sally("spouse").build())
        .unwrap();
    bf.register_alias("test", "testBean").unwrap();
    let resolved = bf
        .inject::<TestBean>(Some("spouse"), Some("testBean"))
        .unwrap();
    assert!(Arc::ptr_eq(&resolved, &rob(&bf, "spouse")));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_bean_by_type_with_qualifier_precedence_in_ancestor()
 {
    let parent = DefaultListableBeanFactory::new();
    parent
        .register_bean_definition(sally("test").build())
        .unwrap();
    parent
        .register_bean_definition(sally("spouse").build())
        .unwrap();
    parent.register_alias("test", "testBean").unwrap();
    let bf = DefaultListableBeanFactory::with_parent(parent);
    let resolved = bf
        .inject::<TestBean>(Some("spouse"), Some("testBean"))
        .unwrap();
    assert!(Arc::ptr_eq(&resolved, &rob(&bf, "spouse")));
}

// ------------------------------------------------------------------ BeanFactoryUtilsTests

/// `BeanFactoryUtilsTests-dependentBeans.xml`: constructor references b <- c <- {int, long},
/// int <- buffer.
fn dependent_beans_factory() -> DefaultListableBeanFactory {
    fn node(name: &str, refs: &'static [&'static str]) -> BeanDefinition {
        BeanDefinition::builder::<String>(name)
            .factory(move |bf| {
                for r in refs {
                    bf.get_bean_named::<String>(r)?;
                }
                Ok(Arc::new(String::new()))
            })
            .build()
    }
    let bf = DefaultListableBeanFactory::new();
    for d in [
        node("a", &[]),
        node("b", &[]),
        node("c", &["b"]),
        node("int", &["c"]),
        node("long", &["c"]),
        node("buffer", &["int"]),
    ] {
        bf.register_bean_definition(d).unwrap();
    }
    bf.pre_instantiate_singletons().unwrap();
    bf
}

#[test]
fn bean_factory_utils_tests__a_dependencies() {
    assert!(
        dependent_beans_factory()
            .get_dependent_beans("a")
            .is_empty()
    );
}

#[test]
fn bean_factory_utils_tests__b_dependencies() {
    assert_eq!(dependent_beans_factory().get_dependent_beans("b"), ["c"]);
}

#[test]
fn bean_factory_utils_tests__c_dependencies() {
    assert_eq!(
        dependent_beans_factory().get_dependent_beans("c"),
        ["int", "long"]
    );
}

#[test]
fn bean_factory_utils_tests__int_dependencies() {
    assert_eq!(
        dependent_beans_factory().get_dependent_beans("int"),
        ["buffer"]
    );
}

// ------------------------------------------------------------------ SimpleScopeTests

/// The test's scope hands out two fixed objects in turn.
struct AlternatingScope {
    objects: [Instance; 2],
    index: AtomicUsize,
}

impl Scope for AlternatingScope {
    fn get(
        &self,
        _name: &str,
        _create: &dyn Fn() -> Result<Instance, BeansError>,
    ) -> Result<Instance, BeansError> {
        let i = self.index.fetch_add(1, Ordering::SeqCst) % 2;
        Ok(self.objects[i].clone())
    }
}

#[test]
fn simple_scope_tests__can_get_scoped_object() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_scope(
        "myScope",
        Arc::new(AlternatingScope {
            objects: [
                ultrafast_beans::instance(plain()),
                ultrafast_beans::instance(plain()),
            ],
            index: AtomicUsize::new(0),
        }),
    );
    bf.register_bean_definition(sally("usesScope").scope("myScope").build())
        .unwrap();
    let tb1 = rob(&bf, "usesScope");
    let tb2 = rob(&bf, "usesScope");
    assert!(!Arc::ptr_eq(&tb1, &tb2));
    let tb3 = rob(&bf, "usesScope");
    assert!(Arc::ptr_eq(&tb1, &tb3));
}
