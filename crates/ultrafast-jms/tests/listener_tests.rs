//! Listener containers (DefaultMessageListenerContainerTests semantics), the
//! `#[jms_listener]` macro end to end, and the inert registry.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use ultrafast_context::{ApplicationContext, StandardEnvironment};
use ultrafast_jms::listener::AckMode;
use ultrafast_jms::{
    AmqpBroker, Broker, Destination, ErrorHandler, InMemoryBroker, JmsError, JmsMessage,
    ListenerContainer, MessageListener, MessagingTemplate, jms_listeners,
};

fn name(p: &str) -> String {
    use std::sync::atomic::AtomicU64;
    static N: AtomicU64 = AtomicU64::new(0);
    format!(
        "{p}-{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

#[derive(Default)]
struct Collect {
    seen: Mutex<Vec<String>>,
    calls: AtomicUsize,
    fail_first: bool,
}

#[async_trait]
impl MessageListener for Collect {
    async fn on_message(&self, m: JmsMessage) -> Result<(), JmsError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_first && n == 0 {
            return Err(JmsError::Jms("boom".into()));
        }
        self.seen
            .lock()
            .unwrap()
            .push(m.get_text().unwrap_or("").to_string());
        Ok(())
    }
}

struct Errors(AtomicUsize);
impl ErrorHandler for Errors {
    fn handle_error(&self, _: &JmsError) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

async fn wait_for(f: impl Fn() -> bool) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

async fn run_container(broker: Arc<dyn Broker>) {
    let d = Destination::queue(name("c"));
    let l = Arc::new(Collect::default());
    let mut c = ListenerContainer::new(broker.clone(), d.clone(), l.clone());
    c.set_receive_timeout(Duration::from_millis(100));
    c.start();
    assert!(c.is_running());
    broker.send(&d, &JmsMessage::text("one")).await.unwrap();
    broker.send(&d, &JmsMessage::text("two")).await.unwrap();
    assert!(wait_for(|| l.seen.lock().unwrap().len() == 2).await);
    c.stop().await;
    assert!(!c.is_running());
}

#[tokio::test]
async fn default_message_listener_container_tests__stop_and_restart() {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let d = Destination::queue(name("r"));
    let l = Arc::new(Collect::default());
    let mut c = ListenerContainer::new(broker.clone(), d.clone(), l.clone());
    c.set_receive_timeout(Duration::from_millis(50));
    c.start();
    c.stop().await;
    broker.send(&d, &JmsMessage::text("later")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        l.seen.lock().unwrap().is_empty(),
        "a stopped container consumes nothing"
    );
    c.start();
    assert!(wait_for(|| l.seen.lock().unwrap().len() == 1).await);
    c.stop().await;
}

#[tokio::test]
async fn default_message_listener_container_tests__stop_with_callback_and_restart() {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let l = Arc::new(Collect::default());
    let c = ListenerContainer::new(broker, Destination::queue(name("cb")), l);
    c.start();
    let done = Arc::new(AtomicUsize::new(0));
    let d2 = done.clone();
    c.stop_with_callback(move || {
        d2.fetch_add(1, Ordering::SeqCst);
    })
    .await;
    assert_eq!(done.load(Ordering::SeqCst), 1);
    c.start();
    assert!(c.is_running());
    c.stop().await;
}

#[tokio::test]
async fn default_message_listener_container_tests__stop_callback_is_invoked_even_if_container_is_not_running()
 {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let c = ListenerContainer::new(
        broker,
        Destination::queue(name("nr")),
        Arc::new(Collect::default()),
    );
    let done = Arc::new(AtomicUsize::new(0));
    let d2 = done.clone();
    c.stop_with_callback(move || {
        d2.fetch_add(1, Ordering::SeqCst);
    })
    .await;
    assert_eq!(done.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrency_bounds_are_validated() {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let mut c = ListenerContainer::new(
        broker,
        Destination::queue("q"),
        Arc::new(Collect::default()),
    );
    assert!(c.set_concurrency("0").is_err());
    assert!(c.set_concurrency("4-2").is_err());
    assert!(c.set_concurrency("x").is_err());
    assert!(c.set_concurrency("1-4").is_ok());
}

#[tokio::test]
async fn container_delivers_in_memory() {
    run_container(Arc::new(InMemoryBroker::new())).await;
}

#[tokio::test]
#[ignore = "needs RabbitMQ: set AMQP_ADDR, run with --include-ignored"]
async fn container_delivers_over_rabbitmq() {
    let addr = std::env::var("AMQP_ADDR").unwrap_or_else(|_| "amqp://127.0.0.1:5672/%2f".into());
    run_container(Arc::new(
        AmqpBroker::connect(&addr)
            .await
            .expect("RabbitMQ must be running"),
    ))
    .await;
}

#[tokio::test]
async fn container_client_ack_redelivers_after_failure_and_reports_error() {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let d = Destination::queue(name("ack"));
    let l = Arc::new(Collect {
        fail_first: true,
        ..Default::default()
    });
    let errors = Arc::new(Errors(AtomicUsize::new(0)));
    let mut c = ListenerContainer::new(broker.clone(), d.clone(), l.clone());
    c.set_ack_mode(AckMode::Client);
    c.set_error_handler(errors.clone());
    c.set_receive_timeout(Duration::from_millis(50));
    c.start();
    broker.send(&d, &JmsMessage::text("m")).await.unwrap();
    assert!(wait_for(|| l.seen.lock().unwrap().len() == 1).await);
    assert_eq!(errors.0.load(Ordering::SeqCst), 1);
    c.stop().await;
}

#[tokio::test]
async fn container_auto_ack_drops_failed_message() {
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let d = Destination::queue(name("auto"));
    let l = Arc::new(Collect {
        fail_first: true,
        ..Default::default()
    });
    let mut c = ListenerContainer::new(broker.clone(), d.clone(), l.clone());
    c.set_error_handler(Arc::new(Errors(AtomicUsize::new(0))));
    c.set_receive_timeout(Duration::from_millis(50));
    c.start();
    broker.send(&d, &JmsMessage::text("lost")).await.unwrap();
    assert!(wait_for(|| l.calls.load(Ordering::SeqCst) == 1).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(l.calls.load(Ordering::SeqCst), 1);
    c.stop().await;
}

#[tokio::test]
async fn container_concurrency_scales_up() {
    struct Slow(AtomicUsize, AtomicUsize);
    #[async_trait]
    impl MessageListener for Slow {
        async fn on_message(&self, _: JmsMessage) -> Result<(), JmsError> {
            let now = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            self.1.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(150)).await;
            self.0.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let broker: Arc<dyn Broker> = Arc::new(InMemoryBroker::new());
    let d = Destination::queue(name("conc"));
    let l = Arc::new(Slow(AtomicUsize::new(0), AtomicUsize::new(0)));
    let mut c = ListenerContainer::new(broker.clone(), d.clone(), l.clone());
    c.set_concurrency("1-4").unwrap();
    c.set_receive_timeout(Duration::from_millis(50));
    c.start();
    for i in 0..8 {
        broker
            .send(&d, &JmsMessage::text(format!("m{i}")))
            .await
            .unwrap();
    }
    assert!(
        wait_for(|| l.1.load(Ordering::SeqCst) >= 2).await,
        "more than one consumer ran"
    );
    assert!(l.1.load(Ordering::SeqCst) <= 4);
    c.stop().await;
}

// ---- #[jms_listener] ----

#[derive(Debug, Serialize, Deserialize)]
struct Order {
    id: u32,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Receipt {
    id: u32,
}

static SEEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

#[jms_listeners]
pub struct Orders;

#[jms_listeners]
impl Orders {
    #[jms_listener(destination = "${orders.queue}", concurrency = "1-2", ack = "client")]
    async fn on_order(&self, #[payload] order: Order) -> Option<Receipt> {
        SEEN.lock().unwrap().push(order.id);
        Some(Receipt { id: order.id })
    }
}

#[test]
fn macro_listener_runs_and_replies_through_the_registry() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let broker = Arc::new(InMemoryBroker::new());
    let queue = name("orders");
    let env = StandardEnvironment::new();
    env.property_sources().add_first(
        ultrafast_context::MapPropertySource::new("test")
            .with_property("orders.queue", queue.as_str()),
    );
    let ctx = ApplicationContext::builder()
        .environment(env)
        .scan(module_path!())
        .register_definition(
            ultrafast_context::BeanDefinition::builder::<InMemoryBroker>("broker")
                .factory({
                    let b = broker.clone();
                    move |_| Ok(b.clone())
                })
                .provides::<dyn Broker>(|b| b)
                .build(),
        )
        .refresh()
        .expect("context refresh");
    rt.block_on(async {
        let mut t = MessagingTemplate::new(broker.clone());
        t.set_receive_timeout(Duration::from_secs(5));
        let r: Option<Receipt> = t
            .convert_send_and_receive(&Destination::queue(&queue), &Order { id: 42 })
            .await
            .unwrap();
        assert_eq!(r, Some(Receipt { id: 42 }));
    });
    assert_eq!(*SEEN.lock().unwrap(), vec![42]);
    drop(ctx);
}
