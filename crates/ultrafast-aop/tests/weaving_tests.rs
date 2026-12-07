#![allow(non_snake_case)]
//! End-to-end compile-time weaving: aspects declared in this test crate are woven into the
//! `#[advised]` items below. Covers advice kinds, ordering, async around advice, named
//! pointcuts, annotation pointcuts, self-invocation and methods no pointcut matches.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ultrafast_aop::{AsyncProceed, JoinPoint, Proceed, advised, aspect};

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn log(s: impl Into<String>) {
    LOG.lock().unwrap().push(s.into());
}

fn take() -> Vec<String> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

// ------------------------------------------------------------------------------ aspects

#[aspect(order = 1)]
#[derive(Default)]
pub struct TracingAspect {
    calls: AtomicUsize,
}

#[aspect]
impl TracingAspect {
    #[pointcut("execution(* shop::OrderService.*(..))")]
    fn order_service() {}

    #[around("order_service()")]
    fn trace<P: Proceed>(&self, pjp: P) -> P::Output {
        self.calls.fetch_add(1, Ordering::SeqCst);
        log(format!("trace>{}", pjp.join_point().method));
        let r = pjp.proceed();
        log(format!("trace<{}", "sync"));
        r
    }

    #[around("order_service()")]
    async fn trace_async<P: AsyncProceed>(&self, pjp: P) -> P::Output {
        log(format!("atrace>{}", pjp.join_point().method));
        let r = pjp.proceed().await;
        log("atrace<");
        r
    }
}

#[aspect(order = 2)]
#[derive(Default)]
pub struct AuditAspect;

#[aspect]
impl AuditAspect {
    #[before("execution(pub * shop::OrderService.place*(..))")]
    fn before_place(&self, jp: &JoinPoint) {
        log(format!("before:{}", jp.short_string()));
    }

    #[after_returning("execution(* shop::OrderService.place*(..))")]
    fn returned(&self, jp: &JoinPoint) {
        log(format!("returned:{}", jp.method));
    }

    #[after_throwing("execution(* shop..*.*(..))")]
    fn threw(&self, jp: &JoinPoint, err: &dyn std::fmt::Debug) {
        log(format!("threw:{}:{err:?}", jp.method));
    }

    #[after("@annotation(audited)")]
    fn finally(&self, jp: &JoinPoint) {
        log(format!("after:{}", jp.method));
    }
}

// ------------------------------------------------------------------------- join points

pub mod shop {
    use super::log;
    use ultrafast_aop::advised;

    pub struct OrderService;

    #[advised]
    impl OrderService {
        pub fn place(&self, qty: u32) -> Result<u32, String> {
            log("body:place");
            if qty == 0 {
                return Err("empty order".into());
            }
            Ok(qty * 10)
        }

        pub fn place_twice(&self, qty: u32) -> Result<u32, String> {
            // Self-invocation: `place` is advised again (unlike Spring proxies).
            let a = self.place(qty)?;
            let b = self.place(qty)?;
            Ok(a + b)
        }

        pub async fn ship(&self, id: u64) -> String {
            log("body:ship");
            format!("shipped {id}")
        }

        pub fn boom(&self) -> u8 {
            panic!("boom")
        }
    }

    pub struct Unadvised;

    #[advised]
    impl Unadvised {
        pub fn noop(&self) -> u8 {
            1
        }
    }
}

pub mod billing {
    use super::log;
    use ultrafast_aop::{advised, tag};

    pub struct Invoicer;

    #[advised]
    impl Invoicer {
        /// Spring: a custom `@Audited` annotation.
        #[tag(audited)]
        pub fn invoice(&self) -> u32 {
            log("body:invoice");
            42
        }
    }
}

#[advised]
fn free_function(x: i32) -> i32 {
    x + 1
}

// ------------------------------------------------------------------------------- tests

#[tokio::test]
async fn advice_runs_in_spring_order_around_the_body() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert_eq!(shop::OrderService.place(2), Ok(20));
    assert_eq!(
        take(),
        [
            "trace>place",
            "before:OrderService.place(..)",
            "body:place",
            "returned:place",
            "trace<sync"
        ]
    );
}

#[tokio::test]
async fn after_throwing_runs_on_err_and_after_returning_does_not() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert!(shop::OrderService.place(0).is_err());
    let l = take();
    assert!(
        l.contains(&"threw:place:\"empty order\"".to_string()),
        "{l:?}"
    );
    assert!(!l.iter().any(|s| s.starts_with("returned")), "{l:?}");
}

#[tokio::test]
async fn self_invocation_is_advised() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert_eq!(shop::OrderService.place_twice(1), Ok(20));
    let l = take();
    let count = |x: &str| l.iter().filter(|s| *s == x).count();
    assert_eq!(count("before:OrderService.place_twice(..)"), 1);
    // Both self-invoked `place` calls ran their advice (a Spring proxy would skip them).
    assert_eq!(count("before:OrderService.place(..)"), 2, "{l:?}");
}

#[tokio::test]
async fn async_around_advice_wraps_async_methods() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert_eq!(shop::OrderService.ship(9).await, "shipped 9");
    assert_eq!(take(), ["atrace>ship", "body:ship", "atrace<"]);
}

#[tokio::test]
async fn after_throwing_sees_panics() {
    let _g = TEST_LOCK.lock().await;
    take();
    let r = std::panic::catch_unwind(|| shop::OrderService.boom());
    assert!(r.is_err());
    let l = take();
    assert!(l.contains(&"threw:boom:\"panic\"".to_string()), "{l:?}");
}

#[tokio::test]
async fn annotation_pointcut_and_unmatched_methods() {
    let _g = TEST_LOCK.lock().await;
    take();
    assert_eq!(billing::Invoicer.invoice(), 42);
    assert_eq!(take(), ["body:invoice", "after:invoice"]);
    assert_eq!(shop::Unadvised.noop(), 1);
    assert_eq!(free_function(1), 2);
    assert!(take().is_empty());
}
