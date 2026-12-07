// `#[value]` outside a component field or `#[bean]` parameter is rejected.
use ultrafast_macros::value;

#[value("${x}")]
pub struct NotAField;

fn main() {}
