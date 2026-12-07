//! Ported from `org.springframework.context.support.DefaultLifecycleProcessorTests`.
//!
//! `context.getBeanFactory().registerSingleton(name, lifecycleBean)` becomes
//! `builder.register_smart_lifecycle(name, bean)` / `register_lifecycle(name, bean)`;
//! `registerDependentBean` is applied through `customize` before refresh.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_context::core::BoxError;
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, ContextError, Lifecycle,
    LifecycleRegistration, SmartLifecycle,
};

type Log = Arc<Mutex<Vec<(String, i32)>>>;

struct TestLifecycleBean {
    name: String,
    phase: i32,
    smart: bool,
    auto: AtomicBool,
    running: AtomicBool,
    started: Option<Log>,
    stopped: Option<Log>,
}

impl TestLifecycleBean {
    fn new(
        name: &str,
        phase: i32,
        smart: bool,
        started: Option<&Log>,
        stopped: Option<&Log>,
    ) -> Arc<Self> {
        Arc::new(TestLifecycleBean {
            name: name.into(),
            phase,
            smart,
            auto: AtomicBool::new(true),
            running: AtomicBool::new(false),
            started: started.cloned(),
            stopped: stopped.cloned(),
        })
    }
}

impl Lifecycle for TestLifecycleBean {
    fn start(&self) -> Result<(), BoxError> {
        if let Some(l) = &self.started {
            l.lock()
                .unwrap()
                .push((self.name.clone(), if self.smart { self.phase } else { 0 }));
        }
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), BoxError> {
        if let Some(l) = &self.stopped {
            l.lock()
                .unwrap()
                .push((self.name.clone(), if self.smart { self.phase } else { 0 }));
        }
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl SmartLifecycle for TestLifecycleBean {
    fn is_auto_startup(&self) -> bool {
        self.auto.load(Ordering::SeqCst)
    }
    fn get_phase(&self) -> i32 {
        self.phase
    }
}

fn smart_startup(name: &str, phase: i32, log: &Log) -> Arc<TestLifecycleBean> {
    TestLifecycleBean::new(name, phase, true, Some(log), None)
}

fn smart_shutdown(name: &str, phase: i32, log: &Log) -> Arc<TestLifecycleBean> {
    TestLifecycleBean::new(name, phase, true, None, Some(log))
}

fn simple_startup(name: &str, log: &Log) -> Arc<TestLifecycleBean> {
    TestLifecycleBean::new(name, 0, false, Some(log), None)
}

fn simple_shutdown(name: &str, log: &Log) -> Arc<TestLifecycleBean> {
    TestLifecycleBean::new(name, 0, false, None, Some(log))
}

trait Reg {
    fn smart(self, b: &Arc<TestLifecycleBean>) -> Self;
    fn simple(self, b: &Arc<TestLifecycleBean>) -> Self;
    fn depends(self, bean: &str, dependent: &str) -> Self;
}

impl Reg for ApplicationContextBuilder {
    fn smart(self, b: &Arc<TestLifecycleBean>) -> Self {
        self.register_smart_lifecycle(&b.name.clone(), b.clone())
    }
    fn simple(self, b: &Arc<TestLifecycleBean>) -> Self {
        self.register_lifecycle(&b.name.clone(), b.clone())
    }
    fn depends(self, bean: &str, dependent: &str) -> Self {
        let (b, d) = (bean.to_string(), dependent.to_string());
        self.customize(move |bf| {
            bf.register_dependent_bean(&b, &d);
            Ok(())
        })
    }
}

fn phases(log: &Log) -> Vec<i32> {
    log.lock().unwrap().iter().map(|(_, p)| *p).collect()
}

fn names(log: &Log) -> Vec<String> {
    log.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
}

fn log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_auto_startup() {
    let started = log();
    let bean = smart_startup("bean", 1, &started);
    let ctx = ApplicationContext::builder().smart(&bean);
    assert!(!bean.is_running());
    let ctx = ctx.refresh().unwrap();
    assert!(bean.is_running());
    ctx.stop();
    assert!(!bean.is_running());
    assert_eq!(started.lock().unwrap().len(), 1);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_auto_startup_with_lazy_init() {
    struct Dummy(AtomicBool);
    impl Lifecycle for Dummy {
        fn start(&self) -> Result<(), BoxError> {
            self.0.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn stop(&self) -> Result<(), BoxError> {
            self.0.store(false, Ordering::SeqCst);
            Ok(())
        }
        fn is_running(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }
    impl SmartLifecycle for Dummy {}
    let mut def = BeanDefinition::builder::<Dummy>("bean")
        .supplier(|| Arc::new(Dummy(AtomicBool::new(false))))
        .lazy()
        .build();
    LifecycleRegistration::smart::<Dummy>().attach(&mut def);
    let ctx = ApplicationContext::builder()
        .register_definition(def)
        .refresh()
        .unwrap();
    let bean = ctx.get_bean_named::<Dummy>("bean").unwrap();
    assert!(bean.is_running());
    ctx.stop();
    assert!(!bean.is_running());
    ctx.close();
}

struct FailingLifecycleBean;

impl Lifecycle for FailingLifecycleBean {
    fn start(&self) -> Result<(), BoxError> {
        Err("IllegalStateException".into())
    }
    fn stop(&self) -> Result<(), BoxError> {
        Err("IllegalStateException".into())
    }
    fn is_running(&self) -> bool {
        false
    }
}

impl SmartLifecycle for FailingLifecycleBean {}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_auto_startup_with_failing_lifecycle_bean()
 {
    let started = log();
    let bean = smart_startup("bean", 1, &started);
    let err = ApplicationContext::builder()
        .smart(&bean)
        .register_smart_lifecycle("failingBean", Arc::new(FailingLifecycleBean))
        .refresh()
        .unwrap_err();
    assert!(matches!(err, ContextError::ApplicationContext(_)), "{err}");
    assert!(err.to_string().contains("IllegalStateException"), "{err}");
    assert!(!bean.is_running());
    assert_eq!(started.lock().unwrap().len(), 1);
}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_without_auto_startup() {
    let started = log();
    let bean = smart_startup("bean", 1, &started);
    bean.auto.store(false, Ordering::SeqCst);
    let ctx = ApplicationContext::builder()
        .smart(&bean)
        .refresh()
        .unwrap();
    assert!(!bean.is_running());
    assert!(started.lock().unwrap().is_empty());
    ctx.start().unwrap();
    assert!(bean.is_running());
    assert_eq!(started.lock().unwrap().len(), 1);
    ctx.stop();
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_auto_startup_with_non_auto_startup_dependency()
 {
    let started = log();
    let bean = smart_startup("bean", 1, &started);
    let dependency = smart_startup("dependency", 1, &started);
    dependency.auto.store(false, Ordering::SeqCst);
    let ctx = ApplicationContext::builder()
        .smart(&bean)
        .smart(&dependency)
        .depends("dependency", "bean")
        .refresh()
        .unwrap();
    assert!(bean.is_running());
    assert!(!dependency.is_running());
    ctx.stop();
    assert_eq!(started.lock().unwrap().len(), 1);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__smart_lifecycle_group_startup() {
    let started = log();
    let bean_min = smart_startup("beanMin", i32::MIN, &started);
    let bean1 = smart_startup("bean1", 1, &started);
    let bean2 = smart_startup("bean2", 2, &started);
    let bean3 = smart_startup("bean3", 3, &started);
    let bean_max = smart_startup("beanMax", i32::MAX, &started);
    let ctx = ApplicationContext::builder()
        .smart(&bean3)
        .smart(&bean_min)
        .smart(&bean2)
        .smart(&bean_max)
        .smart(&bean1)
        .refresh()
        .unwrap();
    for b in [&bean_min, &bean1, &bean2, &bean3, &bean_max] {
        assert!(b.is_running());
    }
    ctx.stop();
    assert_eq!(phases(&started), vec![i32::MIN, 1, 2, 3, i32::MAX]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__context_refresh_then_start_with_mixed_beans() {
    let started = log();
    let simple1 = simple_startup("simpleBean1", &started);
    let simple2 = simple_startup("simpleBean2", &started);
    let smart1 = smart_startup("smartBean1", 5, &started);
    let smart2 = smart_startup("smartBean2", -3, &started);
    let ctx = ApplicationContext::builder()
        .simple(&simple1)
        .smart(&smart1)
        .simple(&simple2)
        .smart(&smart2)
        .refresh()
        .unwrap();
    assert!(smart1.is_running() && smart2.is_running());
    assert!(!simple1.is_running() && !simple2.is_running());
    assert_eq!(phases(&started), vec![-3, 5]);
    ctx.start().unwrap();
    assert!(simple1.is_running() && simple2.is_running());
    assert_eq!(phases(&started), vec![-3, 5, 0, 0]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__context_refresh_then_stop_and_restart_with_mixed_beans() {
    let started = log();
    let simple1 = simple_startup("simpleBean1", &started);
    let simple2 = simple_startup("simpleBean2", &started);
    let smart1 = smart_startup("smartBean1", 5, &started);
    let smart2 = smart_startup("smartBean2", -3, &started);
    let ctx = ApplicationContext::builder()
        .simple(&simple1)
        .smart(&smart1)
        .simple(&simple2)
        .smart(&smart2)
        .refresh()
        .unwrap();
    assert_eq!(phases(&started), vec![-3, 5]);
    ctx.stop();
    for b in [&simple1, &simple2, &smart1, &smart2] {
        assert!(!b.is_running());
    }
    ctx.start().unwrap();
    for b in [&simple1, &simple2, &smart1, &smart2] {
        assert!(b.is_running());
    }
    assert_eq!(phases(&started), vec![-3, 5, -3, 0, 0, 5]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__smart_lifecycle_group_shutdown() {
    let stopped = log();
    let beans = [
        smart_shutdown("bean1", 1, &stopped),
        smart_shutdown("bean2", 3, &stopped),
        smart_shutdown("bean3", 1, &stopped),
        smart_shutdown("bean4", 2, &stopped),
        smart_shutdown("bean5", 2, &stopped),
        smart_shutdown("bean6", i32::MAX, &stopped),
        smart_shutdown("bean7", 3, &stopped),
    ];
    let mut b = ApplicationContext::builder();
    for x in &beans {
        b = b.smart(x);
    }
    let ctx = b.refresh().unwrap();
    ctx.stop();
    assert_eq!(phases(&stopped), vec![i32::MAX, 3, 3, 2, 2, 1, 1]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__single_smart_lifecycle_shutdown() {
    let stopped = log();
    let bean = smart_shutdown("bean", 99, &stopped);
    let ctx = ApplicationContext::builder()
        .smart(&bean)
        .refresh()
        .unwrap();
    assert!(bean.is_running());
    ctx.stop();
    assert!(!bean.is_running());
    assert_eq!(names(&stopped), vec!["bean"]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__single_lifecycle_shutdown() {
    let stopped = log();
    let bean = simple_shutdown("bean", &stopped);
    let ctx = ApplicationContext::builder()
        .simple(&bean)
        .refresh()
        .unwrap();
    assert!(!bean.is_running());
    bean.start().unwrap();
    assert!(bean.is_running());
    ctx.stop();
    assert!(!bean.is_running());
    assert_eq!(names(&stopped), vec!["bean"]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__mixed_shutdown() {
    let stopped = log();
    let bean1 = simple_shutdown("bean1", &stopped);
    let bean2 = smart_shutdown("bean2", 500, &stopped);
    let bean3 = smart_shutdown("bean3", i32::MAX, &stopped);
    let bean4 = simple_shutdown("bean4", &stopped);
    let bean5 = smart_shutdown("bean5", 1, &stopped);
    let bean6 = smart_shutdown("bean6", -1, &stopped);
    let bean7 = smart_shutdown("bean7", i32::MIN, &stopped);
    let ctx = ApplicationContext::builder()
        .simple(&bean1)
        .smart(&bean2)
        .smart(&bean3)
        .simple(&bean4)
        .smart(&bean5)
        .smart(&bean6)
        .smart(&bean7)
        .refresh()
        .unwrap();
    bean1.start().unwrap();
    bean4.start().unwrap();
    ctx.stop();
    assert_eq!(phases(&stopped), vec![i32::MAX, 500, 1, 0, 0, -1, i32::MIN]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependency_started_first_even_if_its_phase_is_higher() {
    let started = log();
    let bean_min = smart_startup("beanMin", i32::MIN, &started);
    let bean2 = smart_startup("bean2", 2, &started);
    let bean99 = smart_startup("bean99", 99, &started);
    let bean_max = smart_startup("beanMax", i32::MAX, &started);
    let ctx = ApplicationContext::builder()
        .smart(&bean_min)
        .smart(&bean2)
        .smart(&bean99)
        .smart(&bean_max)
        .depends("bean99", "bean2")
        .refresh()
        .unwrap();
    assert_eq!(
        names(&started),
        vec!["beanMin", "bean99", "bean2", "beanMax"]
    );
    assert_eq!(phases(&started), vec![i32::MIN, 99, 2, i32::MAX]);
    ctx.stop();
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependent_shutdown_first_even_if_its_phase_is_lower() {
    let stopped = log();
    let bean_min = smart_shutdown("beanMin", i32::MIN, &stopped);
    let bean1 = smart_shutdown("bean1", 1, &stopped);
    let bean99 = smart_shutdown("bean99", 99, &stopped);
    let bean2 = smart_shutdown("bean2", 2, &stopped);
    let bean7 = smart_shutdown("bean7", 7, &stopped);
    let bean_max = smart_shutdown("beanMax", i32::MAX, &stopped);
    let ctx = ApplicationContext::builder()
        .smart(&bean_min)
        .smart(&bean1)
        .smart(&bean2)
        .smart(&bean7)
        .smart(&bean99)
        .smart(&bean_max)
        .depends("bean99", "bean2")
        .refresh()
        .unwrap();
    ctx.stop();
    for b in [&bean_min, &bean1, &bean2, &bean7, &bean99, &bean_max] {
        assert!(!b.is_running());
    }
    assert_eq!(
        names(&stopped),
        vec!["beanMax", "bean2", "bean99", "bean7", "bean1", "beanMin"]
    );
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependency_started_first_and_is_smart_lifecycle() {
    let started = log();
    let bean_negative = smart_startup("beanNegative", -99, &started);
    let bean99 = smart_startup("bean99", 99, &started);
    let bean7 = smart_startup("bean7", 7, &started);
    let simple = simple_startup("simpleBean", &started);
    let ctx = ApplicationContext::builder()
        .smart(&bean_negative)
        .smart(&bean7)
        .smart(&bean99)
        .simple(&simple)
        .depends("bean7", "simpleBean")
        .refresh()
        .unwrap();
    ctx.stop();
    started.lock().unwrap().clear();
    ctx.start().unwrap();
    assert_eq!(phases(&started), vec![-99, 7, 0, 99]);
    ctx.stop();
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependent_shutdown_first_and_is_smart_lifecycle() {
    let stopped = log();
    let bean_min = smart_shutdown("beanMin", i32::MIN, &stopped);
    let bean_negative = smart_shutdown("beanNegative", -99, &stopped);
    let bean1 = smart_shutdown("bean1", 1, &stopped);
    let bean2 = smart_shutdown("bean2", 2, &stopped);
    let bean7 = smart_shutdown("bean7", 7, &stopped);
    let simple = simple_shutdown("simpleBean", &stopped);
    let ctx = ApplicationContext::builder()
        .smart(&bean_min)
        .smart(&bean_negative)
        .smart(&bean1)
        .smart(&bean2)
        .smart(&bean7)
        .simple(&simple)
        .depends("simpleBean", "beanNegative")
        .refresh()
        .unwrap();
    // Started because it is a dependency of an auto-started bean.
    assert!(simple.is_running());
    ctx.stop();
    assert_eq!(phases(&stopped), vec![7, 2, 1, -99, 0, i32::MIN]);
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependency_started_first_but_not_smart_lifecycle() {
    let started = log();
    let bean_min = smart_startup("beanMin", i32::MIN, &started);
    let bean7 = smart_startup("bean7", 7, &started);
    let simple = simple_startup("simpleBean", &started);
    let ctx = ApplicationContext::builder()
        .smart(&bean_min)
        .smart(&bean7)
        .simple(&simple)
        .depends("simpleBean", "beanMin")
        .refresh()
        .unwrap();
    assert_eq!(phases(&started), vec![0, i32::MIN, 7]);
    ctx.stop();
    ctx.close();
}

#[test]
fn default_lifecycle_processor_tests__dependent_shutdown_first_but_not_smart_lifecycle() {
    let stopped = log();
    let bean1 = smart_shutdown("bean1", 1, &stopped);
    let simple = simple_shutdown("simpleBean", &stopped);
    let bean2 = smart_shutdown("bean2", 2, &stopped);
    let bean7 = smart_shutdown("bean7", 7, &stopped);
    let bean_min = smart_shutdown("beanMin", i32::MIN, &stopped);
    let ctx = ApplicationContext::builder()
        .smart(&bean_min)
        .smart(&bean1)
        .smart(&bean2)
        .smart(&bean7)
        .simple(&simple)
        .depends("bean2", "simpleBean")
        .refresh()
        .unwrap();
    assert!(!simple.is_running());
    simple.start().unwrap();
    ctx.stop();
    assert_eq!(phases(&stopped), vec![7, 0, 2, 1, i32::MIN]);
    ctx.close();
}
