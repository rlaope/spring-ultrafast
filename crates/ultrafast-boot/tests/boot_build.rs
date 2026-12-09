use ultrafast_boot::{AutoConfiguration, BootEnvironment, Condition, Plan, Source};
use ultrafast_context::{BeanDefinition, DefaultListableBeanFactory};

#[test]
fn generation_reports_configuration_origin_before_build() {
    let config = AutoConfiguration::new("demo.NativeUnsupported", Vec::new)
        .when(Condition::Classes(vec!["demo.Native".into()]))
        .validate_at_build(|env| {
            if env.contains_property("native.option") {
                Err(ultrafast_boot::BootError::Config("native.option".into()))
            } else {
                Ok(())
            }
        })
        .origin("src/main/resources/application.properties", 9);
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(Source::Defaults, [("native.option", "x")])
        .build()
        .unwrap();
    let plan = Plan::new().classpath(["demo.Native"]).configuration(config);
    let factory = DefaultListableBeanFactory::new();
    let message = plan.evaluate_build(&env, &factory).unwrap_err().to_string();
    assert!(message.starts_with(
        "UF0100 unsupported native.option at src/main/resources/application.properties:9\n"
    ));
    assert!(message.contains("issues/new?template=unsupported-api.yml"));
    assert!(message.contains("&fqn=native.option&uf-code=UF0100"));
    assert_eq!(factory.get_bean_definition_count(), 0);
}

#[test]
fn explicit_user_beans_win_in_build_snapshot() {
    let auto = AutoConfiguration::new("demo.Auto", || {
        vec![
            BeanDefinition::builder::<bool>("flag")
                .supplier(|| true.into())
                .build(),
        ]
    })
    .when(Condition::MissingBeans(vec![
        ultrafast_boot::BeanSelector::of::<bool>(),
    ]));
    let plan = Plan::new().configuration(auto);
    let env = BootEnvironment::new()
        .without_system_environment()
        .build()
        .unwrap();
    let factory = DefaultListableBeanFactory::new();
    factory
        .register_bean_definition(
            BeanDefinition::builder::<bool>("explicitFlag")
                .supplier(|| false.into())
                .build(),
        )
        .unwrap();
    assert!(plan.evaluate_build(&env, &factory).unwrap().is_empty());
    assert_eq!(factory.get_bean_definition_names(), ["explicitFlag"]);
}

#[test]
fn random_range_is_min_inclusive_max_exclusive() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .build()
        .unwrap();
    for _ in 0..12 {
        let n: i32 = env.get_required_property_as("random.int[-5,5]").unwrap();
        assert!((-5..5).contains(&n));
    }
    assert_eq!(env.get_required_property("random.value").unwrap().len(), 32);
}
