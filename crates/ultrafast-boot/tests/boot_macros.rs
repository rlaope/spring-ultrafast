use ultrafast_boot::{
    AutoConfiguration, BootEnvironment, Condition, ConfigurationProperties, Plan,
    SpringApplication, auto_configuration, configuration_properties,
};
use ultrafast_context::BeanDefinition;

#[derive(serde::Deserialize, ConfigurationProperties)]
#[boot(prefix = "demo.options", validate = validate)]
struct Options {
    thread_count: u16,
}

fn validate(options: &Options) -> Result<(), String> {
    if options.thread_count == 0 {
        Err("thread count must be positive".into())
    } else {
        Ok(())
    }
}

#[auto_configuration(name = "demo.Flags", before("demo.Later"), when(Condition::property("demo", ["enabled"], "true", false)))]
fn flags() -> Vec<BeanDefinition> {
    vec![configuration_properties::<Options>("flags")]
}

#[tokio::test]
async fn registers_and_validates_relaxed_properties_on_context_refresh() {
    let check = |count| {
        let plan = Plan::new()
            .configuration(AutoConfiguration::new("demo.Later", Vec::new))
            .configuration(flags());
        assert_eq!(plan.ordered_names().unwrap(), ["demo.Flags", "demo.Later"]);
        let env = BootEnvironment::new().without_system_environment().args([
            "--demo.enabled=true".to_string(),
            format!("--demo.options.thread-count={count}"),
            "--spring.main.banner-mode=off".into(),
        ]);
        SpringApplication::new(plan).environment(env).run()
    };
    let ctx = check(4).await.unwrap();
    assert_eq!(ctx.get_bean::<Options>().unwrap().thread_count, 4);
    let Err(error) = check(0).await else {
        panic!("invalid configuration refreshed");
    };
    assert!(error.to_string().contains("thread count must be positive"));
}
