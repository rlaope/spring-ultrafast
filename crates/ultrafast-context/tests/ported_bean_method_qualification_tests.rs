//! Ported from `org.springframework.context.annotation.configuration.BeanMethodQualificationTests`.
//!
//! `@Qualifier("interesting")` / the `@Boring` qualifier annotation on a `@Bean` method are
//! `#[qualifier("..")]` on the `#[bean]` method; at injection points they are
//! `#[qualifier("..")]` on the field or parameter. A `@Lazy` injection point is an
//! `ObjectProvider<T>` (resolved on first use, not a creation-time dependency).
//! `BeanFactoryAnnotationUtils.qualifiedBeanOfType(bf, T, "q")` is `bf.inject::<T>(Some("q"), None)`
//! and `isQualifierMatch` reads the definition's qualifiers.
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_context::{ApplicationContext, ObjectProvider};
use ultrafast_macros::{component, configuration};

pub struct TestBean {
    pub name: String,
    pub spouse: Option<Arc<TestBean>>,
    pub lazy_spouse: Option<ObjectProvider<TestBean>>,
}

impl TestBean {
    fn new(name: &str) -> TestBean {
        TestBean {
            name: name.to_string(),
            spouse: None,
            lazy_spouse: None,
        }
    }
}

pub struct NestedTestBean;

/// Spring's `StandardPojo` (`@Component @Lazy`).
#[component]
#[lazy]
pub struct StandardPojo {
    #[qualifier("interesting")]
    pub test_bean: Arc<TestBean>,
    #[qualifier("Boring")]
    pub test_bean2: Arc<TestBean>,
}

#[configuration]
pub struct StandardConfig;

#[configuration]
impl StandardConfig {
    #[bean]
    #[qualifier("interesting")]
    #[lazy]
    fn test_bean1() -> TestBean {
        TestBean::new("interesting")
    }

    #[bean]
    #[qualifier("Boring")]
    fn test_bean2(&self, #[qualifier("testBean1")] lazy: ObjectProvider<TestBean>) -> TestBean {
        TestBean {
            lazy_spouse: Some(lazy),
            ..TestBean::new("boring")
        }
    }
}

#[configuration]
pub struct ScopedConfig;

#[configuration]
impl ScopedConfig {
    #[bean]
    #[qualifier("interesting")]
    #[scope("prototype")]
    fn test_bean1() -> TestBean {
        TestBean::new("interesting")
    }

    #[bean]
    #[qualifier("Boring")]
    #[scope("prototype")]
    fn test_bean2(&self, #[qualifier("testBean1")] spouse: Arc<TestBean>) -> TestBean {
        TestBean {
            spouse: Some(spouse),
            ..TestBean::new("boring")
        }
    }
}

fn check_standard_pojo(ctx: &ApplicationContext) {
    let pojo = ctx.get_bean::<StandardPojo>().unwrap();
    assert_eq!(pojo.test_bean.name, "interesting");
    assert_eq!(pojo.test_bean2.name, "boring");
}

#[test]
fn bean_method_qualification_tests__standard() {
    let ctx = ApplicationContext::builder()
        .register::<StandardConfig>()
        .register::<StandardPojo>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("testBean1"));
    check_standard_pojo(&ctx);
    ctx.close();
}

#[test]
fn bean_method_qualification_tests__scoped() {
    let ctx = ApplicationContext::builder()
        .register::<ScopedConfig>()
        .register::<StandardPojo>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("testBean1"));
    check_standard_pojo(&ctx);
    let pojo = ctx.get_bean::<StandardPojo>().unwrap();
    assert_eq!(pojo.test_bean2.spouse.as_ref().unwrap().name, "interesting");
    ctx.close();
}

// ---------------------------------------------------------------- fallback

#[configuration]
pub struct EffectivePrimaryConfig;

#[configuration]
impl EffectivePrimaryConfig {
    #[bean]
    fn effective_primary() -> TestBean {
        TestBean::new("effective-primary")
    }

    #[bean]
    #[fallback]
    fn fallback1() -> TestBean {
        TestBean::new("fallback1")
    }

    #[bean]
    #[fallback]
    fn fallback2() -> TestBean {
        TestBean::new("fallback2")
    }
}

#[test]
fn bean_method_qualification_tests__effective_primary() {
    let ctx = ApplicationContext::builder()
        .register::<EffectivePrimaryConfig>()
        .refresh()
        .unwrap();
    assert_eq!(
        ctx.get_bean::<TestBean>().unwrap().name,
        "effective-primary"
    );
    ctx.close();
}

// ---------------------------------------------------------------- custom qualifier annotations

/// Spring's `CustomConfig`: `@InterestingBean` = `@Bean(defaultCandidate=false) @Lazy
/// @Qualifier("interesting")`; `testBean2` is `@Bean(defaultCandidate=false) @Qualifier("boring")
/// @Lazy`.
#[configuration]
pub struct CustomConfig;

#[configuration]
impl CustomConfig {
    #[bean(default_candidate = false)]
    #[lazy]
    #[qualifier("interesting")]
    fn test_bean1() -> TestBean {
        TestBean::new("interesting")
    }

    #[bean(default_candidate = false)]
    #[qualifier("boring")]
    #[lazy]
    fn test_bean2(&self, #[qualifier("testBean1")] lazy: ObjectProvider<TestBean>) -> TestBean {
        TestBean {
            lazy_spouse: Some(lazy),
            ..TestBean::new("boring")
        }
    }
}

/// Spring's `CustomPojo` (`@InterestingPojo` = `@Component @Lazy`): `Optional<TestBean>
/// plainBean` plus an `@InterestingNeed` (`@Autowired @Qualifier("interesting")`) field.
#[component]
#[lazy]
pub struct CustomPojo {
    pub plain_bean: Option<Arc<TestBean>>,
    #[qualifier("interesting")]
    pub test_bean: Arc<TestBean>,
}

fn is_qualifier_match(ctx: &ApplicationContext, bean: &str, q: &str) -> bool {
    ctx.bean_factory()
        .get_bean_definition(bean)
        .unwrap()
        .qualifiers
        .iter()
        .any(|x| x == q)
}

#[test]
fn bean_method_qualification_tests__custom_with_lazy_resolution() {
    let ctx = ApplicationContext::builder()
        .register::<CustomConfig>()
        .register::<CustomPojo>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("testBean1"));
    assert!(!ctx.bean_factory().contains_singleton("testBean2"));
    assert!(is_qualifier_match(&ctx, "testBean2", "boring"));
    let pojo = ctx.get_bean::<CustomPojo>().unwrap();
    assert!(pojo.plain_bean.is_none());
    assert_eq!(pojo.test_bean.name, "interesting");
    let test_bean2 = ctx
        .bean_factory()
        .inject::<TestBean>(Some("boring"), None)
        .unwrap();
    assert_eq!(test_bean2.name, "boring");
    ctx.close();
}

#[test]
fn bean_method_qualification_tests__custom_with_early_resolution() {
    let ctx = ApplicationContext::builder()
        .register::<CustomConfig>()
        .register::<CustomPojo>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("testBean1"));
    assert!(!ctx.bean_factory().contains_singleton("testBean2"));
    ctx.get_bean_instance("testBean2").unwrap();
    assert!(is_qualifier_match(&ctx, "testBean2", "boring"));
    let pojo = ctx.get_bean::<CustomPojo>().unwrap();
    assert_eq!(pojo.test_bean.name, "interesting");
    ctx.close();
}

/// Spring's `CustomConfigWithAttributeOverride`: `@InterestingBeanWithName(name="testBeanX")`.
#[configuration]
pub struct CustomConfigWithAttributeOverride;

#[configuration]
impl CustomConfigWithAttributeOverride {
    #[bean(name = "testBeanX", default_candidate = false)]
    #[lazy]
    #[qualifier("interesting")]
    fn test_bean1() -> TestBean {
        TestBean::new("interesting")
    }

    #[bean(default_candidate = false)]
    #[qualifier("boring")]
    fn test_bean2(&self, #[qualifier("testBeanX")] lazy: ObjectProvider<TestBean>) -> TestBean {
        TestBean {
            lazy_spouse: Some(lazy),
            ..TestBean::new("boring")
        }
    }
}

/// `CustomPojo` with its `@InterestingNeedWithRequiredOverride(required=false) NestedTestBean`.
#[component]
#[lazy]
pub struct CustomPojoWithNested {
    pub plain_bean: Option<Arc<TestBean>>,
    #[qualifier("interesting")]
    pub test_bean: Arc<TestBean>,
    #[qualifier("interesting")]
    pub nested_test_bean: Option<Arc<NestedTestBean>>,
}

#[test]
fn bean_method_qualification_tests__custom_with_attribute_override() {
    let ctx = ApplicationContext::builder()
        .register::<CustomConfigWithAttributeOverride>()
        .register::<CustomPojoWithNested>()
        .refresh()
        .unwrap();
    assert!(!ctx.bean_factory().contains_singleton("testBeanX"));
    let pojo = ctx.get_bean::<CustomPojoWithNested>().unwrap();
    assert!(pojo.plain_bean.is_none());
    assert_eq!(pojo.test_bean.name, "interesting");
    assert!(pojo.nested_test_bean.is_none());
    ctx.close();
}

/// Spring's `CustomPojoWithConstructor` / `CustomPojoWithMethod`: the same two injection points
/// as constructor / `@Autowired` method parameters (here `#[bean]` method parameters).
pub struct CustomPojoWithParameters {
    pub plain_bean: Option<Arc<TestBean>>,
    pub test_bean: Arc<TestBean>,
}

#[configuration]
pub struct CustomPojoWithParametersConfig;

#[configuration]
impl CustomPojoWithParametersConfig {
    #[bean]
    #[lazy]
    fn custom_pojo(
        plain_bean: Option<Arc<TestBean>>,
        #[qualifier("interesting")] test_bean: Arc<TestBean>,
    ) -> CustomPojoWithParameters {
        CustomPojoWithParameters {
            plain_bean,
            test_bean,
        }
    }
}

fn custom_with_parameters() {
    let ctx = ApplicationContext::builder()
        .register::<CustomConfig>()
        .register::<CustomPojoWithParametersConfig>()
        .refresh()
        .unwrap();
    let pojo = ctx.get_bean::<CustomPojoWithParameters>().unwrap();
    assert!(pojo.plain_bean.is_none());
    assert_eq!(pojo.test_bean.name, "interesting");
    ctx.close();
}

#[test]
fn bean_method_qualification_tests__custom_with_constructor() {
    custom_with_parameters();
}

#[test]
fn bean_method_qualification_tests__custom_with_method() {
    custom_with_parameters();
}
