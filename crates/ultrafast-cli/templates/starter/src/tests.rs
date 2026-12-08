use ultrafast::{
    context::{ApplicationContext, environment_for},
    webmvc::{Request, build_dispatcher, web::HttpStatus},
};

use super::Starter;

#[tokio::test]
async fn hello_route_uses_application_config() {
    // Use the real application and MVC dispatcher without binding a port.
    let env = environment_for::<Starter, _, _>(["--spring.main.web-application-type=none"])
        .ignore_system_environment()
        .build()
        .unwrap();
    let context = ApplicationContext::builder()
        .environment(env)
        .application::<Starter>()
        .refresh_async()
        .await
        .unwrap();
    let dispatcher = build_dispatcher(&context, &context.get_environment()).unwrap();
    let response = dispatcher.dispatch(Request::get("/hello")).await;
    assert_eq!(response.status(), HttpStatus::OK);
    assert_eq!(response.body().as_ref(), b"Hello from Ultrafast!");
}
