use ultrafast_boot::{
    BootEnvironment, Plan, Source, WebApplication,
    messages::{self, MessageResources},
};
use ultrafast_context::{BeanDefinition, DefaultListableBeanFactory, StandardEnvironment};
use ultrafast_thymeleaf::{Resources, spring};
use ultrafast_webmvc::{
    ModelAndView, Request, ViewResolver,
    web::{HttpHeaders, HttpMethod},
};

#[test]
fn boot_plan_registers_the_mvc_resolver_with_properties_and_messages() {
    let plan = messages::register(
        Plan::new()
            .web(WebApplication::Servlet)
            .classpath(spring::REQUIRED_CLASSES),
        MessageResources::new().packaged("messages.properties", "greeting=Hello"),
        "en",
    );
    let plan = spring::register(
        plan,
        Resources::default().packaged(
            "views/welcome.htm",
            r#"<a th:href="@{/owners}">[[#{greeting}]] [[${person.name}]]</a>"#,
        ),
    );
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [
                ("spring.thymeleaf.prefix", "classpath:/views/"),
                ("spring.thymeleaf.suffix", ".htm"),
                ("spring.thymeleaf.cache", "false"),
                ("spring.thymeleaf.view-names", "wel*"),
                ("server.servlet.context-path", "/clinic"),
            ],
        )
        .build()
        .unwrap();
    let factory = DefaultListableBeanFactory::new();
    let env = std::sync::Arc::new(env);
    let environment = env.clone();
    factory
        .register_bean_definition(
            BeanDefinition::builder::<StandardEnvironment>("environment")
                .supplier(move || environment.clone())
                .build(),
        )
        .unwrap();
    let selected = plan.evaluate_build(&env, &factory).unwrap();
    assert!(selected.contains(&spring::AUTO_CONFIGURATION.into()));
    let view = factory
        .get_bean_named::<dyn ViewResolver>("thymeleafViewResolver")
        .unwrap();
    let request = Request::new(
        HttpMethod::GET,
        "/welcome",
        HttpHeaders::new(),
        Default::default(),
    );
    let mav =
        ModelAndView::new("welcome").add_object("person", serde_json::json!({"name": "Ada & Sam"}));
    let rendered = view.render(&mav, &request).unwrap().unwrap();
    assert_eq!(
        rendered.body.as_ref(),
        br#"<a href="/clinic/owners">Hello Ada &amp; Sam</a>"#
    );
    assert!(
        rendered
            .content_type
            .get_charset()
            .unwrap()
            .eq_ignore_ascii_case("UTF-8")
    );
    assert!(
        view.render(&ModelAndView::new("unmatched"), &request)
            .is_none()
    );
}

#[test]
fn non_html_mode_is_rejected_at_its_config_data_line() {
    let key = "spring.thymeleaf.mode";
    let plan = spring::register_with_origins(
        Plan::new()
            .web(WebApplication::Servlet)
            .classpath(spring::REQUIRED_CLASSES),
        Resources::default(),
        [(
            key.to_owned(),
            ("src/main/resources/application.yml".into(), 14),
        )]
        .into(),
    );
    let environment = BootEnvironment::new()
        .without_system_environment()
        .source(Source::Defaults, [(key, "XML")])
        .build()
        .unwrap();
    let error = plan
        .evaluate_build(&environment, &DefaultListableBeanFactory::new())
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("UF0110 unsupported spring.thymeleaf.mode (only HTML mode is supported) at src/main/resources/application.yml:14"), "{error}");
}

#[test]
fn boot_preflight_rejects_unknown_markup_before_registering_a_resolver() {
    let plan = spring::register(
        Plan::new()
            .web(WebApplication::Servlet)
            .classpath(spring::REQUIRED_CLASSES),
        Resources::default().packaged(
            "templates/page.html",
            "<div>\n  <p th:unknown=\"true\"></p></div>",
        ),
    );
    let env = BootEnvironment::new()
        .without_system_environment()
        .build()
        .unwrap();
    let factory = DefaultListableBeanFactory::new();
    let error = plan.evaluate_build(&env, &factory).unwrap_err().to_string();
    assert!(
        error.starts_with("UF0110 unsupported th:unknown at templates/page.html:2"),
        "{error}"
    );
    assert!(error.contains("issues/new?template=unsupported-api.yml"));
    assert_eq!(factory.get_bean_definition_count(), 0);
}
