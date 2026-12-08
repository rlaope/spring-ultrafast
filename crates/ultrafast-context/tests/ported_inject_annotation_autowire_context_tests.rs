//! Ported from `org.springframework.beans.factory.support.InjectAnnotationAutowireContextTests`.
//!
//! Same scenarios as `QualifierAnnotationAutowireContextTests` but with JSR-330 `@Inject` /
//! `@Named`: in ultrafast every injection point is the macro-generated equivalent of `@Inject`,
//! and `@Named("x")` on an injection point is `#[qualifier("x")]`.
//!
//! Spring's custom qualifier annotations (`@TestQualifier`, `@Qualifier("juergen")`) are string
//! qualifiers here: a definition carries `qualifier("TestQualifier")` (Spring:
//! `addQualifier(new AutowireCandidateQualifier(TestQualifier.class))`, or the annotation on the
//! bean class / `@Bean` method) and the injection point says `#[qualifier("TestQualifier")]`.
//! Field, setter-parameter and constructor-argument injection points become a struct field, a
//! `#[bean]` method parameter and a struct field built by an explicit factory.
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, BeanDefinition, BeansError, ContextError};
use ultrafast_macros::{component, configuration};

const JUERGEN: &str = "juergen";
const MARK: &str = "mark";
const PERSON1: &str = "person1";
const PERSON2: &str = "person2";

pub struct Person {
    name: String,
}

fn person(bean: &str, name: &str, qualifier: Option<&str>) -> BeanDefinition {
    let n = name.to_string();
    let b = BeanDefinition::builder::<Person>(bean)
        .supplier(move || Arc::new(Person { name: n.clone() }));
    match qualifier {
        Some(q) => b.qualifier(q).build(),
        None => b.build(),
    }
}

/// Spring's `QualifiedFieldTestBean`: `@Autowired @TestQualifier private Person person`.
#[component("autowired")]
pub struct QualifiedFieldTestBean {
    #[qualifier("TestQualifier")]
    pub person: Arc<Person>,
}

/// Spring's `QualifiedMethodParameterTestBean`: `@Autowired setPerson(@TestQualifier Person)`.
pub struct QualifiedMethodParameterTestBean {
    pub person: Arc<Person>,
}

#[configuration]
pub struct MethodParameterConfig;

#[configuration]
impl MethodParameterConfig {
    #[bean("autowired")]
    fn set_person(
        #[qualifier("TestQualifier")] person: Arc<Person>,
    ) -> QualifiedMethodParameterTestBean {
        QualifiedMethodParameterTestBean { person }
    }
}

/// Spring's `QualifiedConstructorArgumentTestBean(@TestQualifier Person person)`.
pub struct QualifiedConstructorArgumentTestBean {
    pub person: Arc<Person>,
}

fn constructor_bean(qualifier: &'static str) -> BeanDefinition {
    BeanDefinition::builder::<QualifiedConstructorArgumentTestBean>("autowired")
        .factory(move |bf| {
            Ok(Arc::new(QualifiedConstructorArgumentTestBean {
                person: bf.inject::<Person>(Some(qualifier), Some("person"))?,
            }))
        })
        .dependency(
            ultrafast_context::beans::Dependency::of::<Person>(
                ultrafast_context::beans::DependencyKind::Required,
            )
            .qualifier(qualifier)
            .named("person"),
        )
        .build()
}

#[derive(Clone, Copy)]
enum Point {
    Field,
    MethodParameter,
    ConstructorArgument,
}

fn refresh(point: Point, persons: Vec<BeanDefinition>) -> Result<ApplicationContext, ContextError> {
    let mut b = ApplicationContext::builder();
    for p in persons {
        b = b.register_definition(p);
    }
    b = match point {
        Point::Field => b.register::<QualifiedFieldTestBean>(),
        Point::MethodParameter => b.register::<MethodParameterConfig>(),
        Point::ConstructorArgument => b.register_definition(constructor_bean("TestQualifier")),
    };
    b.refresh()
}

fn person_name(ctx: &ApplicationContext, point: Point) -> String {
    match point {
        Point::Field => ctx
            .get_bean_named::<QualifiedFieldTestBean>("autowired")
            .unwrap()
            .person
            .name
            .clone(),
        Point::MethodParameter => ctx
            .get_bean_named::<QualifiedMethodParameterTestBean>("autowired")
            .unwrap()
            .person
            .name
            .clone(),
        Point::ConstructorArgument => ctx
            .get_bean_named::<QualifiedConstructorArgumentTestBean>("autowired")
            .unwrap()
            .person
            .name
            .clone(),
    }
}

/// `BeanCreationException` (or its subclass `UnsatisfiedDependencyException`) for bean
/// `autowired` whose root cause is a `NoSuchBeanDefinitionException`.
fn assert_unsatisfied(r: Result<ApplicationContext, ContextError>) {
    let err = r.expect_err("refresh must fail");
    let beans = err.as_beans().expect("bean error");
    assert!(
        matches!(beans, BeansError::BeanCreation { name, .. } if name == "autowired"),
        "{err}"
    );
    assert!(beans.is_no_such_bean_definition(), "{err}");
}

fn single_non_qualified(point: Point) {
    assert_unsatisfied(refresh(point, vec![person(PERSON1, JUERGEN, None)]));
}

fn single_qualified(point: Point) {
    let ctx = refresh(point, vec![person(PERSON1, JUERGEN, Some("TestQualifier"))]).unwrap();
    assert_eq!(person_name(&ctx, point), JUERGEN);
    ctx.close();
}

fn multiple_non_qualified(point: Point) {
    assert_unsatisfied(refresh(
        point,
        vec![person(PERSON1, JUERGEN, None), person(PERSON2, MARK, None)],
    ));
}

fn resolves_qualified(point: Point) {
    let ctx = refresh(
        point,
        vec![
            person(PERSON1, JUERGEN, Some("TestQualifier")),
            person(PERSON2, MARK, None),
        ],
    )
    .unwrap();
    assert_eq!(person_name(&ctx, point), JUERGEN);
    ctx.close();
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_field_with_single_non_qualified_candidate() {
    single_non_qualified(Point::Field);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_with_single_non_qualified_candidate()
 {
    single_non_qualified(Point::MethodParameter);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_with_single_non_qualified_candidate()
 {
    single_non_qualified(Point::ConstructorArgument);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_field_with_single_qualified_candidate() {
    single_qualified(Point::Field);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_with_single_qualified_candidate()
 {
    single_qualified(Point::MethodParameter);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_with_single_qualified_candidate()
 {
    single_qualified(Point::ConstructorArgument);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_field_with_multiple_non_qualified_candidates()
 {
    multiple_non_qualified(Point::Field);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_with_multiple_non_qualified_candidates()
 {
    multiple_non_qualified(Point::MethodParameter);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_with_multiple_non_qualified_candidates()
 {
    multiple_non_qualified(Point::ConstructorArgument);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_field_resolves_qualified_candidate() {
    resolves_qualified(Point::Field);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_resolves_qualified_candidate()
 {
    resolves_qualified(Point::MethodParameter);
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_resolves_qualified_candidate()
 {
    resolves_qualified(Point::ConstructorArgument);
}

/// `QualifiedPerson` (the class is annotated `@TestQualifier`): the qualifier sits on the
/// `#[bean]` method that produces it.
#[configuration]
pub struct StaticallyQualifiedPersons;

#[configuration]
impl StaticallyQualifiedPersons {
    #[bean("person1")]
    #[qualifier("TestQualifier")]
    fn qualified_person() -> Person {
        Person {
            name: JUERGEN.into(),
        }
    }

    #[bean("person2")]
    fn person() -> Person {
        Person { name: MARK.into() }
    }
}

#[configuration]
pub struct StaticallyQualifiedPerson;

#[configuration]
impl StaticallyQualifiedPerson {
    #[bean("person1")]
    #[qualifier("TestQualifier")]
    fn qualified_person() -> Person {
        Person {
            name: JUERGEN.into(),
        }
    }
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_with_statically_qualified_candidate()
 {
    let ctx = ApplicationContext::builder()
        .register::<StaticallyQualifiedPerson>()
        .register::<MethodParameterConfig>()
        .refresh()
        .unwrap();
    assert_eq!(person_name(&ctx, Point::MethodParameter), JUERGEN);
    ctx.close();
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_method_parameter_with_statically_qualified_candidate_among_others()
 {
    let ctx = ApplicationContext::builder()
        .register::<StaticallyQualifiedPersons>()
        .register::<MethodParameterConfig>()
        .refresh()
        .unwrap();
    assert_eq!(person_name(&ctx, Point::MethodParameter), JUERGEN);
    ctx.close();
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_does_not_resolve_with_base_qualifier_and_non_default_value_and_multiple_matching_candidates()
 {
    // `@Named("juergen")` on the constructor argument; both candidates carry that qualifier.
    let err = ApplicationContext::builder()
        .register_definition(person("juergen1", "the real juergen", Some(JUERGEN)))
        .register_definition(person("juergen2", "juergen imposter", Some(JUERGEN)))
        .register_definition(constructor_bean(JUERGEN))
        .refresh()
        .expect_err("ambiguous @Named candidates");
    let beans = err.as_beans().expect("bean error");
    assert!(
        matches!(beans, BeansError::BeanCreation { name, .. } if name == "autowired"),
        "{err}"
    );
    assert!(
        matches!(
            beans.root_cause(),
            BeansError::NoUniqueBeanDefinition { .. }
        ),
        "{err}"
    );
}

// ---------------------------------------------------------------- jakarta @Named

pub trait Animal: Send + Sync {
    fn name(&self) -> &'static str;
}

#[component("Cat", provides(dyn Animal))]
pub struct JakartaCat;

impl Animal for JakartaCat {
    fn name(&self) -> &'static str {
        "Jakarta Tiger"
    }
}

#[component("Dog", provides(dyn Animal))]
pub struct JakartaDog;

impl Animal for JakartaDog {
    fn name(&self) -> &'static str {
        "Jakarta Fido"
    }
}

#[component]
pub struct JakartaNamedConstructorArgumentTestBean {
    #[qualifier("Cat")]
    pub animal1: Arc<dyn Animal>,
    #[qualifier("Dog")]
    pub animal2: Arc<dyn Animal>,
}

#[test]
fn inject_annotation_autowire_context_tests__autowired_constructor_argument_resolves_jakarta_named_candidate()
 {
    let ctx = ApplicationContext::builder()
        .register::<JakartaNamedConstructorArgumentTestBean>()
        .register::<JakartaCat>()
        .register::<JakartaDog>()
        .refresh()
        .unwrap();
    let bean = ctx
        .get_bean::<JakartaNamedConstructorArgumentTestBean>()
        .unwrap();
    assert_eq!(bean.animal1.name(), "Jakarta Tiger");
    assert_eq!(bean.animal2.name(), "Jakarta Fido");
    ctx.close();
}
