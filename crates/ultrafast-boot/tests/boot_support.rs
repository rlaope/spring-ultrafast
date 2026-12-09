use ultrafast_boot::{
    BootEnvironment, Plan, SpringApplication,
    logging::LoggingLevels,
    messages::{self, MessageResources, MessageSource},
};

#[tokio::test]
async fn test_default_message_source() {
    let ctx = SpringApplication::new(messages::register(
        Plan::new(),
        MessageResources::new(),
        "en-GB",
    ))
    .args(["--spring.main.banner-mode=off"])
    .run()
    .await
    .unwrap();
    let source = ctx.get_bean::<dyn MessageSource>().unwrap();
    assert_eq!(
        source
            .message("foo", "en-GB", &[], Some("Foo message"))
            .unwrap(),
        "Foo message"
    );
}

#[tokio::test]
async fn application_messages_localize_and_format_before_falling_back_to_code() {
    let resources = MessageResources::new()
        .packaged("labels.properties", "greeting=Hello {0}")
        .packaged("labels_pt.properties", "greeting=Olá {0}");
    let ctx = SpringApplication::new(messages::register(Plan::new(), resources, "en-GB"))
        .args([
            "--spring.messages.basename=labels",
            "--spring.messages.use-code-as-default-message=true",
            "--spring.main.banner-mode=off",
        ])
        .run()
        .await
        .unwrap();
    let source = ctx.get_bean::<dyn MessageSource>().unwrap();
    assert_eq!(
        source
            .message("greeting", "pt-BR", &["João"], None)
            .unwrap(),
        "Olá João"
    );
    assert_eq!(
        source.message("greeting", "es", &["Ada"], None).unwrap(),
        "Hello Ada"
    );
    assert_eq!(
        source.message("missing", "es", &[], None).unwrap(),
        "missing"
    );
}

#[test]
fn logging_levels_use_most_specific_target() {
    let env = BootEnvironment::new()
        .without_system_environment()
        .args([
            "--logging.level.root=WARN",
            "--logging.level.demo=TRACE",
            "--logging.level.demo.noisy=OFF",
        ])
        .build()
        .unwrap();
    let levels = LoggingLevels::from_environment(&env).unwrap();
    assert_eq!(levels.level("another"), log::LevelFilter::Warn);
    assert_eq!(levels.level("demo::service"), log::LevelFilter::Trace);
    assert_eq!(levels.level("demo::noisy::db"), log::LevelFilter::Off);
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn starter_cache_creates_configured_caffeine_caches() {
    use ultrafast_context_support::{CacheManager, get_as};
    let env = BootEnvironment::new().without_system_environment().args([
        "--spring.cache.type=caffeine",
        "--spring.cache.cache-names=vets,owners",
        "--spring.cache.caffeine.spec=maximumSize=5",
        "--spring.main.banner-mode=off",
    ]);
    let ctx = SpringApplication::new(ultrafast_boot::cache::register(Plan::new()))
        .environment(env)
        .run()
        .await
        .unwrap();
    let manager = ctx.get_bean::<dyn CacheManager>().unwrap();
    assert_eq!(manager.get_cache_names(), ["owners", "vets"]);
    assert!(manager.get_cache("unknown").is_none());
    let cache = manager.get_cache("vets").unwrap();
    cache.put("all", std::sync::Arc::new(6_u64)).unwrap();
    assert_eq!(get_as::<u64>(&*cache, "all"), Some(6));
}

#[cfg(feature = "validation")]
#[tokio::test]
async fn validation_starter_exposes_default_validator() {
    let ctx = SpringApplication::new(ultrafast_boot::validation::register(Plan::new()))
        .args(["--spring.main.banner-mode=off"])
        .run()
        .await
        .unwrap();
    let validate = ctx
        .get_bean::<ultrafast_boot::validation::Validator>()
        .unwrap();
    struct Rejected;
    impl validator::Validate for Rejected {
        fn validate(&self) -> Result<(), validator::ValidationErrors> {
            let mut errors = validator::ValidationErrors::new();
            errors.add("name", validator::ValidationError::new("not_blank"));
            Err(errors)
        }
    }
    assert!(
        validate
            .validate(&Rejected)
            .unwrap_err()
            .field_errors()
            .contains_key("name")
    );
}
