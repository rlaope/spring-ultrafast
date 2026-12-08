#![allow(non_snake_case)]
//! `#[scheduled]` through the application context, on tokio's paused clock (no wall-clock luck).
//! Spring: `ScheduledAnnotationBeanPostProcessorTests`, `ScheduledTasksBeanDefinitionParserTests`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ultrafast_context::{ApplicationContext, BeanDefinition, StandardEnvironment};
use ultrafast_context_support::{SCHEDULER_BEAN_NAME, Scheduler, scheduling};

#[derive(Default)]
struct Ticker {
    rate: AtomicUsize,
    delay: AtomicUsize,
    late: AtomicUsize,
    placeholder: AtomicUsize,
    failing: AtomicUsize,
}

#[scheduling]
impl Ticker {
    #[scheduled(fixed_rate_ms = 100)]
    async fn on_rate(&self) {
        self.rate.fetch_add(1, Ordering::SeqCst);
    }

    #[scheduled(fixed_delay_ms = 100)]
    async fn on_delay(&self) {
        self.delay.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    #[scheduled(fixed_rate_ms = 100, initial_delay_ms = 1000)]
    fn on_late(&self) {
        self.late.fetch_add(1, Ordering::SeqCst);
    }

    #[scheduled(fixed_rate_ms = "${tick.ms}")]
    fn on_placeholder(&self) {
        self.placeholder.fetch_add(1, Ordering::SeqCst);
    }

    #[scheduled(fixed_rate_ms = 100)]
    async fn failing(&self) -> Result<(), String> {
        let n = self.failing.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            panic!("first run panics")
        } else {
            Err("later runs err".into())
        }
    }
}

async fn ctx() -> ApplicationContext {
    let env = StandardEnvironment::builder()
        .args(["--tick.ms=250".to_string()])
        .build()
        .unwrap();
    ApplicationContext::builder()
        .environment(env)
        .scan_all()
        .register_definition(
            BeanDefinition::builder::<Ticker>("ticker")
                .supplier(|| Arc::new(Ticker::default()))
                .build(),
        )
        .refresh_async()
        .await
        .unwrap()
}

/// Lets spawned tasks run at the current (frozen) instant.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

async fn advance(ms: u64) {
    settle().await;
    tokio::time::advance(Duration::from_millis(ms)).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__fixed_rate_fires_immediately_then_every_period() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    settle().await;
    assert_eq!(t.rate.load(Ordering::SeqCst), 1);
    for _ in 0..3 {
        advance(100).await;
    }
    assert_eq!(t.rate.load(Ordering::SeqCst), 4);
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__fixed_delay_waits_after_each_run_completes() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    settle().await;
    assert_eq!(t.delay.load(Ordering::SeqCst), 1); // run 1 at t=0, takes 50ms
    // Step in small increments so the timer chain (50ms run, then 100ms delay) is observed
    // in order: the second run starts at t=150, not before.
    for _ in 0..14 {
        advance(10).await; // t=140
    }
    assert_eq!(t.delay.load(Ordering::SeqCst), 1);
    for _ in 0..2 {
        advance(10).await; // t=160 >= 150
    }
    assert_eq!(t.delay.load(Ordering::SeqCst), 2);
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__initial_delay_postpones_the_first_run() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    advance(900).await;
    assert_eq!(t.late.load(Ordering::SeqCst), 0);
    advance(100).await;
    assert_eq!(t.late.load(Ordering::SeqCst), 1);
    advance(100).await;
    assert_eq!(t.late.load(Ordering::SeqCst), 2);
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__placeholder_attribute_is_resolved_from_the_environment() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    settle().await;
    assert_eq!(t.placeholder.load(Ordering::SeqCst), 1);
    advance(250).await;
    assert_eq!(t.placeholder.load(Ordering::SeqCst), 2);
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__a_failing_run_does_not_stop_the_schedule() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    settle().await;
    advance(100).await;
    advance(100).await;
    assert_eq!(t.failing.load(Ordering::SeqCst), 3);
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__closing_the_context_stops_the_tasks() {
    let c = ctx().await;
    let t = c.get_bean::<Ticker>().unwrap();
    settle().await;
    let sched = c.get_bean::<Scheduler>().unwrap();
    assert!(ultrafast_context::Lifecycle::is_running(&*sched));
    assert!(sched.task_count() >= 5);
    c.close_async().await;
    assert!(!ultrafast_context::Lifecycle::is_running(&*sched));
    let before = t.rate.load(Ordering::SeqCst);
    advance(1000).await;
    assert_eq!(t.rate.load(Ordering::SeqCst), before);
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__scheduler_bean_exists_when_a_bean_has_scheduled_methods() {
    let c = ctx().await;
    assert!(c.contains_bean(SCHEDULER_BEAN_NAME));
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__scheduler_is_removed_when_no_bean_has_scheduled_methods() {
    // The Ticker type is registered (compile time) but no Ticker bean exists in this context.
    let c = ApplicationContext::builder()
        .scan_all()
        .refresh_async()
        .await
        .unwrap();
    assert!(!c.contains_bean(SCHEDULER_BEAN_NAME));
    c.close_async().await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_tests__a_bad_cron_expression_fails_context_startup() {
    struct Bad;
    #[scheduling]
    impl Bad {
        #[scheduled(cron = "not a cron")]
        fn tick(&self) {}
    }
    let r = ApplicationContext::builder()
        .scan_all()
        .register_definition(
            BeanDefinition::builder::<Bad>("bad")
                .supplier(|| Arc::new(Bad))
                .build(),
        )
        .refresh_async()
        .await;
    let err = match r {
        Ok(_) => panic!("expected startup failure"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("cron") || err.contains("Cron"), "{err}");
}
