// `OrderService` needs a `PaymentGateway`, but no bean of that crate-local type exists.
use std::sync::Arc;

use ultrafast_macros::{application, service};

pub struct PaymentGateway;

#[service]
pub struct OrderService {
    pub gateway: Arc<PaymentGateway>,
}

#[application]
pub struct App;

fn main() {}
