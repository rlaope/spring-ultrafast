use base64::{Engine, engine::general_purpose::STANDARD};
use ultrafast_boot::{BootEnvironment, Plan, Source, SpringApplication, WebApplication};
use ultrafast_security::{FilterChainProxy, SecurityContextHolder, boot};
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::{Request, Response};

#[tokio::test]
async fn boot_security_bean_applies_configured_users_and_roles() {
    let plan = boot::register(Plan::new().web(WebApplication::Servlet));
    let environment = BootEnvironment::new().source(
        Source::CommandLine,
        [
            ("spring.main.banner-mode", "off"),
            ("spring.security.user.name", "alice"),
            ("spring.security.user.password", "fixture-password"),
            ("spring.security.user.roles", "USER,OPS"),
        ],
    );
    let application = SpringApplication::new(plan)
        .environment(environment)
        .run()
        .await
        .unwrap();
    let filter = application.get_bean::<FilterChainProxy>().unwrap();
    let mut headers = HttpHeaders::new();
    headers.set(
        "Authorization",
        format!("Basic {}", STANDARD.encode("alice:fixture-password")),
    );
    let req = Request::new(HttpMethod::GET, "/private", headers, Default::default());
    let response = filter
        .handle(req, |_| async {
            let user = SecurityContextHolder::authentication().unwrap();
            assert!(user.has_authority("ROLE_OPS"));
            let mut response = Response::new();
            response.set_body(user.name().to_owned());
            response
        })
        .await;
    assert_eq!(response.status().value(), 200);
    assert_eq!(response.body_text(), "alice");
    application.close_async().await;
}

#[test]
fn unsupported_resource_server_configuration_fails_boot_preflight_at_origin() {
    use ultrafast_context::DefaultListableBeanFactory;
    let plan = boot::register_at(
        Plan::new().web(WebApplication::Servlet),
        "src/main/resources/application.properties",
        12,
    );
    let environment = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [(
                "spring.security.oauth2.resourceserver.jwt.issuer-uri",
                "https://issuer.example",
            )],
        )
        .build()
        .unwrap();
    let factory = DefaultListableBeanFactory::new();
    let message = plan
        .evaluate_build(&environment, &factory)
        .unwrap_err()
        .to_string();
    assert!(message.starts_with(
        "UF0100 unsupported security option spring.security.oauth2.resourceserver.jwt.issuer-uri"
    ));
    assert!(message.contains(" at src/main/resources/application.properties:12\n"));
    assert!(message.contains("issues/new?template=unsupported-api.yml"));
    assert_eq!(factory.get_bean_definition_count(), 0);
}
