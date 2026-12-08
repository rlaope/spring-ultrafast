//! Ported from `org.springframework.context.annotation.ComponentScanAnnotationIntegrationTests`
//! (the cases expressible with module-based scanning).
//!
//! `ctx.scan("example.scannable")` is `builder().scan("<crate>::scannable")`;
//! `@Configuration @ComponentScan("example.scannable")` registered with the context is a
//! configuration whose module is scanned, i.e. an `#[application]` type: `builder()
//! .application::<App>()` scans the module tree the type is declared in (Spring:
//! `@ComponentScan` without base packages scans the package of the annotated class).
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, BeanDefinition};

pub mod scannable {
    use ultrafast_macros::{component, service};

    /// The `@ComponentScan`-annotated configuration living in the scanned package (Spring:
    /// `ComponentScanAnnotatedConfigWithImplicitBasePackage` scanning its own package).
    #[ultrafast_macros::application(skip_graph_check)]
    pub struct ComponentScanAnnotatedConfig;

    #[service]
    pub struct FooServiceImpl;

    #[component]
    pub struct ScannedComponent;

    pub struct TestBean;

    #[ultrafast_macros::configuration("componentScanAnnotatedConfig")]
    pub struct ComponentScanAnnotatedConfigBeans;

    #[ultrafast_macros::configuration]
    impl ComponentScanAnnotatedConfigBeans {
        #[bean]
        fn test_bean(&self) -> TestBean {
            TestBean
        }
    }

    pub mod sub {
        use ultrafast_macros::component;

        /// A component in a sub-package is found by the base-package scan.
        #[component]
        pub struct NestedComponent;
    }
}

pub mod other {
    use ultrafast_macros::component;

    /// Outside the scanned package: never registered by the scan.
    #[component]
    pub struct OutsideComponent;
}

fn scannable() -> &'static str {
    concat!(module_path!(), "::scannable")
}

fn assert_context_contains_bean(ctx: &ApplicationContext, name: &str) {
    assert!(ctx.contains_bean(name), "{name} not found in context");
}

fn assert_context_does_not_contain_bean(ctx: &ApplicationContext, name: &str) {
    assert!(!ctx.contains_bean(name), "{name} unexpectedly found");
}

#[test]
fn component_scan_annotation_integration_tests__control_scan() {
    let ctx = ApplicationContext::builder()
        .scan(scannable())
        .refresh()
        .unwrap();
    assert_context_contains_bean(&ctx, "fooServiceImpl");
    assert_context_does_not_contain_bean(&ctx, "outsideComponent");
    ctx.close();
}

#[test]
fn component_scan_annotation_integration_tests__control_scan_with_explicit_registration() {
    let ctx = ApplicationContext::builder()
        .register_definition(
            BeanDefinition::builder::<scannable::FooServiceImpl>("myFooService")
                .supplier(|| Arc::new(scannable::FooServiceImpl))
                .build(),
        )
        .scan(scannable())
        .refresh()
        .unwrap();
    assert_context_contains_bean(&ctx, "myFooService");
    assert_context_contains_bean(&ctx, "fooServiceImpl");
    ctx.close();
}

#[test]
fn component_scan_annotation_integration_tests__via_context_registration() {
    let ctx = ApplicationContext::builder()
        .application::<scannable::ComponentScanAnnotatedConfig>()
        .refresh()
        .unwrap();
    ctx.get_bean::<scannable::ComponentScanAnnotatedConfigBeans>()
        .unwrap();
    ctx.get_bean::<scannable::TestBean>().unwrap();
    assert!(
        ctx.contains_bean_definition("componentScanAnnotatedConfig"),
        "config class bean not found"
    );
    assert!(
        ctx.contains_bean("fooServiceImpl"),
        "@ComponentScan annotated configuration did not trigger component scanning as expected"
    );
    ctx.close();
}

#[test]
fn component_scan_annotation_integration_tests__via_context_registration__from_package_of_config_class()
 {
    let ctx = ApplicationContext::builder()
        .application::<scannable::ComponentScanAnnotatedConfig>()
        .refresh()
        .unwrap();
    assert_context_contains_bean(&ctx, "scannedComponent");
    // Sub-packages are scanned too; other packages are not.
    assert_context_contains_bean(&ctx, "nestedComponent");
    assert_context_does_not_contain_bean(&ctx, "outsideComponent");
    ctx.close();
}

#[test]
fn component_scan_annotation_integration_tests__with_base_packages_and_value_alias() {
    // `value`, `basePackages` and `basePackageClasses` naming the same package: one scan.
    let ctx = ApplicationContext::builder()
        .scan(scannable())
        .scan(scannable())
        .refresh()
        .unwrap();
    assert_context_contains_bean(&ctx, "fooServiceImpl");
    ctx.close();
}
