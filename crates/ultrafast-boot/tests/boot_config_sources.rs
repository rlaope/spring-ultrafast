use ultrafast_boot::{BootEnvironment, Source};

#[test]
fn location_groups_order_profiles_across_locations() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .embedded("base/application.properties", "choice=base")
        .embedded("base/application-live.properties", "choice=profile")
        .embedded("tail/application.properties", "choice=tail")
        .args([
            "--spring.config.location=classpath:base/;classpath:tail/",
            "--spring.profiles.active=live",
        ])
        .build()
        .unwrap();
    assert_eq!(env.get_required_property("choice").unwrap(), "profile");
}

#[test]
fn spring_application_json_from_command_line_remains_below_command_line() {
    let env = BootEnvironment::new().without_system_environment()
        .source(Source::SystemProperties, [("spring.application.json", r#"{"app":{"source":"system-json"}}"#)])
        .args([r#"--spring.application.json={"app":{"source":"argument-json","other":"argument-json"}}"#, "--app.source=plain-argument"])
        .build().unwrap();
    assert_eq!(
        env.get_required_property("app.source").unwrap(),
        "plain-argument"
    );
    assert_eq!(
        env.get_required_property("app.other").unwrap(),
        "argument-json"
    );
}

#[test]
fn system_environment_uses_boot_names_and_list_indexes() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .source(
            Source::SystemEnvironment,
            [
                ("SERVER_SERVLET_CONTEXTPATH", "/clinic"),
                ("SPRING_PROFILES_GROUP_LIVE_0", "postgres"),
            ],
        )
        .args(["--spring.profiles.active=live"])
        .build()
        .unwrap();
    assert_eq!(
        env.get_required_property("server.servlet.context-path")
            .unwrap(),
        "/clinic"
    );
    assert_eq!(env.get_active_profiles().unwrap(), ["live", "postgres"]);
}
