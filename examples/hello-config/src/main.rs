//! hello-config: `application.yml` + `application-dev.yml`, `#[value]`, `#[profile]`,
//! `#[configuration_properties]` and `#[event_listener]`. The Spring Boot equivalent is an app
//! with `@Value`, `@Profile("dev")`, `@ConfigurationProperties(prefix = "app")` and
//! `@EventListener(ContextRefreshedEvent.class)`.
//!
//! Run: `cargo run -p hello-config` (default profile) or
//! `cargo run -p hello-config -- --spring.profiles.active=dev` (also
//! `ULTRAFAST_PROFILES_ACTIVE=dev`).
//!
//! `plugin` shows every extension point a later crate uses without editing the frozen
//! container crates (see `crates/ultrafast-context/DESIGN.md`, section 7).

use std::sync::Arc;
use std::sync::Mutex;

use ultrafast::context::{ApplicationContext, ContextClosedEvent, ContextRefreshedEvent};
use ultrafast::{application, component, configuration_properties, service};

pub mod plugin;

/// Spring Boot: `@ConfigurationProperties(prefix = "app")`.
#[configuration_properties(prefix = "app")]
#[derive(Debug)]
pub struct AppProperties {
    pub name: String,
    pub greeting: String,
    pub max_users: u32,
    pub features: Vec<String>,
}

/// Spring: `@Service` with `@Value` fields.
#[service]
pub struct ServerInfo {
    #[value("${server.port}")]
    port: u16,
    #[value("${app.motto:keep it simple}")]
    motto: String,
}

/// Spring: a `@Profile("dev")` component, only registered when `dev` is active.
#[component]
#[ultrafast::profile("dev")]
pub struct DevTools;

/// Spring: a `@Profile("!dev")` component.
#[component]
#[ultrafast::profile("!dev")]
pub struct ProdHardening;

/// Prints the startup report from a `ContextRefreshedEvent` listener.
#[component]
pub struct StartupReport {
    props: Arc<AppProperties>,
    server: Arc<ServerInfo>,
    dev_tools: Option<Arc<DevTools>>,
    hardening: Option<Arc<ProdHardening>>,
    greeters: Vec<Arc<dyn plugin::Greeter>>,
    #[default]
    lines: Mutex<Vec<String>>,
}

#[component]
impl StartupReport {
    #[event_listener]
    fn on_refresh(&self, e: &ContextRefreshedEvent) {
        let env = e.application_context.get_environment();
        let profiles = env.get_active_profiles().unwrap_or_default();
        let profiles = if profiles.is_empty() {
            "default".to_string()
        } else {
            profiles.join(",")
        };
        let mut out = self.lines.lock().unwrap();
        out.push(format!("app: {} (profiles: {profiles})", self.props.name));
        out.push(format!("server.port: {}", self.server.port));
        out.push(format!("motto: {}", self.server.motto));
        out.push(format!(
            "{} (max users {}, features {})",
            self.props.greeting,
            self.props.max_users,
            self.props.features.join("+")
        ));
        out.push(format!(
            "dev tools: {}, prod hardening: {}",
            on_off(self.dev_tools.is_some()),
            on_off(self.hardening.is_some())
        ));
        for g in &self.greeters {
            out.push(g.greet(&self.props.name));
        }
        for l in out.iter() {
            println!("{l}");
        }
    }

    #[event_listener]
    fn on_close(&self, _e: &ContextClosedEvent) {
        println!("context closed");
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

#[application]
pub struct HelloConfig;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = match ultrafast::context::environment_for::<HelloConfig, _, _>(args).build() {
        Ok(env) => env,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let ctx = match ApplicationContext::builder()
        .environment(env)
        .application::<HelloConfig>()
        .refresh()
    {
        Ok(ctx) => ctx,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    ctx.get_bean::<plugin::Server>()
        .expect("server bean")
        .report();
    ctx.close();
}
