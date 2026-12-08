//! Scheduling. Spring: `@Scheduled`, `ScheduledAnnotationBeanPostProcessor`, `CronTrigger`,
//! `CronExpression`, `TaskScheduler`.
//!
//! The scheduler is a `SmartLifecycle` bean the context registers on its own (an initializer,
//! no core edits). It is inert unless some bean has `#[scheduled]` methods: otherwise a
//! `BeanFactoryPostProcessor` removes its definition before any singleton is created.
//! Time comes from tokio, so tests drive it with `tokio::time::pause` / `advance`; the wall
//! clock the cron triggers read is `start wall time + elapsed tokio time`.

use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, FixedOffset, Utc};
use ultrafast_context::beans::{BeanFactoryPostProcessor, DefaultListableBeanFactory, Instance};
use ultrafast_context::core::{BoxError, TypeKey};
use ultrafast_context::{
    ApplicationContextBuilder, BeanDefinition, BeansError, ContextError, Lifecycle,
    LifecycleRegistration, SmartLifecycle, StandardEnvironment,
};

/// Boxed future returned by scheduled bodies.
pub type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Spring: `IllegalArgumentException` from a bad cron expression or `@Scheduled` attribute.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SchedulingError(pub String);

// ------------------------------------------------------------------ cron

/// Spring: `org.springframework.scheduling.support.CronExpression` (six fields:
/// second minute hour day-of-month month day-of-week; `0` or `7` is Sunday).
#[derive(Debug, Clone)]
pub struct CronExpression {
    text: String,
    schedule: cron::Schedule,
}

impl CronExpression {
    /// Spring: `CronExpression.parse`.
    pub fn parse(expression: &str) -> Result<CronExpression, SchedulingError> {
        let trimmed = expression.trim();
        if trimmed.is_empty() {
            return Err(SchedulingError(
                "Expression string must not be empty".into(),
            ));
        }
        let expanded = match trimmed {
            "@yearly" | "@annually" => "0 0 0 1 1 *",
            "@monthly" => "0 0 0 1 * *",
            "@weekly" => "0 0 0 * * 0",
            "@daily" | "@midnight" => "0 0 0 * * *",
            "@hourly" => "0 0 * * * *",
            other => other,
        };
        let fields: Vec<&str> = expanded.split_whitespace().collect();
        if fields.len() != 6 {
            return Err(SchedulingError(format!(
                "Cron expression must consist of 6 fields (found {} in \"{}\")",
                fields.len(),
                expression
            )));
        }
        let mut f: Vec<String> = fields.iter().map(|s| s.to_string()).collect();
        f[5] = shift_day_of_week(&f[5])?;
        let schedule = cron::Schedule::from_str(&f.join(" ")).map_err(|e| {
            SchedulingError(format!("Invalid cron expression \"{expression}\": {e}"))
        })?;
        Ok(CronExpression {
            text: trimmed.to_string(),
            schedule,
        })
    }

    /// Spring: `CronExpression#next(temporal)`: the first fire time strictly after `after`.
    pub fn next<Tz: chrono::TimeZone>(&self, after: &DateTime<Tz>) -> Option<DateTime<Tz>> {
        self.schedule.after(after).next()
    }

    /// Spring: `CronExpression#toString`.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// Spring numbers days 0/7 = Sunday .. 6 = Saturday; the `cron` crate 1 = Sunday .. 7 =
/// Saturday. Shift numeric tokens (names, `*`, `?` and ranges of names pass through).
fn shift_day_of_week(field: &str) -> Result<String, SchedulingError> {
    fn shift(tok: &str) -> Result<String, SchedulingError> {
        if tok.is_empty() || !tok.chars().all(|c| c.is_ascii_digit()) {
            return Ok(tok.to_string());
        }
        let n: u32 = tok
            .parse()
            .map_err(|_| SchedulingError(format!("Invalid day of week '{tok}'")))?;
        if n > 7 {
            return Err(SchedulingError(format!(
                "Range [{n}] is outside the valid range of 0 - 7 for day of week"
            )));
        }
        Ok((n % 7 + 1).to_string())
    }
    let mut out = Vec::new();
    for item in field.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((r, s)) => (r, Some(s)),
            None => (item, None),
        };
        let range = match range.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (shift(a)?, shift(b)?);
                // Spring's `5-7` (Fri-Sun) is cron's `6-8`; fold the end back into 1..=7.
                if let (Ok(x), Ok(y)) = (a.parse::<u32>(), b.parse::<u32>()) {
                    if x > y {
                        out.push(match step {
                            Some(s) => format!("{x}-7/{s}"),
                            None => format!("{x}-7"),
                        });
                        out.push(match step {
                            Some(s) => format!("1-{y}/{s}"),
                            None => format!("1-{y}"),
                        });
                        continue;
                    }
                }
                format!("{a}-{b}")
            }
            None => shift(range)?,
        };
        out.push(match step {
            Some(s) => format!("{range}/{s}"),
            None => range,
        });
    }
    Ok(out.join(","))
}

/// Spring: `org.springframework.scheduling.support.CronTrigger`.
#[derive(Debug, Clone)]
pub struct CronTrigger {
    expression: CronExpression,
    zone: FixedOffset,
}

impl CronTrigger {
    /// Spring: `new CronTrigger(expression)` (UTC).
    pub fn new(expression: &str) -> Result<Self, SchedulingError> {
        Self::with_zone(expression, FixedOffset::east_opt(0).expect("utc"))
    }

    /// Spring: `new CronTrigger(expression, ZoneId)` (fixed offsets only).
    pub fn with_zone(expression: &str, zone: FixedOffset) -> Result<Self, SchedulingError> {
        Ok(CronTrigger {
            expression: CronExpression::parse(expression)?,
            zone,
        })
    }

    /// Spring: `getExpression`.
    pub fn get_expression(&self) -> &str {
        self.expression.as_str()
    }

    /// Spring: `nextExecution(TriggerContext)`: the first fire time after `last_completion`
    /// (or after "now" for a first run).
    pub fn next_execution(&self, last_completion: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let local = last_completion.with_timezone(&self.zone);
        self.expression.next(&local).map(|d| d.with_timezone(&Utc))
    }
}

impl PartialEq for CronTrigger {
    /// Spring: `CronTrigger#equals` compares the expression.
    fn eq(&self, o: &Self) -> bool {
        self.expression.as_str() == o.expression.as_str() && self.zone == o.zone
    }
}

// ------------------------------------------------------------------ clock and task loops

/// Wall time that follows tokio's (pausable) clock.
#[derive(Clone)]
pub struct SchedulingClock {
    wall0: DateTime<Utc>,
    t0: tokio::time::Instant,
}

impl SchedulingClock {
    /// Starts at `wall` now.
    pub fn starting_at(wall: DateTime<Utc>) -> Self {
        SchedulingClock {
            wall0: wall,
            t0: tokio::time::Instant::now(),
        }
    }

    /// Starts at the system time now.
    pub fn system() -> Self {
        Self::starting_at(Utc::now())
    }

    /// Current wall time.
    pub fn now(&self) -> DateTime<Utc> {
        let el = tokio::time::Instant::now().saturating_duration_since(self.t0);
        self.wall0 + chrono::Duration::from_std(el).unwrap_or_default()
    }
}

/// When a task fires.
#[derive(Debug, Clone)]
pub enum Trigger {
    /// Spring: `fixedRate`.
    FixedRate(Duration),
    /// Spring: `fixedDelay`.
    FixedDelay(Duration),
    /// Spring: `cron`.
    Cron(Box<CronTrigger>),
}

/// A task body.
pub type TaskBody = Arc<dyn Fn() -> BoxFuture + Send + Sync>;

/// Runs one task until the returned handle is aborted. A panic in the body is logged to stderr
/// and the next execution still happens (Spring: the `TaskUtils` error handler).
pub fn spawn_task(
    trigger: Trigger,
    initial_delay: Duration,
    clock: SchedulingClock,
    body: TaskBody,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let run = || {
            let b = body.clone();
            async move {
                if let Err(e) = tokio::spawn(async move { b().await }).await {
                    eprintln!("ultrafast-context-support: scheduled task failed: {e}");
                }
            }
        };
        match trigger {
            Trigger::FixedRate(period) => {
                let mut next = tokio::time::Instant::now() + initial_delay;
                loop {
                    tokio::time::sleep_until(next).await;
                    run().await;
                    next += period.max(Duration::from_millis(1));
                }
            }
            Trigger::FixedDelay(delay) => {
                tokio::time::sleep(initial_delay).await;
                loop {
                    run().await;
                    tokio::time::sleep(delay).await;
                }
            }
            Trigger::Cron(t) => loop {
                let now = clock.now();
                let Some(next) = t.next_execution(now) else {
                    return;
                };
                let wait = (next - now).to_std().unwrap_or_default();
                tokio::time::sleep(wait).await;
                run().await;
            },
        }
    })
}

/// Result of a scheduled method: `()` or `Result<(), E>` (an `Err` is logged).
pub trait TaskOutcome {
    /// Reports a failure on stderr.
    fn report(self, task: &str);
}
impl TaskOutcome for () {
    fn report(self, _task: &str) {}
}
impl<E: std::fmt::Display> TaskOutcome for Result<(), E> {
    fn report(self, task: &str) {
        if let Err(e) = self {
            eprintln!("ultrafast-context-support: scheduled method {task} failed: {e}");
        }
    }
}

// ------------------------------------------------------------------ registration (macro output)

/// One `#[scheduled]` method (generated).
pub struct ScheduledSpec {
    /// Method name.
    pub method: &'static str,
    /// `cron`.
    pub cron: Option<&'static str>,
    /// `fixed_rate_ms` (number or `${placeholder}`).
    pub fixed_rate: Option<&'static str>,
    /// `fixed_delay_ms`.
    pub fixed_delay: Option<&'static str>,
    /// `initial_delay_ms`.
    pub initial_delay: Option<&'static str>,
    /// Builds the future calling the method on the bean (`None`: wrong bean type).
    pub run: fn(&Instance) -> Option<BoxFuture>,
}

/// All `#[scheduled]` methods of one bean type (generated by `#[scheduling]`).
pub struct ScheduledRegistration {
    /// Type name (diagnostics).
    pub name: &'static str,
    /// The bean type.
    pub type_key: fn() -> TypeKey,
    /// Its methods.
    pub tasks: &'static [ScheduledSpec],
}

inventory::collect!(ScheduledRegistration);

fn registrations() -> impl Iterator<Item = &'static ScheduledRegistration> {
    inventory::iter::<ScheduledRegistration>.into_iter()
}

// ------------------------------------------------------------------ the scheduler bean

/// Bean name of the scheduler.
pub const SCHEDULER_BEAN_NAME: &str = "ultrafastScheduledTaskRegistrar";

/// Spring: `ScheduledTaskRegistrar` + `ScheduledAnnotationBeanPostProcessor`, as a lifecycle bean.
pub struct Scheduler {
    bf: DefaultListableBeanFactory,
    env: Arc<StandardEnvironment>,
    running: AtomicBool,
    handles: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Scheduler {
    fn new(bf: DefaultListableBeanFactory, env: Arc<StandardEnvironment>) -> Self {
        Scheduler {
            bf,
            env,
            running: AtomicBool::new(false),
            handles: Mutex::new(Vec::new()),
        }
    }

    /// Number of running task loops.
    pub fn task_count(&self) -> usize {
        self.handles.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    fn millis(&self, what: &str, text: &str) -> Result<Duration, SchedulingError> {
        let resolved = self
            .env
            .resolve_placeholders(text)
            .map_err(|e| SchedulingError(format!("{what}: {e}")))?;
        resolved
            .trim()
            .parse::<u64>()
            .map(Duration::from_millis)
            .map_err(|_| {
                SchedulingError(format!(
                    "Invalid {what} value \"{resolved}\": not a number of milliseconds"
                ))
            })
    }

    fn build(&self, spec: &ScheduledSpec) -> Result<(Trigger, Duration), SchedulingError> {
        let initial = match spec.initial_delay {
            Some(t) => self.millis("initial_delay_ms", t)?,
            None => Duration::ZERO,
        };
        let trigger = if let Some(c) = spec.cron {
            let c = self
                .env
                .resolve_placeholders(c)
                .map_err(|e| SchedulingError(format!("cron: {e}")))?;
            Trigger::Cron(Box::new(CronTrigger::new(&c)?))
        } else if let Some(r) = spec.fixed_rate {
            Trigger::FixedRate(self.millis("fixed_rate_ms", r)?)
        } else if let Some(d) = spec.fixed_delay {
            Trigger::FixedDelay(self.millis("fixed_delay_ms", d)?)
        } else {
            return Err(SchedulingError(
                "Exactly one of the 'cron', 'fixed_delay_ms' or 'fixed_rate_ms' attributes is required".into(),
            ));
        };
        Ok((trigger, initial))
    }
}

impl Lifecycle for Scheduler {
    fn start(&self) -> Result<(), BoxError> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let clock = SchedulingClock::system();
        let mut handles = Vec::new();
        for reg in registrations() {
            for bean in self.bf.get_bean_names_for_type_key((reg.type_key)()) {
                let inst = self.bf.get_bean_instance(&bean)?;
                for spec in reg.tasks {
                    let (trigger, initial) = self.build(spec).map_err(|e| {
                        BoxError::from(format!("bean '{bean}' method '{}': {e}", spec.method))
                    })?;
                    let (run, inst) = (spec.run, inst.clone());
                    let body: TaskBody = Arc::new(move || match run(&inst) {
                        Some(f) => f,
                        None => Box::pin(async {}),
                    });
                    handles.push(spawn_task(trigger, initial, clock.clone(), body));
                }
            }
        }
        *self.handles.lock().unwrap_or_else(|p| p.into_inner()) = handles;
        Ok(())
    }

    fn stop(&self) -> Result<(), BoxError> {
        for h in self
            .handles
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .drain(..)
        {
            h.abort();
        }
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl SmartLifecycle for Scheduler {
    fn get_phase(&self) -> i32 {
        // Start late (after the beans the tasks use), stop early.
        i32::MAX - 2048
    }
}

/// Removes the scheduler definition when no bean has a `#[scheduled]` method, so apps that
/// merely link this crate get no scheduler bean and no tasks (the bean list is unchanged).
struct DropSchedulerWithoutScheduledBeans;

impl BeanFactoryPostProcessor for DropSchedulerWithoutScheduledBeans {
    fn post_process_bean_factory(&self, bf: &DefaultListableBeanFactory) -> Result<(), BeansError> {
        let any =
            registrations().any(|r| !bf.get_bean_names_for_type_key((r.type_key)()).is_empty());
        if !any && bf.contains_bean_definition(SCHEDULER_BEAN_NAME) {
            bf.remove_bean_definition(SCHEDULER_BEAN_NAME)?;
        }
        Ok(())
    }
}

pub(crate) fn install(b: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
    let mut def = BeanDefinition::builder::<Scheduler>(SCHEDULER_BEAN_NAME)
        .factory(|bf| {
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            Ok(Arc::new(Scheduler::new(bf.clone(), env)))
        })
        .stereotype("scheduler")
        .build();
    LifecycleRegistration::smart::<Scheduler>().attach(&mut def);
    let taken = std::mem::take(b);
    *b = taken
        .register_definition(def)
        .bean_factory_post_processor(Arc::new(DropSchedulerWithoutScheduledBeans));
    Ok(())
}
