//! Extension-point template for crates built on the frozen container (web, tx, messaging, ...).
//!
//! Everything here lives OUTSIDE `ultrafast-core/-beans/-context/-macros` and uses only their
//! public API:
//!
//! 1. A crate-owned stereotype macro (`#[greeter]` from `hello-config-macros`) that expands to
//!    `#[component(provides(dyn Greeter), stereotype = "greeter")]`.
//! 2. Discovery of every bean with a marker trait / stereotype:
//!    `get_beans_of_type::<dyn Greeter>()` and `get_bean_names_for_annotation("greeter")`.
//! 3. Lifecycle hooks: `SmartLifecycle` for start-on-refresh / stop-on-close (a server), and
//!    `#[event_listener]` on `ContextRefreshedEvent` / `ContextClosedEvent`.
//! 4. Reading `Environment` properties: inject `Arc<StandardEnvironment>` or use `#[value]`.
//! 5. Contributing a `BeanPostProcessor` and infrastructure beans from an
//!    `InitializerRegistration` (runs for every scanning context, before components register).

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hello_config_macros::greeter;
use ultrafast::component;
use ultrafast::context::beans::Instance;
use ultrafast::context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, BeanPostProcessor, BeansError,
    ContextError, ContextRefreshedEvent, InitializerRegistration, Lifecycle, SmartLifecycle,
    StandardEnvironment,
};
use ultrafast::core::BoxError;

/// The marker trait of the plugin's beans (cf. `Routes` for a web crate).
pub trait Greeter: Send + Sync {
    fn greet(&self, app: &str) -> String;
}

// --------------------------------------------------------------- 1. crate-owned stereotype

#[greeter]
pub struct FriendlyGreeter {
    #[value("${app.greeting}")]
    greeting: String,
}

impl Greeter for FriendlyGreeter {
    fn greet(&self, app: &str) -> String {
        format!("greeter: {}, {app}!", self.greeting)
    }
}

#[greeter(name = "formalGreeter")]
#[ultrafast::order(-1)]
pub struct FormalGreeter;

impl Greeter for FormalGreeter {
    fn greet(&self, app: &str) -> String {
        format!("greeter: Good day from {app}.")
    }
}

// ------------------------------------ 3 + 4. lifecycle (SmartLifecycle) reading the Environment

/// A "server" the plugin starts on refresh and stops on close (cf. an HTTP server in a web
/// crate). It reads `server.port` from the injected `Environment` and discovers every
/// `#[greeter]` bean through the context.
#[component]
pub struct Server {
    env: Arc<StandardEnvironment>,
    ctx: Arc<ApplicationContext>,
    #[default]
    running: AtomicBool,
    #[default]
    started_with: Mutex<Option<(u16, usize, Vec<String>)>>,
    #[default]
    refreshed_seen: AtomicUsize,
}

impl Lifecycle for Server {
    fn start(&self) -> Result<(), BoxError> {
        let port = self
            .env
            .get_required_property_as::<u16>("server.port")
            .map_err(|e| e.to_string())?;
        // 2. discovery by marker trait (ordered) and by stereotype name.
        let greeters = self.ctx.get_beans_of_type::<dyn Greeter>()?;
        let mut names = self.ctx.get_bean_names_for_annotation("greeter");
        names.sort();
        *self.started_with.lock().unwrap() = Some((port, greeters.len(), names));
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), BoxError> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl SmartLifecycle for Server {
    fn get_phase(&self) -> i32 {
        i32::MAX - 1
    }
}

#[component]
impl Server {
    /// 3. an event hook on the same bean.
    #[event_listener]
    fn refreshed(&self, _e: &ContextRefreshedEvent) {
        self.refreshed_seen.fetch_add(1, Ordering::SeqCst);
    }

    pub fn report(&self) {
        let (port, n, names) = self
            .started_with
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default();
        println!(
            "plugin server: running={} port={port} greeters={n} [{}] post-processed={} refreshed-events={}",
            self.is_running(),
            names.join(","),
            POST_PROCESSED.load(Ordering::SeqCst),
            self.refreshed_seen.load(Ordering::SeqCst),
        );
    }
}

// ------------------------------------------ 5. BeanPostProcessor contributed by an initializer

static POST_PROCESSED: AtomicUsize = AtomicUsize::new(0);

/// Counts every `#[greeter]` bean it sees (cf. a tx crate wrapping `#[transactional]` beans).
pub struct GreeterPostProcessor;

impl BeanPostProcessor for GreeterPostProcessor {
    fn post_process_after_initialization(
        &self,
        bean: Instance,
        _name: &str,
        def: &BeanDefinition,
    ) -> Result<Instance, BeansError> {
        if def.stereotypes.contains(&"greeter") {
            POST_PROCESSED.fetch_add(1, Ordering::SeqCst);
        }
        Ok(bean)
    }
}

fn install_plugin(b: &mut ApplicationContextBuilder) -> Result<(), ContextError> {
    // Same effect as `builder.bean_post_processor(..)`; builders are moved, so an initializer
    // that only has `&mut` uses `std::mem::take`.
    let taken = std::mem::take(b);
    *b = taken.bean_post_processor(Arc::new(GreeterPostProcessor));
    // An initializer may read (or add to) the environment before components are registered.
    let env = b.get_environment();
    if env.get_property("plugin.disabled").ok().flatten().is_some() {
        return Err(ContextError::ApplicationContext(
            "plugin disabled by plugin.disabled".into(),
        ));
    }
    Ok(())
}

ultrafast::context::__private::inventory::submit! {
    InitializerRegistration { order: 0, name: "hello-config-plugin", init: install_plugin }
}
