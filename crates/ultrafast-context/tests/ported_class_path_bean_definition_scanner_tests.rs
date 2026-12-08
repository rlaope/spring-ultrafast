//! Ported from `org.springframework.context.annotation.ClassPathBeanDefinitionScannerTests`.
//!
//! `new ClassPathBeanDefinitionScanner(context).scan("example.scannable")` is
//! `builder().scan("<crate>::scannable")`: every `#[component]`-family type whose module path
//! starts with the prefix is registered at refresh. Java packages are Rust modules here
//! (`scannable`, `annotation2`, `annotation3`, `annotation5`) holding the same fixtures as
//! `example.scannable` and `org.springframework.context.annotationN`. Spring's annotation-config
//! processor beans (`AnnotationConfigUtils.*_BEAN_NAME`) do not exist in ultrafast (annotation
//! processing is done by the macros), so assertions about them are dropped.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_context::{ApplicationContext, ApplicationContextBuilder, BeanDefinition};

pub trait FooDao: Send + Sync {
    fn find_foo(&self, id: i32) -> String;
}

pub trait FooService: Send + Sync {
    fn foo(&self, id: i32) -> String;
    fn is_init_called(&self) -> bool;
}

pub mod scannable {
    use super::*;
    use ultrafast_macros::{component, repository, service};

    #[service(provides(dyn FooService))]
    #[primary]
    #[lazy]
    #[depends_on("myNamedComponent")]
    pub struct FooServiceImpl {
        pub foo_dao: Arc<dyn FooDao>,
        #[default]
        pub init_called: AtomicBool,
    }

    #[service]
    impl FooServiceImpl {
        #[post_construct]
        fn init(&self) {
            assert!(
                !self.init_called.swap(true, Ordering::SeqCst),
                "Init already called"
            );
        }
    }

    impl FooService for FooServiceImpl {
        fn foo(&self, id: i32) -> String {
            self.foo_dao.find_foo(id)
        }

        fn is_init_called(&self) -> bool {
            self.init_called.load(Ordering::SeqCst)
        }
    }

    #[repository(provides(dyn FooDao))]
    #[qualifier("testing")]
    pub struct StubFooDao;

    impl FooDao for StubFooDao {
        fn find_foo(&self, _id: i32) -> String {
            "bar".into()
        }
    }

    #[component("myNamedComponent")]
    #[lazy]
    pub struct NamedComponent;

    #[repository("myNamedDao")]
    pub struct NamedStubDao;

    /// `@CustomStereotype` = `@Service("thoreau") @Scope("prototype")`.
    #[service("thoreau")]
    #[scope("prototype")]
    pub struct DefaultNamedComponent;

    /// `@Aspect` component (the aspect itself is not applicable).
    #[component]
    pub struct ServiceInvocationCounter;
}

pub mod annotation5 {
    use super::*;
    use ultrafast_macros::repository;

    /// `@MyRepository` = `@Repository @Primary @Lazy`.
    #[repository(provides(dyn FooDao))]
    #[primary]
    #[lazy]
    pub struct OtherFooDao;

    impl FooDao for OtherFooDao {
        fn find_foo(&self, _id: i32) -> String {
            "other".into()
        }
    }
}

const SCANNABLE_BEANS: [&str; 6] = [
    "fooServiceImpl",
    "stubFooDao",
    "myNamedComponent",
    "myNamedDao",
    "thoreau",
    "serviceInvocationCounter",
];

fn base_package() -> String {
    concat!(module_path!(), "::scannable").to_string()
}

fn annotation5() -> String {
    concat!(module_path!(), "::annotation5").to_string()
}

fn scan(packages: &[String]) -> ApplicationContextBuilder {
    packages
        .iter()
        .fold(ApplicationContext::builder(), |b, p| b.scan(p))
}

fn assert_scannable_beans(ctx: &ApplicationContext) {
    for name in SCANNABLE_BEANS {
        assert!(ctx.contains_bean(name), "{name}");
    }
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_post_processors()
{
    let ctx = scan(&[base_package()]).refresh().unwrap();
    assert!(ctx.get_bean_definition_count() >= SCANNABLE_BEANS.len());
    assert_scannable_beans(&ctx);
    let foo_service = ctx
        .get_bean_named::<scannable::FooServiceImpl>("fooServiceImpl")
        .unwrap();
    // `@DependsOn("myNamedComponent")` created the lazy named component first.
    assert!(ctx.bean_factory().contains_singleton("myNamedComponent"));
    assert_eq!(foo_service.foo(123), "bar");
    assert!(
        ctx.bean_factory()
            .get_bean_definition("thoreau")
            .unwrap()
            .is_prototype()
    );
    ctx.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_primary_lazy_bean()
 {
    let ctx = scan(&[base_package(), annotation5()]).refresh().unwrap();
    assert_scannable_beans(&ctx);
    assert!(ctx.contains_bean("otherFooDao"));
    assert!(!ctx.bean_factory().contains_singleton("otherFooDao"));
    assert!(!ctx.bean_factory().contains_singleton("fooServiceImpl"));
    let foo_service = ctx
        .get_bean_named::<scannable::FooServiceImpl>("fooServiceImpl")
        .unwrap();
    assert!(ctx.bean_factory().contains_singleton("otherFooDao"));
    assert_eq!(foo_service.foo(123), "other");
    ctx.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__double_scan() {
    // Scanning the same package twice registers each component once and does not fail.
    let single = scan(&[base_package()]).refresh().unwrap();
    let ctx = scan(&[base_package(), base_package()]).refresh().unwrap();
    assert_scannable_beans(&ctx);
    assert_eq!(
        ctx.get_bean_definition_count(),
        single.get_bean_definition_count()
    );
    single.close();
    ctx.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_no_post_processors()
 {
    let ctx = scan(&[base_package()]).refresh().unwrap();
    assert_eq!(ctx.get_bean_definition_count(), SCANNABLE_BEANS.len());
    assert_scannable_beans(&ctx);
    ctx.close();
}

pub struct TestBean;

fn explicit_stub_foo_dao() -> BeanDefinition {
    BeanDefinition::builder::<TestBean>("stubFooDao")
        .supplier(|| Arc::new(TestBean))
        .build()
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_overriding_bean()
{
    // Spring: "should not fail!" with an explicit "stubFooDao" registered before the scan.
    let ctx = scan(&[base_package()])
        .allow_bean_definition_overriding(true)
        .register_definition(explicit_stub_foo_dao())
        .refresh()
        .unwrap();
    assert!(ctx.contains_bean("stubFooDao"));
    ctx.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_overriding_bean_not_allowed()
 {
    let err = scan(&[base_package()])
        .allow_bean_definition_overriding(false)
        .register_definition(explicit_stub_foo_dao())
        .refresh()
        .expect_err("overriding is not allowed");
    assert!(err.to_string().contains("stubFooDao"), "{err}");
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_overridden_equal_named_bean()
 {
    let explicit = BeanDefinition::builder::<scannable::NamedStubDao>("myNamedDao")
        .supplier(|| Arc::new(scannable::NamedStubDao))
        .build();
    let ctx = scan(&[base_package()])
        .register_definition(explicit)
        .refresh()
        .unwrap();
    // The scanned definition replaces the explicit one of the same name: no extra definition.
    assert_eq!(ctx.get_bean_definition_count(), SCANNABLE_BEANS.len());
    assert_scannable_beans(&ctx);
    ctx.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__multiple_scan_calls() {
    let initial = ApplicationContext::builder().refresh().unwrap();
    let initial_count = initial.get_bean_definition_count();
    initial.close();
    let first = scan(&[base_package()]).refresh().unwrap();
    let scanned = first.get_bean_definition_count() - initial_count;
    assert!(scanned >= SCANNABLE_BEANS.len());
    first.close();
    let added_ctx = scan(&[annotation5()]).refresh().unwrap();
    let added = added_ctx.get_bean_definition_count() - initial_count;
    added_ctx.close();
    let both = scan(&[base_package(), annotation5()]).refresh().unwrap();
    assert_eq!(
        both.get_bean_definition_count(),
        initial_count + scanned + added
    );
    both.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__multiple_base_packages_with_defaults_only() {
    let single = scan(&[base_package()]).refresh().unwrap();
    let multi = scan(&[base_package(), annotation5()]).refresh().unwrap();
    assert!(single.get_bean_definition_count() >= SCANNABLE_BEANS.len());
    assert!(multi.get_bean_definition_count() > single.get_bean_definition_count());
    single.close();
    multi.close();
}

#[test]
fn class_path_bean_definition_scanner_tests__simple_scan_with_default_filters_and_same_bean_twice()
{
    // Registering a scanned component explicitly as well does not fail.
    let ctx = scan(&[base_package()])
        .register::<scannable::StubFooDao>()
        .refresh()
        .unwrap();
    assert!(ctx.contains_bean("stubFooDao"));
    ctx.close();
}
