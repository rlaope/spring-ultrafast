//! Ported from `org.springframework.context.annotation.AnnotationBeanNameGeneratorTests`.
//!
//! The bean name a stereotype attribute generates: an explicit `#[component("walden")]` /
//! `#[service("henry")]` / `#[controller("x")]` name, else Spring's default
//! (`Introspector.decapitalize` of the simple type name). Java nested-class default names carry
//! the outer class (`annotationBeanNameGeneratorTests.AnonymousComponent`); Rust types have no
//! outer class, so the default here is the decapitalized struct name.
#![allow(non_snake_case)]

use ultrafast_context::{ApplicationContext, Component};
use ultrafast_macros::{component, controller, service};

#[component("walden")]
pub struct ComponentWithName;

#[component("myJakartaNamedComponent")]
pub struct JakartaNamedComponent;

#[component]
pub struct AnonymousComponent;

#[service("henry")]
pub struct ComponentFromStringMeta;

#[component]
pub struct ComponentFromNonStringMeta;

/// Spring's `@TestRestController` (a composed `@Controller`) without a name.
#[controller]
pub struct ComposedControllerAnnotationWithoutName;

#[controller("restController")]
pub struct ComposedControllerAnnotationWithStringValue;

/// Spring's `URLService`-style names keep their case (`Introspector.decapitalize`).
#[component]
pub struct URLComponent;

fn generated_name<C: Component>() -> String {
    let defs = C::definitions();
    let name = defs[0].name.clone();
    assert!(!name.trim().is_empty());
    // The name is also what the context registers.
    let ctx = ApplicationContext::builder()
        .register::<C>()
        .refresh()
        .unwrap();
    assert!(ctx.contains_bean_definition(&name), "{name}");
    ctx.close();
    name
}

#[test]
fn annotation_bean_name_generator_tests__build_default_bean_name() {
    assert_eq!(
        generated_name::<ComponentFromNonStringMeta>(),
        "componentFromNonStringMeta"
    );
    assert_eq!(generated_name::<URLComponent>(), "URLComponent");
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_with_named_component() {
    assert_eq!(generated_name::<ComponentWithName>(), "walden");
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_with_jakarta_named_component() {
    assert_eq!(
        generated_name::<JakartaNamedComponent>(),
        "myJakartaNamedComponent"
    );
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_with_anonymous_component_yields_generated_bean_name()
 {
    assert_eq!(generated_name::<AnonymousComponent>(), "anonymousComponent");
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_from_meta_component_with_string_value()
{
    assert_eq!(generated_name::<ComponentFromStringMeta>(), "henry");
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_from_meta_component_with_non_string_value()
 {
    assert_eq!(
        generated_name::<ComponentFromNonStringMeta>(),
        "componentFromNonStringMeta"
    );
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_from_composed_controller_annotation_without_name()
 {
    assert_eq!(
        generated_name::<ComposedControllerAnnotationWithoutName>(),
        "composedControllerAnnotationWithoutName"
    );
}

#[test]
fn annotation_bean_name_generator_tests__generate_bean_name_from_composed_controller_annotation_with_string_value()
 {
    assert_eq!(
        generated_name::<ComposedControllerAnnotationWithStringValue>(),
        "restController"
    );
}
