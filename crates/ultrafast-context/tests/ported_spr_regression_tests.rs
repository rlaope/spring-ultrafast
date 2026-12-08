//! Small Spring regression tests (`SprNNNNTests` and friends) from spring-context:
//! `Spr11310Tests`, `SimpleThreadScopeTests`, `Spr12278Tests`, `ConfigurationMetaAnnotationTests`.
//!
//! - `@Autowired List<String>` / `String[]` is a `Vec<Arc<String>>` field, ordered by
//!   `#[order(n)]` on the `#[bean]` methods (unordered last).
//! - Spring's `SimpleThreadScope` (one instance per thread) is a thread-keyed `Scope`
//!   registered as `"thread"` (the XML `CustomScopeConfigurer` is `builder().scope(..)`).
//! - Constructor injection is a `#[component]` struct's fields; a `#[bean]` method stands for a
//!   class with several constructors (it decides which one to call).
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

use ultrafast_context::beans::Instance;
use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError, Scope};
use ultrafast_macros::{component, configuration};

// ---------------------------------------------------------------- Spr11310Tests

#[configuration]
pub struct OrderedListConfig;

#[configuration]
impl OrderedListConfig {
    #[bean]
    #[order(50)]
    fn first(&self) -> String {
        "first".into()
    }

    #[bean]
    fn unknown_order(&self) -> String {
        "unknownOrder".into()
    }

    #[bean]
    #[order(5)]
    fn second(&self) -> String {
        "second".into()
    }
}

#[component]
pub struct StringHolder {
    pub items_list: Vec<Arc<String>>,
}

fn string_holder_items() -> Vec<String> {
    let context = ApplicationContext::builder()
        .register::<OrderedListConfig>()
        .register::<StringHolder>()
        .refresh()
        .unwrap();
    let items = context
        .get_bean::<StringHolder>()
        .unwrap()
        .items_list
        .iter()
        .map(|s| s.as_str().to_owned())
        .collect();
    context.close();
    items
}

#[test]
fn spr11310_tests__ordered_list() {
    assert_eq!(
        string_holder_items(),
        vec!["second", "first", "unknownOrder"]
    );
}

#[test]
fn spr11310_tests__ordered_array() {
    // `String[]` injection is the same ordered collection.
    let items = string_holder_items();
    assert_eq!(items.len(), 3);
    assert_eq!(items, ["second", "first", "unknownOrder"]);
}

// ---------------------------------------------------------------- SimpleThreadScopeTests

/// Spring's `SimpleThreadScope`: a bean map per thread.
#[derive(Default)]
pub struct SimpleThreadScope {
    beans: Mutex<HashMap<(ThreadId, String), Instance>>,
}

impl Scope for SimpleThreadScope {
    fn get(
        &self,
        name: &str,
        create: &dyn Fn() -> Result<Instance, BeansError>,
    ) -> Result<Instance, BeansError> {
        let key = (std::thread::current().id(), name.to_string());
        if let Some(b) = self.beans.lock().unwrap().get(&key) {
            return Ok(b.clone());
        }
        let b = create()?;
        self.beans.lock().unwrap().insert(key, b.clone());
        Ok(b)
    }

    fn remove(&self, name: &str) -> Option<Instance> {
        let key = (std::thread::current().id(), name.to_string());
        self.beans.lock().unwrap().remove(&key)
    }
}

pub struct TestBean {
    pub spouse: Option<Arc<TestBean>>,
}

fn thread_scope_context() -> ApplicationContext {
    ApplicationContext::builder()
        .scope("thread", Arc::new(SimpleThreadScope::default()))
        .register_definition(
            BeanDefinition::builder::<TestBean>("removeNodeStatusScreen")
                .factory(|bf| {
                    Ok(Arc::new(TestBean {
                        spouse: Some(bf.get_bean_named::<TestBean>("removeNodeStatusPresenter")?),
                    }))
                })
                .scope("thread")
                .build(),
        )
        .register_definition(
            BeanDefinition::builder::<TestBean>("removeNodeStatusPresenter")
                .supplier(|| Arc::new(TestBean { spouse: None }))
                .scope("thread")
                .build(),
        )
        .refresh()
        .unwrap()
}

#[test]
fn simple_thread_scope_tests__get_from_scope() {
    let ctx = thread_scope_context();
    let name = "removeNodeStatusScreen";
    let bean = ctx.get_bean_named::<TestBean>(name).unwrap();
    assert!(bean.spouse.is_some());
    assert!(Arc::ptr_eq(
        &ctx.get_bean_named::<TestBean>(name).unwrap(),
        &bean
    ));
    let bean2 = ctx.get_bean_named::<TestBean>(name).unwrap();
    assert!(Arc::ptr_eq(&bean2, &bean));
    ctx.close();
}

#[test]
fn simple_thread_scope_tests__get_multiple_instances() {
    let ctx = thread_scope_context();
    let (c1, c2) = (ctx.clone(), ctx.clone());
    let t1 = std::thread::spawn(move || {
        c1.get_bean_named::<TestBean>("removeNodeStatusScreen")
            .unwrap()
    });
    let t2 = std::thread::spawn(move || {
        c2.get_bean_named::<TestBean>("removeNodeStatusScreen")
            .unwrap()
    });
    let b0 = t1.join().unwrap();
    let b1 = t2.join().unwrap();
    assert!(!Arc::ptr_eq(&b1, &b0));
    ctx.close();
}

// ---------------------------------------------------------------- Spr12278Tests

#[configuration]
pub struct BaseConfiguration;

#[configuration]
impl BaseConfiguration {
    #[bean]
    fn autowired_name(&self) -> String {
        "foo".into()
    }
}

/// Single constructor, implicit wiring: the field is injected from the `String` bean.
#[component]
pub struct SingleConstructorComponent {
    pub autowired_name: Arc<String>,
}

#[test]
fn spr12278_tests__component_single_constructor() {
    let context = ApplicationContext::builder()
        .register::<BaseConfiguration>()
        .register::<SingleConstructorComponent>()
        .refresh()
        .unwrap();
    assert_eq!(
        context
            .get_bean::<SingleConstructorComponent>()
            .unwrap()
            .autowired_name
            .as_str(),
        "foo"
    );
    context.close();
}

pub struct TwoConstructorsComponent {
    pub name: String,
}

impl TwoConstructorsComponent {
    pub fn new(name: String) -> Self {
        TwoConstructorsComponent { name }
    }
}

impl Default for TwoConstructorsComponent {
    fn default() -> Self {
        TwoConstructorsComponent::new("fallback".into())
    }
}

#[test]
fn spr12278_tests__component_two_constructors_no_hint() {
    // Without a hint Spring uses the default constructor: the definition's supplier.
    let context = ApplicationContext::builder()
        .register::<BaseConfiguration>()
        .register_definition(
            BeanDefinition::builder::<TwoConstructorsComponent>("twoConstructorsComponent")
                .supplier(|| Arc::new(TwoConstructorsComponent::default()))
                .build(),
        )
        .refresh()
        .unwrap();
    assert_eq!(
        context.get_bean::<TwoConstructorsComponent>().unwrap().name,
        "fallback"
    );
    context.close();
}

// ---------------------------------------------------------------- ConfigurationMetaAnnotationTests

pub struct Spouse;

pub struct MetaTestBean {
    pub spouse: Arc<Spouse>,
}

/// `@TestConfiguration("customName")` (a composed `@Configuration`) names the configuration.
#[configuration("customName")]
pub struct MetaConfig;

#[configuration]
impl MetaConfig {
    #[bean]
    fn a(&self, b: Arc<Spouse>) -> MetaTestBean {
        MetaTestBean { spouse: b }
    }

    #[bean]
    fn b(&self) -> Spouse {
        Spouse
    }
}

#[test]
fn configuration_meta_annotation_tests__custom_configuration_stereotype() {
    let ctx = ApplicationContext::builder()
        .register::<MetaConfig>()
        .refresh()
        .unwrap();
    assert!(ctx.contains_bean("customName"));
    let a = ctx.get_bean_named::<MetaTestBean>("a").unwrap();
    let b = ctx.get_bean_named::<Spouse>("b").unwrap();
    assert!(Arc::ptr_eq(&b, &a.spouse));
    ctx.close();
}
