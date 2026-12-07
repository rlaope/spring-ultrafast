// A -> B -> A through constructor (field) injection: a dependency cycle.
use std::sync::Arc;

use ultrafast_macros::{application, component};

#[component]
pub struct A {
    pub b: Arc<B>,
}

#[component]
pub struct B {
    pub a: Arc<A>,
}

#[application]
pub struct App;

fn main() {}
