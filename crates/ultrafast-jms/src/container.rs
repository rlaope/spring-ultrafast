//! The auto-registered lifecycle bean that runs `#[jms_listener]` methods. Spring Boot:
//! `JmsAnnotationDrivenConfiguration` + `JmsListenerEndpointRegistry` (a `SmartLifecycle`).
//!
//! It is inert unless a bean carries `#[jms_listener]` methods: a post processor removes the
//! definition otherwise.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;
use ultrafast_context::core::BoxError;
use ultrafast_context::{
    ApplicationContext, BeanDefinition, InitializerRegistration, Lifecycle, LifecycleRegistration,
    SmartLifecycle, StandardEnvironment,
};

use crate::amqp::AmqpBroker;
use crate::broker::Broker;
use crate::error::JmsError;
use crate::listener::{
    AckMode, ErrorHandler, JmsListenerBean, ListenerContainer, LoggingErrorHandler,
    MessagingListenerAdapter,
};
use crate::message::Destination;

/// Bean name of the registry.
pub const LISTENER_REGISTRY_BEAN_NAME: &str = "jmsListenerEndpointRegistry";

/// Property: the AMQP URI, e.g. `amqp://guest:guest@127.0.0.1:5672/%2f`. Without it the
/// registry uses a bean providing `dyn Broker`.
pub const URL_PROPERTY: &str = "ultrafast.jms.url";
/// Property: `false` turns the listener infrastructure off.
pub const ENABLED_PROPERTY: &str = "ultrafast.jms.enabled";

struct Running {
    shutdown: oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
}

/// Spring: `JmsListenerEndpointRegistry`.
pub struct ListenerRegistry {
    ctx: ApplicationContext,
    env: Arc<StandardEnvironment>,
    state: Mutex<Option<Running>>,
}

impl ListenerRegistry {
    fn new(ctx: ApplicationContext, env: Arc<StandardEnvironment>) -> Self {
        ListenerRegistry {
            ctx,
            env,
            state: Mutex::new(None),
        }
    }
}

fn setup(
    ctx: &ApplicationContext,
    env: &StandardEnvironment,
    broker: Arc<dyn Broker>,
) -> Result<Vec<ListenerContainer>, JmsError> {
    let handler: Arc<dyn ErrorHandler> = ctx
        .get_beans_of_type::<dyn ErrorHandler>()
        .ok()
        .and_then(|v| v.into_iter().next())
        .map(|(_, h)| h)
        .unwrap_or_else(|| Arc::new(LoggingErrorHandler));
    let beans = ctx
        .get_beans_of_type::<dyn JmsListenerBean>()
        .map_err(|e| JmsError::IllegalState(e.to_string()))?;
    let mut out = Vec::new();
    for (_, bean) in beans {
        for ep in bean.jms_listener_endpoints() {
            let name = env
                .resolve_required_placeholders(&ep.destination)
                .map_err(|e| JmsError::IllegalArgument(e.to_string()))?;
            let adapter = MessagingListenerAdapter::new(broker.clone(), ep.invoke.clone());
            let mut c =
                ListenerContainer::new(broker.clone(), Destination::queue(name), Arc::new(adapter));
            c.set_error_handler(handler.clone());
            if let Some(v) = &ep.concurrency {
                let v = env
                    .resolve_required_placeholders(v)
                    .unwrap_or_else(|_| v.clone());
                c.set_concurrency(&v)?;
            }
            if let Some(v) = &ep.ack {
                c.set_ack_mode(AckMode::parse(v)?);
            }
            if let Some(v) = &ep.selector {
                c.set_message_selector(v);
            }
            out.push(c);
        }
    }
    Ok(out)
}

async fn run(
    ctx: ApplicationContext,
    env: Arc<StandardEnvironment>,
    ready: std::sync::mpsc::Sender<Result<usize, String>>,
    mut rx: oneshot::Receiver<()>,
) {
    let (broker, amqp): (Arc<dyn Broker>, Option<Arc<AmqpBroker>>) =
        match env.get_property(URL_PROPERTY).ok().flatten() {
            Some(url) => match AmqpBroker::connect(&url).await {
                Ok(b) => {
                    let b = Arc::new(b);
                    (b.clone(), Some(b))
                }
                Err(e) => {
                    let _ = ready.send(Err(e.to_string()));
                    return;
                }
            },
            None => match ctx
                .get_beans_of_type::<dyn Broker>()
                .ok()
                .and_then(|v| v.into_iter().next())
            {
                Some((_, b)) => (b, None),
                None => {
                    let _ = ready.send(Err(format!(
                    "no JMS broker: set '{URL_PROPERTY}' or register a bean providing `dyn Broker`"
                )));
                    return;
                }
            },
        };
    let containers = match setup(&ctx, &env, broker) {
        Ok(c) => c,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    for c in &containers {
        c.start();
    }
    let _ = ready.send(Ok(containers.len()));
    let _ = (&mut rx).await;
    for c in &containers {
        c.stop().await;
    }
    if let Some(b) = amqp {
        let _ = b.close().await;
    }
}

impl Lifecycle for ListenerRegistry {
    fn start(&self) -> Result<(), BoxError> {
        let mut state = self.state.lock().map_err(|e| e.to_string())?;
        if state.is_some() {
            return Ok(());
        }
        let ctx = self.ctx.clone();
        let env = self.env.clone();
        let (tx, rx) = oneshot::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<usize, String>>();
        // Own thread and runtime, like the web server: works from sync or async refresh.
        std::thread::Builder::new()
            .name("ultrafast-jms".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt.block_on(run(ctx, env, ready_tx, rx)),
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("cannot start runtime: {e}")));
                    }
                }
                let _ = done_tx.send(());
            })?;
        match ready_rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(n)) => {
                eprintln!("ultrafast-jms: started {n} listener container(s)");
                *state = Some(Running {
                    shutdown: tx,
                    done: done_rx,
                });
                Ok(())
            }
            Ok(Err(e)) => Err(format!("JMS listener containers failed to start: {e}").into()),
            Err(e) => Err(format!("JMS listener containers did not start: {e}").into()),
        }
    }

    fn stop(&self) -> Result<(), BoxError> {
        let running = self.state.lock().map_err(|e| e.to_string())?.take();
        if let Some(r) = running {
            let _ = r.shutdown.send(());
            let _ = r.done.recv_timeout(Duration::from_secs(60));
        }
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.state.lock().map(|s| s.is_some()).unwrap_or(false)
    }
}

impl SmartLifecycle for ListenerRegistry {
    fn get_phase(&self) -> i32 {
        i32::MAX - 2048
    }
}

fn enabled(env: &StandardEnvironment) -> bool {
    !env.get_property(ENABLED_PROPERTY)
        .ok()
        .flatten()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("false"))
}

fn install(
    b: &mut ultrafast_context::ApplicationContextBuilder,
) -> Result<(), ultrafast_context::ContextError> {
    if !enabled(&b.get_environment()) {
        return Ok(());
    }
    let mut def = BeanDefinition::builder::<ListenerRegistry>(LISTENER_REGISTRY_BEAN_NAME)
        .factory(|bf| {
            let ctx = bf.inject::<ApplicationContext>(None, None)?;
            let env = bf.inject::<StandardEnvironment>(None, None)?;
            Ok(Arc::new(ListenerRegistry::new((*ctx).clone(), env)))
        })
        .stereotype("jms_listener_registry")
        .build();
    LifecycleRegistration::smart::<ListenerRegistry>().attach(&mut def);
    let taken = std::mem::take(b);
    *b = taken
        .register_definition(def)
        .bean_factory_post_processor(Arc::new(DropRegistryWithoutListeners));
    Ok(())
}

/// Removes the registry definition when no bean has `#[jms_listener]` methods, so apps that
/// merely link this crate open no connection and keep their bean list.
struct DropRegistryWithoutListeners;

impl ultrafast_context::beans::BeanFactoryPostProcessor for DropRegistryWithoutListeners {
    fn post_process_bean_factory(
        &self,
        bf: &ultrafast_context::beans::DefaultListableBeanFactory,
    ) -> Result<(), ultrafast_context::beans::BeansError> {
        if bf
            .get_bean_names_for_type::<dyn JmsListenerBean>()
            .is_empty()
            && bf.contains_bean_definition(LISTENER_REGISTRY_BEAN_NAME)
        {
            bf.remove_bean_definition(LISTENER_REGISTRY_BEAN_NAME)?;
        }
        Ok(())
    }
}

ultrafast_context::__private::inventory::submit! {
    InitializerRegistration { order: 110, name: "ultrafast-jms", init: install }
}
