// A valid graph: primary breaks the ambiguity, a qualifier selects by name, an ObjectProvider
// edge breaks the A <-> B cycle, and the context starts.
use std::sync::Arc;

use ultrafast_context::{ApplicationContext, ObjectProvider};
use ultrafast_macros::{application, component, configuration, primary, qualifier, service};

pub trait Notifier: Send + Sync {
    fn channel(&self) -> &'static str;
}

#[component(provides(dyn Notifier))]
#[primary]
pub struct EmailNotifier;
impl Notifier for EmailNotifier {
    fn channel(&self) -> &'static str {
        "email"
    }
}

#[component("sms", provides(dyn Notifier))]
pub struct SmsNotifier;
impl Notifier for SmsNotifier {
    fn channel(&self) -> &'static str {
        "sms"
    }
}

#[service]
pub struct AlertService {
    pub notifier: Arc<dyn Notifier>,
    #[qualifier("sms")]
    pub sms: Arc<dyn Notifier>,
}

#[component]
pub struct A {
    pub b: Arc<B>,
}

#[component]
pub struct B {
    pub a: ObjectProvider<A>,
}

pub struct Clock(pub u64);

#[configuration]
pub struct Config;

#[configuration]
impl Config {
    #[bean]
    fn clock(&self) -> Clock {
        Clock(7)
    }
}

#[application]
pub struct App;

fn main() {
    let ctx = ApplicationContext::builder().application::<App>().refresh().unwrap();
    let alerts = ctx.get_bean::<AlertService>().unwrap();
    assert_eq!(alerts.notifier.channel(), "email");
    assert_eq!(alerts.sms.channel(), "sms");
    let b = ctx.get_bean::<B>().unwrap();
    assert!(Arc::ptr_eq(&b.a.get_object().unwrap().b, &b));
    assert_eq!(ctx.get_bean::<Clock>().unwrap().0, 7);
    ctx.close();
}
