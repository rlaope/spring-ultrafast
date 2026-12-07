// `#[bean]` outside a `#[configuration] impl` block is rejected.
use ultrafast_macros::bean;

pub struct Clock;

#[bean]
pub fn clock() -> Clock {
    Clock
}

fn main() {}
