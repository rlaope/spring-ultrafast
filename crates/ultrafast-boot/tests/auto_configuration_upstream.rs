//! Ports from Spring Boot 4.2.0 ConditionalOnPropertyTests and AutoConfigurationSorterTests.
use ultrafast_boot::{
    AutoConfiguration, BootEnvironment, Condition, Plan, Source, SpringApplication,
};
use ultrafast_context::BeanDefinition;

async fn contains_foo(condition: Condition, properties: &[(&str, &str)]) -> bool {
    let configuration = AutoConfiguration::new("TestConfiguration", || {
        vec![
            BeanDefinition::builder::<bool>("foo")
                .supplier(|| true.into())
                .build(),
        ]
    })
    .when(condition);
    let environment = BootEnvironment::new()
        .without_system_environment()
        .source(Source::Defaults, properties.iter().copied());
    let context = SpringApplication::new(Plan::new().configuration(configuration))
        .environment(environment)
        .run()
        .await
        .unwrap();
    let contains = context.contains_bean("foo");
    context.close_async().await;
    contains
}

macro_rules! property_test {
    ($name:ident, $condition:expr, $properties:expr, $present:expr) => {
        #[tokio::test]
        async fn $name() {
            assert_eq!(contains_foo($condition, $properties).await, $present);
        }
    };
}

fn multiple_properties() -> Condition {
    Condition::property("", ["property1", "property2"], "", false)
}

property_test!(
    all_properties_are_defined,
    multiple_properties(),
    &[("property1", "value1"), ("property2", "value2")],
    true
);
property_test!(
    not_all_properties_are_defined,
    multiple_properties(),
    &[("property1", "value1")],
    false
);
property_test!(
    relaxed_name,
    Condition::property("spring.", ["the-relaxed-property"], "", false),
    &[("spring.theRelaxedProperty", "value1")],
    true
);
property_test!(
    prefix_without_period,
    Condition::property("spring", ["property"], "", false),
    &[("spring.property", "value1")],
    true
);
property_test!(
    enabled_if_not_configured_otherwise,
    Condition::property("simple", ["my-property"], "true", true),
    &[],
    true
);
property_test!(
    enabled_if_not_configured_otherwise_with_config,
    Condition::property("simple", ["my-property"], "true", true),
    &[("simple.myProperty", "false")],
    false
);
property_test!(
    enabled_if_not_configured_otherwise_with_config_different_case,
    Condition::property("simple", ["my-property"], "true", true),
    &[("simple.my-property", "FALSE")],
    false
);
property_test!(
    disable_if_not_configured_otherwise,
    Condition::property("simple", ["my-property"], "true", false),
    &[],
    false
);
property_test!(
    disable_if_not_configured_otherwise_with_config,
    Condition::property("simple", ["my-property"], "true", false),
    &[("simple.myProperty", "true")],
    true
);
property_test!(
    disable_if_not_configured_otherwise_with_config_different_case,
    Condition::property("simple", ["my-property"], "true", false),
    &[("simple.myproperty", "TrUe")],
    true
);
property_test!(
    simple_value_is_set,
    Condition::property("simple", ["my-property"], "bar", false),
    &[("simple.myProperty", "bar")],
    true
);
property_test!(
    default_value_is_set,
    Condition::property("", ["simple.myProperty"], "bar", true),
    &[("simple.myProperty", "bar")],
    true
);
property_test!(
    default_value_is_not_set,
    Condition::property("", ["simple.myProperty"], "bar", true),
    &[],
    true
);
property_test!(
    default_value_is_set_different_value,
    Condition::property("", ["simple.myProperty"], "bar", true),
    &[("simple.myProperty", "another")],
    false
);
property_test!(
    relaxed_enabled_by_default,
    Condition::property("simple", ["my-property"], "bar", false),
    &[("simple.my-property", "bar")],
    true
);
property_test!(
    multi_values_all_set,
    Condition::property(
        "simple",
        ["my-property", "my-another-property"],
        "bar",
        false
    ),
    &[
        ("simple.my-property", "bar"),
        ("simple.my-another-property", "bar")
    ],
    true
);
property_test!(
    multi_values_only_one_set,
    Condition::property(
        "simple",
        ["my-property", "my-another-property"],
        "bar",
        false
    ),
    &[("simple.my-property", "bar")],
    false
);

fn sorter(input: &[&str]) -> Plan {
    input.iter().fold(Plan::new(), |plan, &name| {
        let cfg = AutoConfiguration::new(name, Vec::new);
        let cfg = match name {
            "AutoConfigureA" | "AutoConfigureA2" => cfg.after("AutoConfigureB"),
            "AutoConfigureB" => cfg
                .after("AutoConfigureC")
                .after("AutoConfigureD")
                .after("AutoConfigureE"),
            "AutoConfigureD" => cfg.after("AutoConfigureA"),
            "AutoConfigureW" | "AutoConfigureW2" => cfg.before("AutoConfigureB"),
            "AutoConfigureY" => cfg.before("AutoConfigureX"),
            "AutoConfigureZ" => cfg.before("AutoConfigureY"),
            "OrderHighest" => cfg.order(i32::MIN),
            "OrderLowest" => cfg.order(i32::MAX),
            "OrderAutoConfigureASeedR1" => cfg.before("OrderAutoConfigureA").order(1),
            "OrderAutoConfigureASeedY2" => cfg.before("OrderAutoConfigureA").order(2),
            "OrderAutoConfigureASeedA3" => cfg.before("OrderAutoConfigureA").order(3),
            "OrderAutoConfigureAutoConfigureASeedG4" => cfg.before("OrderAutoConfigureA").order(4),
            _ => cfg,
        };
        plan.configuration(cfg)
    })
}

macro_rules! sorter_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(sorter(&$input).ordered_names().unwrap(), $expected);
        }
    };
}

sorter_test!(
    by_order_annotation,
    ["OrderLowest", "OrderHighest", "OrderUnspecified"],
    ["OrderHighest", "OrderUnspecified", "OrderLowest"]
);
sorter_test!(
    by_auto_configure_before,
    ["AutoConfigureX", "AutoConfigureY", "AutoConfigureZ"],
    ["AutoConfigureZ", "AutoConfigureY", "AutoConfigureX"]
);
sorter_test!(
    by_auto_configure_after_doubles,
    [
        "AutoConfigureA",
        "AutoConfigureB",
        "AutoConfigureC",
        "AutoConfigureE"
    ],
    [
        "AutoConfigureC",
        "AutoConfigureE",
        "AutoConfigureB",
        "AutoConfigureA"
    ]
);
sorter_test!(
    by_auto_configure_mixed_before_and_after,
    [
        "AutoConfigureA",
        "AutoConfigureB",
        "AutoConfigureC",
        "AutoConfigureW",
        "AutoConfigureX"
    ],
    [
        "AutoConfigureC",
        "AutoConfigureW",
        "AutoConfigureB",
        "AutoConfigureA",
        "AutoConfigureX"
    ]
);
sorter_test!(
    by_auto_configure_mixed_before_and_after_with_different_input_order,
    [
        "AutoConfigureW",
        "AutoConfigureX",
        "AutoConfigureA",
        "AutoConfigureB",
        "AutoConfigureC"
    ],
    [
        "AutoConfigureC",
        "AutoConfigureW",
        "AutoConfigureB",
        "AutoConfigureA",
        "AutoConfigureX"
    ]
);
sorter_test!(
    by_auto_configure_after_with_missing,
    ["AutoConfigureA", "AutoConfigureB"],
    ["AutoConfigureB", "AutoConfigureA"]
);
sorter_test!(
    by_before_annotation_then_order_annotation,
    [
        "OrderAutoConfigureAutoConfigureASeedG4",
        "OrderAutoConfigureASeedA3",
        "OrderAutoConfigureASeedY2",
        "OrderAutoConfigureASeedR1",
        "OrderAutoConfigureA"
    ],
    [
        "OrderAutoConfigureASeedR1",
        "OrderAutoConfigureASeedY2",
        "OrderAutoConfigureASeedA3",
        "OrderAutoConfigureAutoConfigureASeedG4",
        "OrderAutoConfigureA"
    ]
);

#[test]
fn by_auto_configure_after_with_cycle() {
    let plan = sorter(&[
        "AutoConfigureA",
        "AutoConfigureB",
        "AutoConfigureC",
        "AutoConfigureD",
    ]);
    assert!(
        plan.ordered_names()
            .unwrap_err()
            .to_string()
            .contains("AutoConfigure cycle detected")
    );
}
