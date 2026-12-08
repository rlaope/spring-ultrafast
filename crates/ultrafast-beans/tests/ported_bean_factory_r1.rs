//! Repair-round (r1) ports from `org.springframework.beans.factory.DefaultListableBeanFactoryTests`,
//! `support.BeanFactoryGenericsTests`, `support.BeanDefinitionBuilderTests` and
//! `support.QualifierAnnotationAutowireBeanFactoryTests`.
//!
//! Spring's factory-method definitions (`setFactoryMethodName`, `setFactoryBeanName`) become
//! definitions whose factory closure calls the method; "the factory was not initialized" becomes
//! "the closure was not called". Spring's `AUTOWIRE_BY_TYPE` / `AUTOWIRE_CONSTRUCTOR` array
//! points become `Vec<Arc<T>>` injection points. The `&name` (FactoryBean dereference)
//! assertions of these tests are not ported: ultrafast has no `FactoryBean` (see the gaps file).
#![allow(non_snake_case)]

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_beans::{BeanDefinition, BeansError, DefaultListableBeanFactory};
use ultrafast_core::TypeKey;

#[derive(Default)]
struct TestBean {
    name: String,
}

fn lbf() -> DefaultListableBeanFactory {
    DefaultListableBeanFactory::new()
}

fn register_value<T: Send + Sync + 'static>(bf: &DefaultListableBeanFactory, name: &str, v: T) {
    let v = Arc::new(v);
    bf.register_bean_definition(
        BeanDefinition::builder::<T>(name)
            .supplier(move || v.clone())
            .build(),
    )
    .unwrap();
}

// ------------------------------------------------------------------ factory methods, type matching

/// Registers `x1` as a factory-method bean (`TestBeanFactory.createTestBean()` /
/// `createTestBeanNonStatic()`), returning the "factory was called" flag.
fn register_factory_method(bf: &DefaultListableBeanFactory, prototype: bool) -> Arc<AtomicBool> {
    let initialized = Arc::new(AtomicBool::new(false));
    let flag = initialized.clone();
    let mut b = BeanDefinition::builder::<TestBean>("x1").factory(move |_| {
        flag.store(true, Ordering::SeqCst);
        Ok(Arc::new(TestBean::default()))
    });
    if prototype {
        b = b.prototype();
    }
    bf.register_bean_definition(b.build()).unwrap();
    initialized
}

fn assert_found_by_non_eager_type_matching(
    bf: &DefaultListableBeanFactory,
    name: &str,
    prototype: bool,
) {
    assert_eq!(bf.get_bean_names_for_type::<TestBean>(), ["x1"]);
    assert!(!bf.contains_singleton("x1"));
    assert!(bf.contains_bean(name));
    assert!(!bf.contains_bean(&format!("&{name}")));
    assert_eq!(bf.is_singleton(name).unwrap(), !prototype);
    assert_eq!(bf.is_prototype(name).unwrap(), prototype);
    assert!(bf.is_type_match(name, TypeKey::of::<TestBean>()));
    assert!(!bf.is_type_match(&format!("&{name}"), TypeKey::of::<TestBean>()));
    assert_eq!(bf.get_type(name), Some(TypeKey::of::<TestBean>()));
    assert_eq!(bf.get_type(&format!("&{name}")), None);
}

fn factory_method_found_by_non_eager_type_matching(prototype: bool, with_factory_bean: bool) {
    let bf = lbf();
    let factory_initialized = Arc::new(AtomicBool::new(false));
    if with_factory_bean {
        // `factory` (TestBeanFactory instance) on which `createTestBeanNonStatic` is called.
        let flag = factory_initialized.clone();
        bf.register_bean_definition(
            BeanDefinition::builder::<String>("factory")
                .factory(move |_| {
                    flag.store(true, Ordering::SeqCst);
                    Ok(Arc::new("TestBeanFactory".to_string()))
                })
                .build(),
        )
        .unwrap();
    }
    let initialized = register_factory_method(&bf, prototype);
    assert_found_by_non_eager_type_matching(&bf, "x1", prototype);
    assert!(!initialized.load(Ordering::SeqCst));
    assert!(!factory_initialized.load(Ordering::SeqCst));
    if with_factory_bean && prototype {
        bf.register_alias("x1", "x2").unwrap();
        assert!(bf.contains_bean("x2"));
        assert!(!bf.contains_bean("&x2"));
        assert!(!bf.is_singleton("x2").unwrap());
        assert!(bf.is_prototype("x2").unwrap());
        assert!(bf.is_type_match("x2", TypeKey::of::<TestBean>()));
        assert_eq!(bf.get_type("x2"), Some(TypeKey::of::<TestBean>()));
        assert_eq!(bf.get_aliases("x1"), ["x2"]);
        assert!(!initialized.load(Ordering::SeqCst));
    }
}

#[test]
fn default_listable_bean_factory_tests__static_factory_method_found_by_non_eager_type_matching() {
    factory_method_found_by_non_eager_type_matching(false, false);
}

#[test]
fn default_listable_bean_factory_tests__static_prototype_factory_method_found_by_non_eager_type_matching()
 {
    factory_method_found_by_non_eager_type_matching(true, false);
}

#[test]
fn default_listable_bean_factory_tests__non_static_factory_method_found_by_non_eager_type_matching()
{
    factory_method_found_by_non_eager_type_matching(false, true);
}

#[test]
fn default_listable_bean_factory_tests__non_static_prototype_factory_method_found_by_non_eager_type_matching()
 {
    factory_method_found_by_non_eager_type_matching(true, true);
}

// ------------------------------------------------------------------ array references / autowiring

/// `TestBean` with a `String[] stringArray` property.
struct StringArrayBean {
    string_array: Vec<Arc<String>>,
}

#[test]
fn default_listable_bean_factory_tests__array_reference_by_name() {
    // `stringArray` = `RuntimeBeanReference("string")`: one bean converted to a one-element array.
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<StringArrayBean>("self")
            .factory(|bf| {
                Ok(Arc::new(StringArrayBean {
                    string_array: vec![bf.get_bean_named::<String>("string")?],
                }))
            })
            .build(),
    )
    .unwrap();
    register_value(&bf, "string", "A".to_string());
    let s = bf.get_bean_named::<StringArrayBean>("self").unwrap();
    let v: Vec<&str> = s.string_array.iter().map(|s| s.as_str()).collect();
    assert_eq!(v, ["A"]);
}

#[test]
fn default_listable_bean_factory_tests__array_reference_by_type() {
    // `stringArray` = `RuntimeBeanReference(String.class)`.
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<StringArrayBean>("self")
            .factory(|bf| {
                Ok(Arc::new(StringArrayBean {
                    string_array: vec![bf.get_bean::<String>()?],
                }))
            })
            .build(),
    )
    .unwrap();
    register_value(&bf, "string", "A".to_string());
    let s = bf.get_bean_named::<StringArrayBean>("self").unwrap();
    let v: Vec<&str> = s.string_array.iter().map(|s| s.as_str()).collect();
    assert_eq!(v, ["A"]);
}

#[derive(Debug, PartialEq)]
struct UrlResource(&'static str);

/// `ArrayBean(Integer[] integerArray, Resource[] resourceArray)` / `setResourceArray`.
struct ArrayBean {
    integer_array: Vec<Arc<i32>>,
    resource_array: Vec<Arc<UrlResource>>,
}

fn register_array_bean(bf: &DefaultListableBeanFactory, integers: bool, resources: bool) {
    bf.register_bean_definition(
        BeanDefinition::builder::<ArrayBean>("arrayBean")
            .factory(move |bf| {
                Ok(Arc::new(ArrayBean {
                    integer_array: if integers {
                        bf.inject_all::<i32>(None)?
                    } else {
                        Vec::new()
                    },
                    resource_array: if resources {
                        bf.inject_all::<UrlResource>(None)?
                    } else {
                        Vec::new()
                    },
                }))
            })
            .build(),
    )
    .unwrap();
}

fn register_resources(bf: &DefaultListableBeanFactory) {
    register_value(bf, "resource1", UrlResource("http://localhost:8080"));
    register_value(bf, "resource2", UrlResource("http://localhost:9090"));
}

fn register_integers(bf: &DefaultListableBeanFactory) {
    register_value(bf, "integer1", 4i32);
    register_value(bf, "integer2", 5i32);
}

fn assert_resources(ab: &ArrayBean) {
    assert_eq!(ab.resource_array.len(), 2);
    assert_eq!(*ab.resource_array[0], UrlResource("http://localhost:8080"));
    assert_eq!(*ab.resource_array[1], UrlResource("http://localhost:9090"));
}

fn assert_integers(ab: &ArrayBean) {
    let v: Vec<i32> = ab.integer_array.iter().map(|i| **i).collect();
    assert_eq!(v, [4, 5]);
}

#[test]
fn default_listable_bean_factory_tests__array_property_with_autowiring() {
    let bf = lbf();
    register_resources(&bf);
    register_array_bean(&bf, false, true);
    let ab = bf.get_bean_named::<ArrayBean>("arrayBean").unwrap();
    assert_resources(&ab);
}

#[test]
fn default_listable_bean_factory_tests__array_constructor_with_autowiring() {
    let bf = lbf();
    register_integers(&bf);
    register_array_bean(&bf, true, false);
    let ab = bf.get_bean_named::<ArrayBean>("arrayBean").unwrap();
    assert_integers(&ab);
}

#[test]
fn default_listable_bean_factory_tests__double_array_constructor_with_autowiring() {
    let bf = lbf();
    register_integers(&bf);
    register_resources(&bf);
    register_array_bean(&bf, true, true);
    let ab = bf.get_bean_named::<ArrayBean>("arrayBean").unwrap();
    assert_integers(&ab);
    assert_resources(&ab);
}

// ------------------------------------------------------------------ factory methods on a bean instance

/// `BeanWithFactoryMethod` (name `tony` from its property values) with `create()`,
/// `createWithArgs(String)` and `createGeneric()` (declared return type `Object`).
struct BeanWithFactoryMethod {
    name: String,
}

type AnyBean = dyn Any + Send + Sync;

fn find_type_of_prototype_factory_method_on_bean_instance(singleton: bool) {
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<BeanWithFactoryMethod>("factoryBeanInstance")
            .supplier(|| {
                Arc::new(BeanWithFactoryMethod {
                    name: "tony".into(),
                })
            })
            .build(),
    )
    .unwrap();
    let mut with_props = BeanDefinition::builder::<TestBean>("fmWithProperties").factory(|bf| {
        let f = bf.get_bean_named::<BeanWithFactoryMethod>("factoryBeanInstance")?;
        Ok(Arc::new(TestBean {
            name: f.name.clone(),
        }))
    });
    let mut generic = BeanDefinition::builder::<AnyBean>("fmGeneric").factory(|bf| {
        let f = bf.get_bean_named::<BeanWithFactoryMethod>("factoryBeanInstance")?;
        Ok(Arc::new(TestBean {
            name: f.name.clone(),
        }) as Arc<AnyBean>)
    });
    let mut with_args = BeanDefinition::builder::<TestBean>("fmWithArgs").factory(|bf| {
        bf.get_bean_named::<BeanWithFactoryMethod>("factoryBeanInstance")?;
        Ok(Arc::new(TestBean {
            name: "gordon".into(),
        }))
    });
    if !singleton {
        with_props = with_props.prototype();
        generic = generic.prototype();
        with_args = with_args.prototype();
    }
    bf.register_bean_definition(with_props.build()).unwrap();
    bf.register_bean_definition(generic.build()).unwrap();
    bf.register_bean_definition(with_args.build()).unwrap();

    assert_eq!(bf.get_bean_definition_count(), 4);
    assert_eq!(
        bf.get_bean_names_for_type::<TestBean>(),
        ["fmWithProperties", "fmWithArgs"]
    );

    let tb = bf.get_bean_named::<TestBean>("fmWithProperties").unwrap();
    let second = bf.get_bean_named::<TestBean>("fmWithProperties").unwrap();
    assert_eq!(Arc::ptr_eq(&tb, &second), singleton);
    assert_eq!(tb.name, "tony");

    let g = bf.get_bean_named::<AnyBean>("fmGeneric").unwrap();
    let g2 = bf.get_bean_named::<AnyBean>("fmGeneric").unwrap();
    assert_eq!(Arc::ptr_eq(&g, &g2), singleton);
    assert_eq!(g.downcast_ref::<TestBean>().unwrap().name, "tony");

    let tb2 = bf.get_bean_named::<TestBean>("fmWithArgs").unwrap();
    let second = bf.get_bean_named::<TestBean>("fmWithArgs").unwrap();
    assert_eq!(Arc::ptr_eq(&tb2, &second), singleton);
    assert_eq!(tb2.name, "gordon");
}

#[test]
fn default_listable_bean_factory_tests__find_type_of_singleton_factory_method_on_bean_instance() {
    find_type_of_prototype_factory_method_on_bean_instance(true);
}

#[test]
fn default_listable_bean_factory_tests__find_type_of_prototype_factory_method_on_bean_instance() {
    find_type_of_prototype_factory_method_on_bean_instance(false);
}

// ------------------------------------------------------------------ BeanFactoryGenericsTests

/// `NumberStore<T extends Number>`; `NumberStore<?>` is `dyn AnyNumberStore`.
trait NumberStore<T>: Send + Sync {}
trait AnyNumberStore: Send + Sync {}
struct DoubleStore;
impl NumberStore<f64> for DoubleStore {}
impl AnyNumberStore for DoubleStore {}
struct FloatStore;
impl NumberStore<f32> for FloatStore {}
impl AnyNumberStore for FloatStore {}

fn addr<T: ?Sized>(a: &Arc<T>) -> *const () {
    Arc::as_ptr(a) as *const ()
}

/// `NumberStoreFactory`: `@Order(1) newDoubleStore()` as `store1`, `@Order(0) newFloatStore()`
/// as `store2`.
fn register_stores(bf: &DefaultListableBeanFactory) {
    bf.register_bean_definition(
        BeanDefinition::builder::<DoubleStore>("store1")
            .supplier(|| Arc::new(DoubleStore))
            .provides::<dyn NumberStore<f64>>(|s| s)
            .provides::<dyn AnyNumberStore>(|s| s)
            .order(1)
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(
        BeanDefinition::builder::<FloatStore>("store2")
            .supplier(|| Arc::new(FloatStore))
            .provides::<dyn NumberStore<f32>>(|s| s)
            .provides::<dyn AnyNumberStore>(|s| s)
            .order(0)
            .build(),
    )
    .unwrap();
}

#[test]
fn bean_factory_generics_tests__generic_matching_with_full_type_differentiation() {
    struct NumberBean {
        double_store: Arc<dyn NumberStore<f64>>,
        float_store: Arc<dyn NumberStore<f32>>,
    }
    let bf = lbf();
    register_stores(&bf);
    bf.register_bean_definition(
        BeanDefinition::builder::<NumberBean>("numberBean")
            .prototype()
            .factory(|bf| {
                Ok(Arc::new(NumberBean {
                    double_store: bf.inject(None, Some("doubleStore"))?,
                    float_store: bf.inject(None, Some("floatStore"))?,
                }))
            })
            .build(),
    )
    .unwrap();
    let store1 = bf.get_bean_named::<dyn AnyNumberStore>("store1").unwrap();
    let store2 = bf.get_bean_named::<dyn AnyNumberStore>("store2").unwrap();
    for _ in 0..2 {
        let nb = bf.get_bean::<NumberBean>().unwrap();
        assert_eq!(addr(&nb.double_store), addr(&store1));
        assert_eq!(addr(&nb.float_store), addr(&store2));
    }
    assert_eq!(
        bf.get_bean_names_for_type::<dyn AnyNumberStore>(),
        ["store1", "store2"]
    );
    assert_eq!(
        bf.get_bean_names_for_type::<dyn NumberStore<f64>>(),
        ["store1"]
    );
    assert_eq!(
        bf.get_bean_names_for_type::<dyn NumberStore<f32>>(),
        ["store2"]
    );

    let number = bf.get_bean_provider::<dyn AnyNumberStore>();
    let double = bf.get_bean_provider::<dyn NumberStore<f64>>();
    let float = bf.get_bean_provider::<dyn NumberStore<f32>>();
    assert!(matches!(
        number.get_object().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(matches!(
        number.get_if_available().err().unwrap(),
        BeansError::NoUniqueBeanDefinition { .. }
    ));
    assert!(number.get_if_unique().unwrap().is_none());
    assert_eq!(addr(&double.get_object().unwrap()), addr(&store1));
    assert_eq!(
        addr(&double.get_if_available().unwrap().unwrap()),
        addr(&store1)
    );
    assert_eq!(
        addr(&double.get_if_unique().unwrap().unwrap()),
        addr(&store1)
    );
    assert_eq!(addr(&float.get_object().unwrap()), addr(&store2));
    assert_eq!(
        addr(&float.get_if_available().unwrap().unwrap()),
        addr(&store2)
    );
    assert_eq!(
        addr(&float.get_if_unique().unwrap().unwrap()),
        addr(&store2)
    );

    let all: Vec<_> = number.stream().unwrap().iter().map(addr).collect();
    assert_eq!(all, [addr(&store1), addr(&store2)]);
    let ordered: Vec<_> = number.ordered_stream().unwrap().iter().map(addr).collect();
    assert_eq!(ordered, [addr(&store2), addr(&store1)]);
    let d: Vec<_> = double.stream().unwrap().iter().map(addr).collect();
    assert_eq!(d, [addr(&store1)]);
    let d: Vec<_> = double.ordered_stream().unwrap().iter().map(addr).collect();
    assert_eq!(d, [addr(&store1)]);
    let f: Vec<_> = float.stream().unwrap().iter().map(addr).collect();
    assert_eq!(f, [addr(&store2)]);
    let f: Vec<_> = float.ordered_stream().unwrap().iter().map(addr).collect();
    assert_eq!(f, [addr(&store2)]);
}

#[test]
fn bean_factory_generics_tests__generic_matching_with_unresolved_ordered_stream() {
    let bf = lbf();
    register_stores(&bf);
    let provider = bf.get_bean_provider::<dyn AnyNumberStore>();
    let ordered: Vec<_> = provider
        .ordered_stream()
        .unwrap()
        .iter()
        .map(addr)
        .collect();
    assert_eq!(
        ordered,
        [
            addr(&bf.get_bean_named::<dyn AnyNumberStore>("store2").unwrap()),
            addr(&bf.get_bean_named::<dyn AnyNumberStore>("store1").unwrap())
        ]
    );
}

// ------------------------------------------------------------------ BeanDefinitionBuilderTests

type IntToString = dyn Fn(i32) -> String + Send + Sync;

#[test]
fn bean_definition_builder_tests__builder_with_resolvable_type_and_instance_supplier() {
    // `rootBeanDefinition(ResolvableType Function<Integer, String>, () -> function)`.
    let def = BeanDefinition::builder::<IntToString>("function")
        .supplier(|| Arc::new(|i: i32| format!("value {i}")) as Arc<IntToString>)
        .build();
    assert_eq!(def.bean_type, TypeKey::of::<IntToString>());
    let bf = lbf();
    bf.register_bean_definition(def).unwrap();
    let f = bf.get_bean_named::<IntToString>("function").unwrap();
    assert_eq!(f(1), "value 1");
}

// ------------------------------------------------------------------ QualifierAnnotationAutowireBeanFactoryTests

#[test]
fn qualifier_annotation_autowire_bean_factory_tests__autowire_candidate_with_short_class_name() {
    // The definition's qualifier is the short class name of `@TestQualifier`; a point qualified
    // with `@TestQualifier` and an unqualified point both accept it.
    struct Person;
    let bf = lbf();
    bf.register_bean_definition(
        BeanDefinition::builder::<Person>("juergen")
            .supplier(|| Arc::new(Person))
            .qualifier("TestQualifier")
            .build(),
    )
    .unwrap();
    let me = bf.get_bean_named::<Person>("juergen").unwrap();
    let qualified = bf.inject_all::<Person>(Some("TestQualifier")).unwrap();
    let nonqualified = bf.inject_all::<Person>(None).unwrap();
    assert!(qualified.iter().any(|p| Arc::ptr_eq(p, &me)));
    assert!(nonqualified.iter().any(|p| Arc::ptr_eq(p, &me)));
    assert!(
        bf.inject_all::<Person>(Some("OtherQualifier"))
            .unwrap()
            .is_empty()
    );
}
