//! Ported from `org.springframework.beans.factory.support.BeanFactorySupplierTests`,
//! `BeanDefinitionBuilderTests`, `BeanRegistryAdapterTests`,
//! `QualifierAnnotationAutowireBeanFactoryTests` (candidate checks),
//! `org.springframework.beans.factory.annotation.LookupAnnotationTests` (`withGenericBean`) and
//! `org.springframework.beans.factory.config.PropertyResourceConfigurerTests` /
//! `PropertyPlaceholderConfigurerTests` (placeholder resolution of definition values).
//!
//! Spring's `BeanDefinitionBuilder` and the `BeanRegistry.Spec` customizers map to
//! ultrafast's `DefinitionBuilder`; the placeholder configurers' resolution is
//! `ultrafast_core::PlaceholderParser` applied to a property value, which is what
//! `PlaceholderConfigurerSupport` does for each definition value.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::Arc;

use ultrafast_beans::{BeanDefinition, BeansError, BoxError, DefaultListableBeanFactory};
use ultrafast_core::PlaceholderParser;

#[derive(Default)]
struct Foo;

#[derive(Default)]
struct TestBean;

// ------------------------------------------------------------------ BeanFactorySupplierTests

#[test]
fn bean_factory_supplier_tests__get_bean_when_using_regular_supplier() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<String>("test")
            .supplier(|| Arc::new("I am supplied".to_string()))
            .build(),
    )
    .unwrap();
    assert_eq!(
        *bf.get_bean_named::<String>("test").unwrap(),
        "I am supplied"
    );
}

#[test]
fn bean_factory_supplier_tests__get_bean_when_using_instance_supplier() {
    // `InstanceSupplier.of(registeredBean -> "I am bean " + name + ...)`: the factory sees the
    // container; the bean name arrives through the `BeanNameAware` hook.
    struct Named(std::sync::Mutex<String>);
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<Named>("test")
            .supplier(|| Arc::new(Named(std::sync::Mutex::new(String::new()))))
            .aware(|b: &Named, n: &str| *b.0.lock().unwrap() = format!("I am bean {n} of String"))
            .build(),
    )
    .unwrap();
    assert_eq!(
        *bf.get_bean_named::<Named>("test")
            .unwrap()
            .0
            .lock()
            .unwrap(),
        "I am bean test of String"
    );
}

#[test]
fn bean_factory_supplier_tests__get_bean_when_using_throwable_supplier() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<String>("test")
            .factory(|_| Ok(Arc::new("I am supplied".to_string())))
            .build(),
    )
    .unwrap();
    assert_eq!(
        *bf.get_bean_named::<String>("test").unwrap(),
        "I am supplied"
    );
}

fn failing_supplier(msg: &'static str) {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<String>("test")
            .factory(move |_| {
                let e: BoxError = msg.into();
                Err(BeansError::User(e))
            })
            .build(),
    )
    .unwrap();
    let err = bf.get_bean_instance("test").err().unwrap();
    assert!(
        matches!(err, BeansError::BeanCreation { ref name, .. } if name == "test"),
        "{err}"
    );
    assert!(matches!(err.root_cause(), BeansError::User(e) if e.to_string() == msg));
}

#[test]
fn bean_factory_supplier_tests__get_bean_when_using_throwable_supplier_that_throws_checked_exception()
 {
    failing_supplier("fail");
}

#[test]
fn bean_factory_supplier_tests__get_bean_when_using_throwable_supplier_that_throws_runtime_exception()
 {
    failing_supplier("fail");
}

// ------------------------------------------------------------------ BeanDefinitionBuilderTests

#[test]
fn bean_definition_builder_tests__builder_with_bean_class_with_simple_property() {
    let depends_on = ["A", "B", "C"];
    let mut b = BeanDefinition::builder::<TestBean>("tb").prototype();
    for d in depends_on {
        b = b.depends_on(d);
    }
    let rbd = b.build();
    assert!(!rbd.is_singleton());
    assert_eq!(rbd.bean_type, ultrafast_core::TypeKey::of::<TestBean>());
    assert_eq!(rbd.depends_on, depends_on);
}

#[test]
fn bean_definition_builder_tests__builder_with_bean_class_and_instance_supplier() {
    let bd = BeanDefinition::builder::<String>("s")
        .supplier(|| Arc::new("test".to_string()))
        .build();
    assert_eq!(bd.bean_type, ultrafast_core::TypeKey::of::<String>());
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(bd).unwrap();
    assert_eq!(*bf.get_bean_named::<String>("s").unwrap(), "test");
}

#[test]
fn bean_definition_builder_tests__builder_with_depends_on() {
    let bd = BeanDefinition::builder::<TestBean>("tb")
        .depends_on("test")
        .depends_on("test2")
        .build();
    assert_eq!(bd.depends_on, ["test", "test2"]);
}

#[test]
fn bean_definition_builder_tests__builder_with_primary() {
    assert!(
        BeanDefinition::builder::<TestBean>("tb")
            .primary()
            .build()
            .primary
    );
}

#[test]
fn bean_definition_builder_tests__builder_with_fallback() {
    assert!(
        BeanDefinition::builder::<TestBean>("tb")
            .fallback()
            .build()
            .fallback
    );
}

// ------------------------------------------------------------------ BeanRegistryAdapterTests

fn foo() -> ultrafast_beans::DefinitionBuilder<Foo> {
    BeanDefinition::builder::<Foo>("foo")
}

#[test]
fn bean_registry_adapter_tests__default_fallback() {
    assert!(!foo().build().fallback);
}

#[test]
fn bean_registry_adapter_tests__enable_fallback() {
    assert!(foo().fallback().build().fallback);
}

#[test]
fn bean_registry_adapter_tests__default_lazy_init() {
    assert!(!foo().build().lazy);
}

#[test]
fn bean_registry_adapter_tests__enable_lazy_init() {
    assert!(foo().lazy().build().lazy);
}

#[test]
fn bean_registry_adapter_tests__default_autowirable() {
    assert!(foo().build().autowire_candidate);
}

#[test]
fn bean_registry_adapter_tests__not_autowirable() {
    assert!(!foo().autowire_candidate(false).build().autowire_candidate);
}

#[test]
fn bean_registry_adapter_tests__default_order() {
    assert_eq!(foo().build().order, None);
}

#[test]
fn bean_registry_adapter_tests__custom_order() {
    assert_eq!(foo().order(1).build().order, Some(1));
}

#[test]
fn bean_registry_adapter_tests__default_primary() {
    assert!(!foo().build().primary);
}

#[test]
fn bean_registry_adapter_tests__enable_primary() {
    assert!(foo().primary().build().primary);
}

#[test]
fn bean_registry_adapter_tests__default_scope() {
    let bd = foo().build();
    assert_eq!(bd.scope, ultrafast_beans::SCOPE_SINGLETON);
    assert!(bd.is_singleton());
}

#[test]
fn bean_registry_adapter_tests__prototype_scope() {
    let bd = foo().prototype().build();
    assert_eq!(bd.scope, ultrafast_beans::SCOPE_PROTOTYPE);
    assert!(bd.is_prototype());
}

#[test]
fn bean_registry_adapter_tests__custom_scope() {
    assert_eq!(foo().scope("custom").build().scope, "custom");
}

#[test]
fn bean_registry_adapter_tests__custom_supplier() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(foo().supplier(|| Arc::new(Foo)).build())
        .unwrap();
    assert!(bf.get_bean_named::<Foo>("foo").is_ok());
}

#[test]
fn bean_registry_adapter_tests__register_via_another_registrar() {
    // `ChainedBeanRegistrar` delegates to `DefaultBeanRegistrar`.
    fn default_registrar(bf: &DefaultListableBeanFactory) {
        bf.register_bean_definition(foo().supplier(|| Arc::new(Foo)).build())
            .unwrap();
    }
    fn chained_registrar(bf: &DefaultListableBeanFactory) {
        default_registrar(bf);
    }
    let bf = DefaultListableBeanFactory::new();
    chained_registrar(&bf);
    assert!(bf.get_bean_definition("foo").is_ok());
}

// ------------------------------------------------------------------ QualifierAnnotationAutowireBeanFactoryTests

struct Person;

fn person(name: &str, qualified: bool, candidate: bool) -> BeanDefinition {
    let mut b = BeanDefinition::builder::<Person>(name)
        .supplier(|| Arc::new(Person))
        .autowire_candidate(candidate);
    if qualified {
        b = b.qualifier("TestQualifier");
    }
    b.build()
}

/// `isAutowireCandidate(name, descriptor)`: the bean is among the candidates resolved for an
/// injection point with that qualifier.
fn is_candidate(bf: &DefaultListableBeanFactory, name: &str, qualifier: Option<&str>) -> bool {
    let all = match qualifier {
        Some(q) => bf.inject_all::<Person>(Some(q)).unwrap(),
        None => bf.inject_all::<Person>(None).unwrap(),
    };
    let me = bf.get_bean_named::<Person>(name).unwrap();
    all.iter().any(|p| Arc::ptr_eq(p, &me))
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_default_with_irrelevant_descriptor()
 {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", false, true))
        .unwrap();
    assert!(is_candidate(&bf, "juergen", None));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_explicitly_false_with_irrelevant_descriptor()
 {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", false, false))
        .unwrap();
    assert!(!is_candidate(&bf, "juergen", None));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_with_field_descriptor() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", true, true))
        .unwrap();
    bf.register_bean_definition(person("mark", false, true))
        .unwrap();
    assert!(is_candidate(&bf, "juergen", None));
    assert!(is_candidate(&bf, "juergen", Some("TestQualifier")));
    assert!(is_candidate(&bf, "mark", None));
    assert!(!is_candidate(&bf, "mark", Some("TestQualifier")));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_explicitly_false_with_field_descriptor()
 {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", true, false))
        .unwrap();
    assert!(!is_candidate(&bf, "juergen", None));
    assert!(!is_candidate(&bf, "juergen", Some("TestQualifier")));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_with_constructor_descriptor()
 {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", true, true))
        .unwrap();
    bf.register_bean_definition(person("mark", false, true))
        .unwrap();
    assert!(is_candidate(&bf, "juergen", Some("TestQualifier")));
    assert!(!is_candidate(&bf, "mark", Some("TestQualifier")));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_with_method_descriptor() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", true, true))
        .unwrap();
    bf.register_bean_definition(person("mark", false, true))
        .unwrap();
    assert!(is_candidate(&bf, "juergen", None));
    assert!(is_candidate(&bf, "juergen", Some("TestQualifier")));
    assert!(is_candidate(&bf, "mark", None));
    assert!(!is_candidate(&bf, "mark", Some("TestQualifier")));
}

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_with_multiple_candidates_descriptor()
 {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(person("juergen", true, true))
        .unwrap();
    bf.register_bean_definition(person("mark", true, true))
        .unwrap();
    assert!(is_candidate(&bf, "juergen", Some("TestQualifier")));
    assert!(is_candidate(&bf, "mark", Some("TestQualifier")));
}

// ------------------------------------------------------------------ LookupAnnotationTests

#[test]
fn lookup_annotation_tests__with_generic_bean() {
    struct DoubleStore;
    struct FloatStore;
    struct NumberBean {
        double_store: Arc<DoubleStore>,
        float_store: Arc<FloatStore>,
    }
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<NumberBean>("numberBean")
            .factory(|bf| {
                Ok(Arc::new(NumberBean {
                    double_store: bf.inject::<DoubleStore>(None, Some("doubleStore"))?,
                    float_store: bf.inject::<FloatStore>(None, Some("floatStore"))?,
                }))
            })
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<DoubleStore>("doubleStore")
            .supplier(|| Arc::new(DoubleStore))
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<FloatStore>("floatStore")
            .supplier(|| Arc::new(FloatStore))
            .build(),
    )
    .unwrap();
    let bean = bf.get_bean_named::<NumberBean>("numberBean").unwrap();
    assert!(Arc::ptr_eq(
        &bf.get_bean::<DoubleStore>().unwrap(),
        &bean.double_store
    ));
    assert!(Arc::ptr_eq(
        &bf.get_bean::<FloatStore>().unwrap(),
        &bean.float_store
    ));
}

// ------------------------------------------------------------------ placeholder configurers

fn resolve(
    parser: &PlaceholderParser,
    value: &str,
    props: &HashMap<&str, &str>,
) -> Result<String, ultrafast_core::PlaceholderResolutionError> {
    parser.replace_placeholders(value, &|k| props.get(k).map(|v| v.to_string()))
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_unresolvable_placeholder()
 {
    let err = resolve(
        &PlaceholderParser::standard(false),
        "${ref}",
        &HashMap::new(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("ref"), "{err}");
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_ignore_unresolvable_placeholder()
 {
    assert_eq!(
        resolve(
            &PlaceholderParser::standard(true),
            "${ref}",
            &HashMap::new()
        )
        .unwrap(),
        "${ref}"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_nested_placeholder_in_key()
 {
    let props = HashMap::from([("key", "new"), ("mynewkey", "myname")]);
    assert_eq!(
        resolve(
            &PlaceholderParser::standard(false),
            "${my${key}key}",
            &props
        )
        .unwrap(),
        "myname"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_circular_reference() {
    let props = HashMap::from([("age", "99"), ("var", "${m}"), ("m", "${var}")]);
    let p = PlaceholderParser::standard(false);
    assert_eq!(resolve(&p, "${age}", &props).unwrap(), "99");
    assert!(resolve(&p, "name${var}", &props).is_err());
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_default_properties() {
    let props = HashMap::from([("test", "mytest")]);
    assert_eq!(
        resolve(&PlaceholderParser::standard(false), "${test}", &props).unwrap(),
        "mytest"
    );
}

#[test]
fn property_resource_configurer_tests__property_placeholder_configurer_with_inline_default() {
    assert_eq!(
        resolve(
            &PlaceholderParser::standard(false),
            "${test:mytest}",
            &HashMap::new()
        )
        .unwrap(),
        "mytest"
    );
}

#[test]
fn property_placeholder_configurer_tests__custom_placeholder_prefix_and_suffix() {
    let p = PlaceholderParser::new("@<", ">", Some(":"), Some('\\'), true);
    let props = HashMap::from([("key1", "systemKey1Value"), ("key2", "systemKey2Value")]);
    assert_eq!(resolve(&p, "@<key1>", &props).unwrap(), "systemKey1Value");
    assert_eq!(resolve(&p, "${key2}", &props).unwrap(), "${key2}");
}

#[test]
fn property_placeholder_configurer_tests__trim_values_is_off_by_default() {
    let props = HashMap::from([("my.name", " myValue  ")]);
    assert_eq!(
        resolve(&PlaceholderParser::standard(false), "${my.name}", &props).unwrap(),
        " myValue  "
    );
}

#[test]
fn property_placeholder_configurer_tests__resolve_from_local_properties() {
    let props = HashMap::from([("p1", "p1LocalPropsVal")]);
    assert_eq!(
        resolve(&PlaceholderParser::standard(false), "${p1}", &props).unwrap(),
        "p1LocalPropsVal"
    );
}
