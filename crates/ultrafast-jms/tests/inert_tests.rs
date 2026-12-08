//! The registry is inert in an app without `#[jms_listener]` (wave note 3): no broker is
//! needed, no connection is opened and the bean does not exist.
use ultrafast_context::{ApplicationContext, StandardEnvironment};

#[test]
fn registry_is_inert_without_listeners() {
    let ctx = ApplicationContext::builder()
        .environment(StandardEnvironment::new())
        .scan(module_path!())
        .refresh()
        .expect("refresh must succeed without a broker");
    assert!(
        ctx.get_bean_named::<ultrafast_jms::ListenerRegistry>(
            ultrafast_jms::LISTENER_REGISTRY_BEAN_NAME
        )
        .is_err()
    );
}
