use ultrafast_boot::{AutoConfiguration, BeanSelector, Condition, Plan, SpringApplication};
use ultrafast_context::BeanDefinition;

fn flag(cfg: &str) -> AutoConfiguration {
    AutoConfiguration::new(cfg, || {
        vec![
            BeanDefinition::builder::<bool>("flag")
                .supplier(|| true.into())
                .build(),
        ]
    })
}

#[tokio::test]
async fn property_value_equals_false_ignoring_case() {
    let cfg = flag("demo.Flags").when(Condition::property(
        "",
        ["property1", "property2"],
        "",
        false,
    ));
    let app = SpringApplication::new(Plan::new().configuration(cfg))
        .args(["--property1=FALSE", "--property2=value2"]);
    let ctx = app.run().await.unwrap();
    assert!(!ctx.contains_bean("flag"));
}

#[tokio::test]
async fn case_insensitive() {
    let cfg = flag("demo.Flags").when(Condition::property("simple", ["my-property"], "bar", false));
    let app =
        SpringApplication::new(Plan::new().configuration(cfg)).args(["--simple.myProperty=BaR"]);
    let ctx = app.run().await.unwrap();
    assert!(ctx.contains_bean("flag"));
}

#[test]
fn by_auto_configure_after() {
    let plan = Plan::new()
        .configuration(flag("A").after("B"))
        .configuration(flag("B").after("C"))
        .configuration(flag("C"));
    assert_eq!(plan.ordered_names().unwrap(), ["C", "B", "A"]);
}

#[tokio::test]
async fn property_is_rechecked_before_later_bean_conditions() {
    let cfg = flag("demo.Flags").when(Condition::property("simple", ["enabled"], "true", false));
    let missing = AutoConfiguration::new("demo.Fallback", || {
        vec![
            BeanDefinition::builder::<u32>("fallback")
                .supplier(|| 7.into())
                .build(),
        ]
    })
    .after("demo.Flags")
    .when(Condition::MissingBeans(vec![BeanSelector::of::<bool>()]));
    let plan = Plan::new().configuration(cfg).configuration(missing);
    let ctx = SpringApplication::new(plan)
        .args(["--simple.enabled=false"])
        .run()
        .await
        .unwrap();
    assert!(!ctx.contains_bean("flag"));
    assert_eq!(*ctx.get_bean::<u32>().unwrap(), 7);
}
