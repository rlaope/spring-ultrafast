// Two beans implement `Notifier` and none is `#[primary]`: the injection point is ambiguous.
use std::sync::Arc;

use ultrafast_macros::{application, component, service};

pub trait Notifier: Send + Sync {}

#[component(provides(dyn Notifier))]
pub struct EmailNotifier;
impl Notifier for EmailNotifier {}

#[component(provides(dyn Notifier))]
pub struct SmsNotifier;
impl Notifier for SmsNotifier {}

#[service]
pub struct AlertService {
    pub notifier: Arc<dyn Notifier>,
}

#[application]
pub struct App;

fn main() {}
