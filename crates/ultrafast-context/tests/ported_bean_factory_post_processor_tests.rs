//! Ported from `org.springframework.context.support.BeanFactoryPostProcessorTests`.
//!
//! `addBeanFactoryPostProcessor(p)` is `builder().bean_factory_post_processor(p)`; a post processor
//! defined as a bean exposes itself as `dyn BeanFactoryPostProcessor`. Spring's
//! `BeanDefinitionRegistryPostProcessor#postProcessBeanDefinitionRegistry` is the same
//! `post_process_bean_factory` hook (ultrafast's bean factory is the registry); processors
//! registered by a programmatic processor are picked up as bean-defined processors.
#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, BeanFactoryPostProcessor,
    BeansError, ContextRefreshedEvent, DefaultListableBeanFactory, MapPropertySource, Order,
    StandardEnvironment,
};
use ultrafast_macros::component;

pub struct TestBean;

#[component(provides(dyn BeanFactoryPostProcessor))]
pub struct TestBeanFactoryPostProcessor {
    #[default]
    pub was_called: AtomicBool,
}

impl BeanFactoryPostProcessor for TestBeanFactoryPostProcessor {
    fn post_process_bean_factory(
        &self,
        _bf: &DefaultListableBeanFactory,
    ) -> Result<(), BeansError> {
        self.was_called.store(true, Ordering::SeqCst);
        Ok(())
    }
}

fn test_bfpp_def(name: &str) -> BeanDefinition {
    BeanDefinition::builder::<TestBeanFactoryPostProcessor>(name)
        .supplier(|| {
            Arc::new(TestBeanFactoryPostProcessor {
                was_called: AtomicBool::new(false),
            })
        })
        .provides::<dyn BeanFactoryPostProcessor>(|p| p)
        .build()
}

fn with_test_beans() -> ApplicationContextBuilder {
    ApplicationContext::builder()
        .register_singleton("tb1", Arc::new(TestBean))
        .register_singleton("tb2", Arc::new(TestBean))
}

fn was_called(ctx: &ApplicationContext, name: &str) -> bool {
    ctx.get_bean_named::<TestBeanFactoryPostProcessor>(name)
        .unwrap()
        .was_called
        .load(Ordering::SeqCst)
}

#[test]
fn bean_factory_post_processor_tests__registered_bean_factory_post_processor() {
    let bfpp = Arc::new(TestBeanFactoryPostProcessor {
        was_called: AtomicBool::new(false),
    });
    let builder = with_test_beans().bean_factory_post_processor(bfpp.clone());
    assert!(!bfpp.was_called.load(Ordering::SeqCst));
    let ac = builder.refresh().unwrap();
    assert!(bfpp.was_called.load(Ordering::SeqCst));
    ac.close();
}

#[test]
fn bean_factory_post_processor_tests__defined_bean_factory_post_processor() {
    let ac = with_test_beans()
        .register_definition(test_bfpp_def("bfpp"))
        .refresh()
        .unwrap();
    assert!(was_called(&ac, "bfpp"));
    ac.close();
}

#[test]
fn bean_factory_post_processor_tests__bean_factory_post_processor_not_executed_by_bean_factory() {
    let bf = DefaultListableBeanFactory::new();
    bf.register_bean_definition(
        BeanDefinition::builder::<TestBean>("tb1")
            .supplier(|| Arc::new(TestBean))
            .build(),
    )
    .unwrap();
    bf.register_bean_definition(test_bfpp_def("bfpp")).unwrap();
    let bfpp = bf
        .get_bean_named::<TestBeanFactoryPostProcessor>("bfpp")
        .unwrap();
    assert!(!bfpp.was_called.load(Ordering::SeqCst));
}

/// Spring's `PrioritizedBeanDefinitionRegistryPostProcessor` (`HIGHEST_PRECEDENCE`): registers
/// `bfpp1`.
struct PrioritizedBeanDefinitionRegistryPostProcessor;

impl BeanFactoryPostProcessor for PrioritizedBeanDefinitionRegistryPostProcessor {
    fn post_process_bean_factory(&self, bf: &DefaultListableBeanFactory) -> Result<(), BeansError> {
        bf.register_bean_definition(test_bfpp_def("bfpp1"))
    }
    fn order(&self) -> Order {
        Order::ordered(i32::MIN)
    }
}

/// Spring's `TestBeanDefinitionRegistryPostProcessor`: sees `bfpp1`, registers `bfpp2`.
struct TestBeanDefinitionRegistryPostProcessor {
    was_called: AtomicBool,
}

impl BeanFactoryPostProcessor for TestBeanDefinitionRegistryPostProcessor {
    fn post_process_bean_factory(&self, bf: &DefaultListableBeanFactory) -> Result<(), BeansError> {
        assert!(bf.contains_bean_definition("bfpp1"));
        bf.register_bean_definition(test_bfpp_def("bfpp2"))?;
        self.was_called.store(true, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn bean_factory_post_processor_tests__bean_definition_registry_post_processor() {
    let bdrpp = Arc::new(TestBeanDefinitionRegistryPostProcessor {
        was_called: AtomicBool::new(false),
    });
    let builder = with_test_beans()
        .bean_factory_post_processor(Arc::new(PrioritizedBeanDefinitionRegistryPostProcessor))
        .bean_factory_post_processor(bdrpp.clone());
    assert!(!bdrpp.was_called.load(Ordering::SeqCst));
    let ac = builder.refresh().unwrap();
    assert!(bdrpp.was_called.load(Ordering::SeqCst));
    assert!(was_called(&ac, "bfpp1"));
    assert!(was_called(&ac, "bfpp2"));
    ac.close();
}

/// Spring's `ListeningBeanFactoryPostProcessor implements BeanFactoryPostProcessor,
/// ApplicationListener`.
#[component(provides(dyn BeanFactoryPostProcessor))]
pub struct ListeningBeanFactoryPostProcessor {
    #[default]
    pub received: AtomicBool,
}

impl BeanFactoryPostProcessor for ListeningBeanFactoryPostProcessor {
    fn post_process_bean_factory(
        &self,
        _bf: &DefaultListableBeanFactory,
    ) -> Result<(), BeansError> {
        Ok(())
    }
}

#[component]
impl ListeningBeanFactoryPostProcessor {
    #[event_listener]
    fn on_refresh(&self, _event: &ContextRefreshedEvent) {
        self.received.store(true, Ordering::SeqCst);
    }
}

#[test]
fn bean_factory_post_processor_tests__bean_factory_post_processor_as_application_listener() {
    let ac = ApplicationContext::builder()
        .register::<ListeningBeanFactoryPostProcessor>()
        .refresh()
        .unwrap();
    assert!(
        ac.get_bean::<ListeningBeanFactoryPostProcessor>()
            .unwrap()
            .received
            .load(Ordering::SeqCst)
    );
    ac.close();
}

/// Spring's `multipleDefinedBeanFactoryPostProcessors`: `initValue = "${key}"` on a defined post
/// processor, resolved from `key=value`.
#[component(provides(dyn BeanFactoryPostProcessor))]
pub struct ValuedBeanFactoryPostProcessor {
    #[value("${key}")]
    pub init_value: String,
    #[default]
    pub was_called: AtomicBool,
}

impl BeanFactoryPostProcessor for ValuedBeanFactoryPostProcessor {
    fn post_process_bean_factory(
        &self,
        _bf: &DefaultListableBeanFactory,
    ) -> Result<(), BeansError> {
        self.was_called.store(true, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn bean_factory_post_processor_tests__multiple_defined_bean_factory_post_processors() {
    let env = StandardEnvironment::empty();
    env.property_sources()
        .add_first(MapPropertySource::new("bfpp2").with_property("key", "value"));
    let ac = with_test_beans()
        .environment(env)
        .register::<ValuedBeanFactoryPostProcessor>()
        .refresh()
        .unwrap();
    let bfpp = ac.get_bean::<ValuedBeanFactoryPostProcessor>().unwrap();
    assert_eq!(bfpp.init_value, "value");
    assert!(bfpp.was_called.load(Ordering::SeqCst));
    ac.close();
}
