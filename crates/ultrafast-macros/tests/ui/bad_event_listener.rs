// `#[event_listener]` must take the event by shared reference.
use ultrafast_macros::component;

pub struct MyEvent;

#[component]
pub struct Listener;

#[component]
impl Listener {
    #[event_listener]
    fn on(&self, event: MyEvent) {
        let _ = event;
    }
}

fn main() {}
