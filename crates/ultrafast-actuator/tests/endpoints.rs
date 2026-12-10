use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ultrafast_actuator::{Actuator, ConfigurationPropertiesMetadata, InfoContributor, register};
use ultrafast_boot::{BootEnvironment, Plan, Source, SpringApplication, WebApplication};
use ultrafast_context::{ApplicationContext, BeanDefinition};
use ultrafast_webmvc::{Dispatcher, Request, Response, build_dispatcher};

fn plan() -> Plan {
    register(
        Plan::new().web(WebApplication::Servlet),
        "application.properties",
        3,
    )
}

fn app(options: &[(&str, &str)]) -> SpringApplication {
    let env = BootEnvironment::new().without_system_environment().source(
        Source::Defaults,
        [
            ("spring.main.banner-mode", "off"),
            ("ultrafast.web.enabled", "false"),
        ]
        .into_iter()
        .chain(options.iter().copied()),
    );
    SpringApplication::new(plan()).environment(env)
}

fn dispatch(ctx: &ApplicationContext) -> Dispatcher {
    build_dispatcher(ctx, &ctx.get_environment()).unwrap()
}

async fn get(dispatcher: &Dispatcher, path: &str) -> Response {
    dispatcher.dispatch(Request::get(path)).await
}

fn body(response: &Response) -> Value {
    serde_json::from_slice(response.body()).unwrap()
}

#[tokio::test]
async fn info_with_no_contributors_produces_empty_map() {
    let ctx = app(&[("management.endpoints.web.exposure.include", "info")])
        .run()
        .await
        .unwrap();
    let reply = get(&dispatch(&ctx), "/actuator/info").await;
    assert_eq!(reply.status().value(), 200);
    assert_eq!(body(&reply), json!({}));
    ctx.close_async().await;
}

struct Info(&'static str, &'static str);
impl InfoContributor for Info {
    fn contribute(&self, map: &mut serde_json::Map<String, Value>) {
        map.insert(self.0.into(), self.1.into());
    }
}

#[tokio::test]
async fn info() {
    let ctx = app(&[("management.endpoints.web.exposure.include", "info")])
        .configure(|mut builder| {
            for (key, value) in [("key1", "value1"), ("key2", "value2")] {
                builder = builder.register_definition(
                    BeanDefinition::builder::<Info>(key)
                        .factory(move |_| Ok(std::sync::Arc::new(Info(key, value))))
                        .provides::<dyn InfoContributor>(|bean| bean)
                        .build(),
                );
            }
            Ok(builder)
        })
        .run()
        .await
        .unwrap();
    assert_eq!(
        body(&get(&dispatch(&ctx), "/actuator/info").await),
        json!({"key1":"value1","key2":"value2"})
    );
    ctx.close_async().await;
}

// Spring Boot 4.2.0 EnvironmentInfoContributorTests; exercise the contributor through /actuator/info.
async fn environment_info(defaults: &[(&str, &str)], system: &[(&str, &str)]) -> Value {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [
                ("spring.main.banner-mode", "off"),
                ("ultrafast.web.enabled", "false"),
                ("management.endpoints.web.exposure.include", "info"),
                ("management.info.env.enabled", "true"),
            ]
            .into_iter()
            .chain(defaults.iter().copied()),
        )
        .source(Source::SystemEnvironment, system.iter().copied());
    let ctx = SpringApplication::new(plan())
        .environment(env)
        .run()
        .await
        .unwrap();
    let response = get(&dispatch(&ctx), "/actuator/info").await;
    assert_eq!(response.status().value(), 200);
    let info = body(&response);
    ctx.close_async().await;
    info
}

#[tokio::test]
async fn extract_only_info_property() {
    let actual = environment_info(
        &[
            ("info.app", "my app"),
            ("info.version", "1.0.0"),
            ("foo", "bar"),
        ],
        &[],
    )
    .await;
    assert_eq!(actual, json!({"app": "my app", "version": "1.0.0"}));
}

#[tokio::test]
async fn extract_no_entry() {
    let actual = environment_info(&[("foo", "bar")], &[]).await;
    assert_eq!(actual, json!({}));
}

#[tokio::test]
async fn properties_from_environment_should_bind_correctly() {
    let actual = environment_info(&[], &[("INFO_ENVIRONMENT_FOO", "green")]).await;
    assert_eq!(actual["environment"]["foo"], "green");
}

async fn raw_get(address: std::net::SocketAddr, path: &str) -> String {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn mappings_parent_id_matches_parent_context_id() {
    let ctx = app(&[
        (
            "management.endpoints.web.exposure.include",
            "health,mappings",
        ),
        ("management.server.port", "0"),
        ("management.server.address", "127.0.0.1"),
        ("management.server.base-path", "/manage"),
    ])
    .run()
    .await
    .unwrap();
    let addr = ctx
        .get_bean::<Actuator>()
        .unwrap()
        .management_addr()
        .unwrap();
    let response = raw_get(addr, "/manage/actuator/mappings").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let (_, json) = response.split_once("\r\n\r\n").unwrap();
    let mappings: Value = serde_json::from_str(json).unwrap();
    let contexts = &mappings["contexts"];
    assert!(contexts["application"].is_object());
    assert!(contexts["application"]["parentId"].is_null());
    assert!(contexts["application:management"].is_object());
    assert_eq!(
        contexts["application:management"]["parentId"],
        "application"
    );
    let health = raw_get(addr, "/manage/actuator/health").await;
    assert!(health.ends_with(r#"{"status":"UP"}"#));
    assert_eq!(
        get(&dispatch(&ctx), "/actuator/health")
            .await
            .status()
            .value(),
        404
    );
    ctx.close_async().await;
}

#[tokio::test]
async fn discovery_obeys_defaults_exclusions_and_disable() {
    let ctx = app(&[]).run().await.unwrap();
    let dispatcher = dispatch(&ctx);
    let response = body(&get(&dispatcher, "/actuator").await);
    assert_eq!(response["_links"].as_object().unwrap().len(), 3);
    assert_eq!(response["_links"]["health"]["href"], "/actuator/health");
    assert_eq!(
        get(&dispatcher, "/actuator/info").await.status().value(),
        404
    );
    ctx.close_async().await;
    for settings in [
        vec![
            ("management.endpoints.web.exposure.include", "*"),
            ("management.endpoints.web.exposure.exclude", "info"),
        ],
        vec![
            ("management.endpoints.web.exposure.include", "*"),
            ("management.server.port", "-1"),
        ],
    ] {
        let ctx = app(&settings).run().await.unwrap();
        assert_eq!(
            get(&dispatch(&ctx), "/actuator/info")
                .await
                .status()
                .value(),
            404
        );
        ctx.close_async().await;
    }
}

#[tokio::test]
async fn health_groups_and_disk_failure_report_service_unavailable() {
    let ctx = app(&[
        ("management.endpoint.health.probes.enabled", "true"),
        ("management.endpoint.health.show-details", "always"),
        (
            "management.health.diskspace.threshold",
            "999999999999999999B",
        ),
    ])
    .run()
    .await
    .unwrap();
    let actuator = ctx.get_bean::<Actuator>().unwrap();
    actuator.set_readiness(false);
    let dispatcher = dispatch(&ctx);
    let root = get(&dispatcher, "/actuator/health").await;
    assert_eq!(root.status().value(), 503);
    assert_eq!(body(&root)["components"]["diskSpace"]["status"], "DOWN");
    assert_eq!(
        get(&dispatcher, "/actuator/health/liveness")
            .await
            .status()
            .value(),
        200
    );
    let readiness = get(&dispatcher, "/actuator/health/readiness").await;
    assert_eq!(readiness.status().value(), 503);
    assert_eq!(body(&readiness)["status"], "OUT_OF_SERVICE");
    assert_eq!(
        get(&dispatcher, "/actuator/health/readiness/livenessState")
            .await
            .status()
            .value(),
        404
    );
    actuator.set_readiness(true);
    assert_eq!(
        get(&dispatcher, "/actuator/health/readiness")
            .await
            .status()
            .value(),
        200
    );
    ctx.close_async().await;
}

#[tokio::test]
async fn request_timers_emit_micrometer_names_and_tag_filters_use_route_templates() {
    let ctx = app(&[
        (
            "management.endpoints.web.exposure.include",
            "health,metrics,prometheus",
        ),
        ("management.endpoint.health.show-components", "always"),
    ])
    .run()
    .await
    .unwrap();
    let dispatcher = dispatch(&ctx);
    assert_eq!(
        get(&dispatcher, "/actuator/health/ping")
            .await
            .status()
            .value(),
        200
    );
    let metrics = body(
        &get(
            &dispatcher,
            "/actuator/metrics/http.server.requests?tag=method:GET&tag=status:200",
        )
        .await,
    );
    assert_eq!(
        metrics["measurements"][0],
        json!({"statistic":"COUNT","value":1})
    );
    let scrape = get(&dispatcher, "/actuator/prometheus").await;
    let text = scrape.body_text();
    assert!(
        scrape
            .headers()
            .get_first("content-type")
            .unwrap()
            .starts_with("text/plain")
    );
    for family in [
        "http_server_requests_seconds_count",
        "http_server_requests_seconds_sum",
        "process_uptime_seconds",
        "process_start_time_seconds",
    ] {
        assert!(text.contains(family), "{text}");
    }
    assert!(text.contains("uri=\"/actuator/health/{component}\""));
    assert!(!text.contains("uri=\"/actuator/health/ping\""));
    assert!(!text.contains("jvm_"));
    ctx.close_async().await;
}

#[tokio::test]
async fn inspection_endpoints_do_not_serialize_property_values() {
    let ctx = app(&[
        (
            "management.endpoints.web.exposure.include",
            "env,configprops,beans",
        ),
        ("test.api-token", "sensitive-test-value"),
    ])
    .configure(|builder| {
        let mut bean = BeanDefinition::builder::<u8>("settings")
            .factory(|_| Ok(std::sync::Arc::new(4)))
            .build();
        bean.set_extension(ConfigurationPropertiesMetadata {
            prefix: "test".into(),
            properties: vec!["api-token".into()],
        });
        Ok(builder.register_definition(bean))
    })
    .run()
    .await
    .unwrap();
    let dispatcher = dispatch(&ctx);
    for path in [
        "/actuator/env",
        "/actuator/env/test.api-token",
        "/actuator/configprops",
        "/actuator/configprops/test",
        "/actuator/beans",
    ] {
        let reply = get(&dispatcher, path).await;
        assert_eq!(reply.status().value(), 200, "{path}");
        assert!(!reply.body_text().contains("sensitive-test-value"));
    }
    let reply = body(&get(&dispatcher, "/actuator/configprops/test").await);
    assert_eq!(
        reply["contexts"]["application"]["beans"]["settings"]["properties"]["api-token"],
        "******"
    );
    ctx.close_async().await;
}

#[tokio::test]
async fn translated_wildcard_rejects_unsupported_java_endpoints_instead_of_silently_dropping_them()
{
    let plan = || {
        ultrafast_actuator::register_for_classpath(
            Plan::new().web(WebApplication::Servlet),
            "application.yml",
            10,
            ["health", "info", "startup"],
        )
    };
    let env = || {
        BootEnvironment::new().without_system_environment().source(
            Source::Defaults,
            [
                ("management.endpoints.web.exposure.include[0]", "*"),
                ("ultrafast.web.enabled", "false"),
                ("spring.main.banner-mode", "off"),
            ],
        )
    };
    let factory = || ultrafast_context::DefaultListableBeanFactory::new();
    let error = plan()
        .evaluate_build(&env().build().unwrap(), &factory())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("UF0100 unsupported Actuator endpoint startup at application.yml:10"),
        "{error}"
    );
    let environment = || {
        env().source(
            Source::Devtools,
            [("management.endpoints.web.exposure.exclude", "startup")],
        )
    };
    plan()
        .evaluate_build(&environment().build().unwrap(), &factory())
        .unwrap();
    let ctx = SpringApplication::new(plan())
        .environment(environment())
        .run()
        .await
        .unwrap();
    let dispatcher = dispatch(&ctx);
    let links = body(&get(&dispatcher, "/actuator").await);
    assert!(links["_links"]["info"].is_object());
    assert!(links["_links"]["startup"].is_null());
    assert!(links["_links"]["prometheus"].is_null());
    ctx.close_async().await;
}

#[test]
fn preflight_rejects_unsupported_actuator_configuration_with_location_and_issue_url() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::Defaults,
            [("management.endpoint.env.show-values", "always")],
        )
        .build()
        .unwrap();
    let error = plan()
        .evaluate_build(&env, &ultrafast_context::DefaultListableBeanFactory::new())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("UF0100 unsupported")
            && error.contains("management.endpoint.env.show-values at application.properties:3"),
        "{error}"
    );
    assert!(error.contains("https://github.com/rlaope/spring-ultrafast/issues/new?"));
}
