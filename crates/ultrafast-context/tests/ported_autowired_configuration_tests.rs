//! Ported from `org.springframework.context.annotation.configuration.AutowiredConfigurationTests`.
//!
//! `@Bean` method parameters (`Color color, List<Color> colors`, `Optional<..>`) are `#[bean]`
//! parameters (`Arc<Color>`, `Vec<Arc<Color>>`, `Option<Arc<Color>>`); a configuration class with a
//! single constructor taking `Color` is a `#[configuration]` struct with an `Arc<Color>` field.
//! Spring's system property `recordBeanName` is an environment property source.
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, MapPropertySource, StandardEnvironment};
use ultrafast_macros::{component, configuration};

#[derive(Debug, PartialEq, Eq)]
pub enum Color {
    Red,
    Blue,
}

impl std::fmt::Display for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Color::Red => "RED",
            Color::Blue => "BLUE",
        })
    }
}

pub struct TestBean {
    pub name: String,
}

#[configuration]
pub struct ColorConfig;

#[configuration]
impl ColorConfig {
    #[bean]
    fn color(&self) -> Color {
        Color::Red
    }
}

#[configuration]
pub struct AutowiredMethodConfig;

#[configuration]
impl AutowiredMethodConfig {
    #[bean]
    fn test_bean(&self, color: Arc<Color>, colors: Vec<Arc<Color>>) -> TestBean {
        TestBean {
            name: format!("{color}-{}", colors[0]),
        }
    }
}

#[configuration]
pub struct OptionalAutowiredMethodConfig;

#[configuration]
impl OptionalAutowiredMethodConfig {
    #[bean]
    fn test_bean(&self, color: Option<Arc<Color>>, colors: Vec<Arc<Color>>) -> TestBean {
        match (color, colors.first()) {
            (None, None) => TestBean {
                name: String::new(),
            },
            (Some(c), Some(first)) => TestBean {
                name: format!("{c}-{first}"),
            },
            (c, first) => panic!("inconsistent injection: {c:?} / {first:?}"),
        }
    }
}

#[test]
fn autowired_configuration_tests__autowired_configuration_method_dependencies() {
    let ctx = ApplicationContext::builder()
        .register::<AutowiredMethodConfig>()
        .register::<ColorConfig>()
        .refresh()
        .unwrap();
    assert_eq!(*ctx.get_bean::<Color>().unwrap(), Color::Red);
    assert_eq!(ctx.get_bean::<TestBean>().unwrap().name, "RED-RED");
    ctx.close();
}

#[test]
fn autowired_configuration_tests__autowired_configuration_method_dependencies_with_optional_and_available()
 {
    let ctx = ApplicationContext::builder()
        .register::<OptionalAutowiredMethodConfig>()
        .register::<ColorConfig>()
        .refresh()
        .unwrap();
    assert_eq!(*ctx.get_bean::<Color>().unwrap(), Color::Red);
    assert_eq!(ctx.get_bean::<TestBean>().unwrap().name, "RED-RED");
    ctx.close();
}

#[test]
fn autowired_configuration_tests__autowired_configuration_method_dependencies_with_optional_and_not_available()
 {
    let ctx = ApplicationContext::builder()
        .register::<OptionalAutowiredMethodConfig>()
        .refresh()
        .unwrap();
    assert!(ctx.get_beans_of_type::<Color>().unwrap().is_empty());
    assert_eq!(ctx.get_bean::<TestBean>().unwrap().name, "");
    ctx.close();
}

/// Spring's `QualifiedAutowiredMethodConfig`: a `List<?>` bean holding a `TestBean` must not
/// satisfy the optional `Color` / `List<Color>` parameters.
#[configuration]
pub struct QualifiedAutowiredMethodConfig;

#[configuration]
impl QualifiedAutowiredMethodConfig {
    #[bean]
    #[qualifier("testBean")]
    fn test_bean(&self, color: Option<Arc<Color>>, colors: Vec<Arc<Color>>) -> TestBean {
        assert!(color.is_none() && colors.is_empty(), "Unexpected match");
        TestBean {
            name: String::new(),
        }
    }

    #[bean]
    fn some_list(&self) -> Vec<TestBean> {
        vec![TestBean {
            name: "shouldNotMatch".into(),
        }]
    }
}

#[test]
fn autowired_configuration_tests__autowired_configuration_method_dependencies_with_qualifier() {
    let ctx = ApplicationContext::builder()
        .register::<QualifiedAutowiredMethodConfig>()
        .refresh()
        .unwrap();
    assert!(ctx.get_beans_of_type::<Color>().unwrap().is_empty());
    assert_eq!(ctx.get_bean::<TestBean>().unwrap().name, "");
    ctx.close();
}

#[configuration("config1")]
pub struct AutowiredConstructorConfig {
    pub color: Arc<Color>,
}

#[test]
fn autowired_configuration_tests__autowired_single_constructor_supported() {
    let ctx = ApplicationContext::builder()
        .register::<AutowiredConstructorConfig>()
        .register::<ColorConfig>()
        .refresh()
        .unwrap();
    assert!(Arc::ptr_eq(
        &ctx.get_bean::<Color>().unwrap(),
        &ctx.get_bean::<AutowiredConstructorConfig>().unwrap().color
    ));
    ctx.close();
}

/// Spring's `MultipleConstructorConfig`: the `@Autowired` constructor (taking `Color`) wins over
/// the `String` one, so the injected colour is RED, not BLUE.
#[configuration("config1")]
pub struct MultipleConstructorConfig {
    pub color: Arc<Color>,
}

#[test]
fn autowired_configuration_tests__autowired_annotated_constructor_supported() {
    let ctx = ApplicationContext::builder()
        .register::<MultipleConstructorConfig>()
        .register::<ColorConfig>()
        .refresh()
        .unwrap();
    let config = ctx.get_bean::<MultipleConstructorConfig>().unwrap();
    assert!(Arc::ptr_eq(
        &ctx.get_bean::<Color>().unwrap(),
        &config.color
    ));
    assert_ne!(*config.color, Color::Blue);
    ctx.close();
}

/// Spring's `record RecordBean(@Value("${recordBeanName}") String name)`.
#[component]
pub struct RecordBean {
    #[value("${recordBeanName}")]
    pub name: String,
}

#[test]
fn autowired_configuration_tests__value_injection_with_record() {
    let env = StandardEnvironment::empty();
    env.property_sources().add_first(
        MapPropertySource::new("systemProperties").with_property("recordBeanName", "enigma"),
    );
    let ctx = ApplicationContext::builder()
        .environment(env)
        .register::<RecordBean>()
        .refresh()
        .unwrap();
    assert_eq!(ctx.get_bean::<RecordBean>().unwrap().name, "enigma");
    ctx.close();
}
