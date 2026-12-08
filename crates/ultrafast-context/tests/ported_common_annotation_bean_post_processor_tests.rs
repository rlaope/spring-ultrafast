//! Ported from `org.springframework.context.annotation.CommonAnnotationBeanPostProcessorTests`
//! (the `@PostConstruct` / `@PreDestroy` and by-name injection cases).
//!
//! `@PostConstruct` / `@PreDestroy` are `#[post_construct]` / `#[pre_destroy]`; Spring's
//! `@Resource TestBean testBean` (by-name lookup) is a field `#[qualifier("testBean")]` (a
//! qualifier matches bean names too). `bf.destroySingletons()` is `ctx.close()`.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_context::beans::Instance;
use ultrafast_context::core::BoxError;
use ultrafast_context::{
    ApplicationContext, BeanDefinition, BeanPostProcessor, BeansError, Component,
};
use ultrafast_macros::component;

#[component("annotatedBean")]
pub struct AnnotatedInitDestroyBean {
    #[default]
    pub init_called: AtomicBool,
    #[default]
    pub destroy_called: AtomicBool,
}

#[component]
impl AnnotatedInitDestroyBean {
    #[post_construct]
    fn init(&self) -> Result<(), BoxError> {
        if self.init_called.swap(true, Ordering::SeqCst) {
            return Err("IllegalStateException: Already called".into());
        }
        Ok(())
    }

    #[pre_destroy]
    fn destroy(&self) -> Result<(), BoxError> {
        if self.destroy_called.swap(true, Ordering::SeqCst) {
            return Err("IllegalStateException: Already called".into());
        }
        Ok(())
    }
}

/// Spring's `InitDestroyBeanPostProcessor`: checks that init runs between before- and
/// after-initialization.
struct InitDestroyBeanPostProcessor {
    before: AtomicBool,
    after: AtomicBool,
}

impl BeanPostProcessor for InitDestroyBeanPostProcessor {
    fn post_process_before_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if let Some(b) = ultrafast_context::beans::downcast::<AnnotatedInitDestroyBean>(&bean) {
            assert!(!b.init_called.load(Ordering::SeqCst));
            self.before.store(true, Ordering::SeqCst);
        }
        Ok(bean)
    }

    fn post_process_after_initialization(
        &self,
        bean: Instance,
        _name: &str,
        _def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if let Some(b) = ultrafast_context::beans::downcast::<AnnotatedInitDestroyBean>(&bean) {
            assert!(b.init_called.load(Ordering::SeqCst));
            self.after.store(true, Ordering::SeqCst);
        }
        Ok(bean)
    }
}

fn init_destroy(ctx: ApplicationContext) {
    let bean = ctx
        .get_bean_named::<AnnotatedInitDestroyBean>("annotatedBean")
        .unwrap();
    assert!(bean.init_called.load(Ordering::SeqCst));
    assert!(!bean.destroy_called.load(Ordering::SeqCst));
    ctx.close();
    assert!(bean.destroy_called.load(Ordering::SeqCst));
}

#[test]
fn common_annotation_bean_post_processor_tests__post_construct_and_pre_destroy() {
    init_destroy(
        ApplicationContext::builder()
            .register::<AnnotatedInitDestroyBean>()
            .refresh()
            .unwrap(),
    );
}

fn with_checking_post_processor() {
    let bpp = Arc::new(InitDestroyBeanPostProcessor {
        before: AtomicBool::new(false),
        after: AtomicBool::new(false),
    });
    init_destroy(
        ApplicationContext::builder()
            .bean_post_processor(bpp.clone())
            .register::<AnnotatedInitDestroyBean>()
            .refresh()
            .unwrap(),
    );
    assert!(bpp.before.load(Ordering::SeqCst));
    assert!(bpp.after.load(Ordering::SeqCst));
}

#[test]
fn common_annotation_bean_post_processor_tests__post_construct_and_pre_destroy_with_post_processor()
{
    with_checking_post_processor();
}

#[test]
fn common_annotation_bean_post_processor_tests__post_construct_and_pre_destroy_with_application_context_and_post_processor()
 {
    with_checking_post_processor();
}

#[test]
fn common_annotation_bean_post_processor_tests__post_construct_and_pre_destroy_with_manual_configuration()
 {
    // The init/destroy annotation types are fixed (`#[post_construct]` / `#[pre_destroy]`); the
    // bean definition the macro generates carries the callbacks.
    let defs = <AnnotatedInitDestroyBean as Component>::definitions();
    assert_eq!(defs[0].init.len(), 1);
    assert_eq!(defs[0].destroy.len(), 1);
    init_destroy(
        ApplicationContext::builder()
            .register::<AnnotatedInitDestroyBean>()
            .refresh()
            .unwrap(),
    );
}

// ---------------------------------------------------------------- @Resource (by name)

pub struct TestBean;

/// Spring's `ResourceInjectionBean`: `@Resource testBean` and `@Resource(name = "testBean2")`,
/// three init and three destroy callbacks.
#[component("annotatedBean")]
pub struct ResourceInjectionBean {
    #[qualifier("testBean")]
    pub test_bean: Arc<TestBean>,
    #[qualifier("testBean2")]
    pub test_bean2: Arc<TestBean>,
    #[default]
    pub init_called: AtomicBool,
    #[default]
    pub init2_called: AtomicBool,
    #[default]
    pub init3_called: AtomicBool,
    #[default]
    pub destroy_called: AtomicBool,
    #[default]
    pub destroy2_called: AtomicBool,
    #[default]
    pub destroy3_called: AtomicBool,
}

#[component]
impl ResourceInjectionBean {
    #[post_construct]
    fn init(&self) {
        self.init_called.store(true, Ordering::SeqCst);
    }

    #[post_construct]
    fn init2(&self) {
        self.init2_called.store(true, Ordering::SeqCst);
    }

    #[post_construct]
    fn init3(&self) {
        self.init3_called.store(true, Ordering::SeqCst);
    }

    #[pre_destroy]
    fn destroy(&self) {
        self.destroy_called.store(true, Ordering::SeqCst);
    }

    #[pre_destroy]
    fn destroy2(&self) {
        self.destroy2_called.store(true, Ordering::SeqCst);
    }

    #[pre_destroy]
    fn destroy3(&self) {
        self.destroy3_called.store(true, Ordering::SeqCst);
    }
}

#[test]
fn common_annotation_bean_post_processor_tests__resource_injection() {
    let tb = Arc::new(TestBean);
    let tb2 = Arc::new(TestBean);
    let ctx = ApplicationContext::builder()
        .register::<ResourceInjectionBean>()
        .register_singleton("testBean", tb.clone())
        .register_singleton("testBean2", tb2.clone())
        .refresh()
        .unwrap();
    let bean = ctx
        .get_bean_named::<ResourceInjectionBean>("annotatedBean")
        .unwrap();
    assert!(bean.init_called.load(Ordering::SeqCst));
    assert!(bean.init2_called.load(Ordering::SeqCst));
    assert!(bean.init3_called.load(Ordering::SeqCst));
    assert!(Arc::ptr_eq(&bean.test_bean, &tb));
    assert!(Arc::ptr_eq(&bean.test_bean2, &tb2));
    ctx.close();
    assert!(bean.destroy_called.load(Ordering::SeqCst));
    assert!(bean.destroy2_called.load(Ordering::SeqCst));
    assert!(bean.destroy3_called.load(Ordering::SeqCst));
}
