// Two beans of one type that are profile-exclusive are not an ambiguity at compile time; the
// active profile decides at startup. `#[value]` fields are not graph edges.
use std::sync::Arc;

use ultrafast_context::{ApplicationContext, MapPropertySource, StandardEnvironment};
use ultrafast_macros::{application, component, profile, service};

pub trait Store: Send + Sync {
    fn kind(&self) -> &'static str;
}

#[component(provides(dyn Store))]
#[profile("dev")]
pub struct MemoryStore;
impl Store for MemoryStore {
    fn kind(&self) -> &'static str {
        "memory"
    }
}

#[component(provides(dyn Store))]
#[profile("!dev")]
pub struct DiskStore;
impl Store for DiskStore {
    fn kind(&self) -> &'static str {
        "disk"
    }
}

#[service]
pub struct App {
    pub store: Arc<dyn Store>,
    #[value("${app.name:demo}")]
    pub name: String,
}

#[application]
pub struct Main;

fn main() {
    let env = StandardEnvironment::empty();
    env.set_active_profiles(&["dev"]).unwrap();
    env.property_sources()
        .add_first(MapPropertySource::new("p").with_property("app.name", "ui"));
    let ctx = ApplicationContext::builder()
        .environment(env)
        .application::<Main>()
        .refresh()
        .unwrap();
    let app = ctx.get_bean::<App>().unwrap();
    assert_eq!(app.store.kind(), "memory");
    assert_eq!(app.name, "ui");
}
