//! Lifecycle management. Spring: `Lifecycle`, `SmartLifecycle`, `DefaultLifecycleProcessor`.

use std::collections::HashSet;
use std::marker::PhantomData;

use ultrafast_beans::{BeanDefinition, BeansError, DefaultListableBeanFactory, Instance, downcast};
use ultrafast_core::BoxError;

/// Spring: `org.springframework.context.Lifecycle`.
pub trait Lifecycle: Send + Sync {
    /// Spring: `Lifecycle#start`.
    fn start(&self) -> Result<(), BoxError>;
    /// Spring: `Lifecycle#stop`.
    fn stop(&self) -> Result<(), BoxError>;
    /// Spring: `Lifecycle#isRunning`.
    fn is_running(&self) -> bool;
}

/// Spring: `org.springframework.context.SmartLifecycle`.
pub trait SmartLifecycle: Lifecycle {
    /// Spring: `SmartLifecycle#isAutoStartup` (started on refresh when true).
    fn is_auto_startup(&self) -> bool {
        true
    }
    /// Spring: `SmartLifecycle#getPhase`: lower phases start first and stop last.
    fn get_phase(&self) -> i32 {
        i32::MAX
    }
}

/// How the container drives one lifecycle bean (generated per type).
#[derive(Clone)]
pub struct LifecycleRegistration {
    pub(crate) smart: bool,
    pub(crate) phase: fn(&Instance) -> i32,
    pub(crate) auto: fn(&Instance) -> bool,
    pub(crate) start: fn(&Instance) -> Result<(), BoxError>,
    pub(crate) stop: fn(&Instance) -> Result<(), BoxError>,
    pub(crate) running: fn(&Instance) -> bool,
}

impl LifecycleRegistration {
    /// Registration for a `SmartLifecycle` bean of type `T`.
    pub fn smart<T: SmartLifecycle + 'static>() -> Self {
        LifecycleRegistration {
            smart: true,
            phase: |i| downcast::<T>(i).map_or(0, |t| t.get_phase()),
            auto: |i| downcast::<T>(i).is_some_and(|t| t.is_auto_startup()),
            start: |i| downcast::<T>(i).map_or(Ok(()), |t| t.start()),
            stop: |i| downcast::<T>(i).map_or(Ok(()), |t| t.stop()),
            running: |i| downcast::<T>(i).is_some_and(|t| t.is_running()),
        }
    }

    /// Registration for a plain `Lifecycle` bean (phase 0, started only by an explicit `start()`).
    pub fn plain<T: Lifecycle + 'static>() -> Self {
        LifecycleRegistration {
            smart: false,
            phase: |_| 0,
            auto: |_| false,
            start: |i| downcast::<T>(i).map_or(Ok(()), |t| t.start()),
            stop: |i| downcast::<T>(i).map_or(Ok(()), |t| t.stop()),
            running: |i| downcast::<T>(i).is_some_and(|t| t.is_running()),
        }
    }

    /// Attaches this registration to a bean definition.
    pub fn attach(self, def: &mut BeanDefinition) {
        def.set_extension(self);
    }

    pub(crate) fn of(def: &BeanDefinition) -> Option<LifecycleRegistration> {
        def.extension::<LifecycleRegistration>().cloned()
    }
}

/// Probe used by generated code: picks `SmartLifecycle`, then `Lifecycle`, else none.
pub struct LifecycleProbe<T: ?Sized>(PhantomData<fn() -> Box<T>>);

impl<T: ?Sized> LifecycleProbe<T> {
    /// New probe.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        LifecycleProbe(PhantomData)
    }
}

// Three-level autoref specialisation, called as `(&&&LifecycleProbe::<T>::new()).lifecycle()`.

/// `SmartLifecycle` detection (most specific).
pub trait SmartLifecycleSpecific {
    /// The registration.
    fn lifecycle(&self) -> Option<LifecycleRegistration>;
}
impl<T: SmartLifecycle + 'static> SmartLifecycleSpecific for &&LifecycleProbe<T> {
    fn lifecycle(&self) -> Option<LifecycleRegistration> {
        Some(LifecycleRegistration::smart::<T>())
    }
}
/// Plain `Lifecycle` detection.
pub trait LifecycleSpecific {
    /// The registration.
    fn lifecycle(&self) -> Option<LifecycleRegistration>;
}
impl<T: Lifecycle + 'static> LifecycleSpecific for &LifecycleProbe<T> {
    fn lifecycle(&self) -> Option<LifecycleRegistration> {
        Some(LifecycleRegistration::plain::<T>())
    }
}
/// Fallback: not a lifecycle bean.
pub trait LifecycleFallback {
    /// No registration.
    fn lifecycle(&self) -> Option<LifecycleRegistration> {
        None
    }
}
impl<T: ?Sized> LifecycleFallback for LifecycleProbe<T> {}

struct Member {
    name: String,
    inst: Instance,
    reg: LifecycleRegistration,
}

fn members(bf: &DefaultListableBeanFactory, only_created: bool) -> Result<Vec<Member>, BeansError> {
    let mut out = Vec::new();
    for name in bf.get_bean_definition_names() {
        let def = bf.get_bean_definition(&name)?;
        let Some(reg) = LifecycleRegistration::of(&def) else {
            continue;
        };
        if !def.is_singleton() {
            continue;
        }
        // Spring `getLifecycleBeans`: SmartLifecycle beans are always included (lazy ones are
        // created), plain Lifecycle beans only once they exist.
        if (only_created || !reg.smart) && !bf.contains_singleton(&name) {
            continue;
        }
        // Spring: lazy SmartLifecycle beans are still started on refresh (singleSmartLifecycleAutoStartupWithLazyInit).
        let inst = bf.get_bean_instance(&name)?;
        out.push(Member { name, inst, reg });
    }
    Ok(out)
}

/// Spring: `DefaultLifecycleProcessor#startBeans`. With `auto_only`, only auto-startup
/// `SmartLifecycle` beans are started (context refresh); otherwise all (explicit `start()`).
/// Dependencies of a bean are started before it, regardless of phase.
pub(crate) fn start_beans(
    bf: &DefaultListableBeanFactory,
    auto_only: bool,
) -> Result<(), BeansError> {
    let mut ms = members(bf, false)?;
    ms.sort_by_key(|m| (m.reg.phase)(&m.inst));
    let mut started = HashSet::new();
    for i in 0..ms.len() {
        let m = &ms[i];
        if !auto_only || (m.reg.smart && (m.reg.auto)(&m.inst)) {
            start_one(bf, &ms, i, &mut started, auto_only)?;
        }
    }
    Ok(())
}

/// Spring `DefaultLifecycleProcessor#doStart`: dependencies first; a dependency is started
/// unless this is an auto-startup pass and it is a non-auto-startup `SmartLifecycle`.
fn start_one(
    bf: &DefaultListableBeanFactory,
    ms: &[Member],
    i: usize,
    started: &mut HashSet<String>,
    auto_only: bool,
) -> Result<(), BeansError> {
    let m = &ms[i];
    if !started.insert(m.name.clone()) {
        return Ok(());
    }
    for (j, other) in ms.iter().enumerate() {
        if j != i && bf.get_dependent_beans(&other.name).contains(&m.name) {
            let eligible = !auto_only || !other.reg.smart || (other.reg.auto)(&other.inst);
            if eligible {
                start_one(bf, ms, j, started, auto_only)?;
            }
        }
    }
    if !(m.reg.running)(&m.inst) {
        (m.reg.start)(&m.inst).map_err(|e| {
            BeansError::IllegalState(format!(
                "ApplicationContextException: Failed to start bean '{}': {e}",
                m.name
            ))
        })?;
    }
    Ok(())
}

/// Spring: `DefaultLifecycleProcessor#stopBeans`: descending phase; dependents stop before the
/// beans they depend on. Errors are logged and returned, the rest still stop.
pub(crate) fn stop_beans(bf: &DefaultListableBeanFactory) -> Vec<BeansError> {
    let mut errors = Vec::new();
    let mut ms = match members(bf, true) {
        Ok(m) => m,
        Err(e) => return vec![e],
    };
    ms.sort_by_key(|m| std::cmp::Reverse((m.reg.phase)(&m.inst)));
    let mut stopped = HashSet::new();
    for i in 0..ms.len() {
        stop_one(bf, &ms, i, &mut stopped, &mut errors);
    }
    errors
}

fn stop_one(
    bf: &DefaultListableBeanFactory,
    ms: &[Member],
    i: usize,
    stopped: &mut HashSet<String>,
    errors: &mut Vec<BeansError>,
) {
    let m = &ms[i];
    if !stopped.insert(m.name.clone()) {
        return;
    }
    for d in bf.get_dependent_beans(&m.name) {
        if let Some(j) = ms.iter().position(|x| x.name == d) {
            stop_one(bf, ms, j, stopped, errors);
        }
    }
    if (m.reg.running)(&m.inst) {
        if let Err(e) = (m.reg.stop)(&m.inst) {
            log::warn!("Failed to stop bean '{}': {e}", m.name);
            errors.push(BeansError::IllegalState(format!(
                "Failed to stop bean '{}': {e}",
                m.name
            )));
        }
    }
}

/// Whether any lifecycle bean is running. Spring: `DefaultLifecycleProcessor#isRunning`.
pub(crate) fn any_running(bf: &DefaultListableBeanFactory) -> bool {
    members(bf, true)
        .map(|ms| ms.iter().any(|m| (m.reg.running)(&m.inst)))
        .unwrap_or(false)
}
