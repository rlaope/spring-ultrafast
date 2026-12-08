use std::sync::Arc;

use serde_json::{Value, json};
use ultrafast_context::{
    ApplicationContext, ApplicationContextBuilder, BeanDefinition, MapPropertySource,
};
use ultrafast_test::{MockMvc, TestRestTemplate, eq, get, json_path, status};
use ultrafast_tx::{
    BoxFuture, PlatformTransactionManager, SharedTransactionManager, TransactionDefinition,
    TransactionError, TransactionStatus, current_transaction_status, register_transaction_manager,
    transactional, with_transaction_manager,
};
use ultrafast_webmvc::{WebServer, rest_controller, web::ResponseEntity};

struct NamedManager(&'static str);

impl PlatformTransactionManager for NamedManager {
    fn get_transaction<'a>(
        &'a self,
        _: Option<&'a TransactionDefinition>,
    ) -> BoxFuture<'a, Result<Arc<TransactionStatus>, TransactionError>> {
        Box::pin(async move {
            Ok(Arc::new(TransactionStatus::new(
                Some(self.0.into()),
                None,
                false,
                false,
                false,
                false,
            )))
        })
    }

    fn commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            status.set_completed();
            Ok(())
        })
    }

    fn rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        self.commit(status)
    }

    fn abandon(&self, _: &TransactionStatus) {}
}

fn manager(
    name: &str,
    label: &'static str,
) -> ultrafast_context::beans::DefinitionBuilder<dyn PlatformTransactionManager> {
    BeanDefinition::builder::<dyn PlatformTransactionManager>(name)
        .supplier(move || Arc::new(NamedManager(label)) as SharedTransactionManager)
}

fn marker() -> String {
    current_transaction_status()
        .unwrap()
        .transaction_name()
        .to_owned()
}

fn reply(result: Result<String, TransactionError>) -> ResponseEntity<Value> {
    match result {
        Ok(manager) => ResponseEntity::ok().body(json!({"manager": manager})),
        Err(error) => ResponseEntity::status(500_u16).body(json!({"error": error.to_string()})),
    }
}

#[rest_controller]
struct TransactionProbe;

#[rest_controller]
impl TransactionProbe {
    #[get_mapping("/tx/default")]
    async fn default_manager(&self) -> ResponseEntity<Value> {
        #[transactional]
        async fn read() -> Result<String, TransactionError> {
            Ok(marker())
        }
        reply(read().await)
    }

    #[get_mapping("/tx/named")]
    async fn named_manager(&self) -> ResponseEntity<Value> {
        #[transactional(transaction_manager = "secondary")]
        async fn read() -> Result<String, TransactionError> {
            Ok(marker())
        }
        reply(read().await)
    }

    #[get_mapping("/tx/missing")]
    async fn missing_manager(&self) -> ResponseEntity<Value> {
        #[transactional(transaction_manager = "globalOnlyMockMvc")]
        async fn read() -> Result<String, TransactionError> {
            Ok(marker())
        }
        reply(read().await)
    }

    #[get_mapping("/tx/server")]
    async fn server_manager(&self) -> ResponseEntity<Value> {
        #[transactional(transaction_manager = "sharedServerManager")]
        async fn read() -> Result<String, TransactionError> {
            Ok(marker())
        }
        reply(read().await)
    }

    #[get_mapping("/tx/ordinary")]
    async fn ordinary_manager(&self) -> ResponseEntity<Value> {
        #[transactional(transaction_manager = "globalOnlyOrdinaryServer")]
        async fn read() -> Result<String, TransactionError> {
            Ok(marker())
        }
        reply(read().await)
    }
}

fn builder() -> ApplicationContextBuilder {
    ApplicationContext::builder().scan(module_path!())
}

fn without_server() -> ApplicationContextBuilder {
    let mut builder = builder();
    builder
        .get_environment()
        .property_sources()
        .add_first(MapPropertySource::from_pairs(
            "mock-mvc",
            [("spring.main.web-application-type", "none")],
        ));
    builder
}

#[tokio::test]
async fn mock_mvc_respects_named_and_default_managers() {
    let ctx = without_server()
        .register_definition(manager("primary", "first").primary().build())
        .register_definition(manager("secondary", "second").build())
        .refresh_async()
        .await
        .unwrap();
    let mvc = MockMvc::from_context(&ctx).unwrap();
    for (path, label) in [("/tx/default", "first"), ("/tx/named", "second")] {
        mvc.perform(get(path))
            .await
            .unwrap()
            .and_expect(status().is_ok())
            .and_expect(json_path("$.manager", eq(label)));
    }
    ctx.close_async().await;
}

#[tokio::test]
async fn mock_mvc_does_not_consult_global_registry_for_an_unknown_explicit_name() {
    let global: SharedTransactionManager = Arc::new(NamedManager("global"));
    register_transaction_manager("globalOnlyMockMvc", &global);
    for with_local in [false, true] {
        let mut builder = without_server();
        if with_local {
            builder = builder.register_definition(manager("local", "local").build());
        }
        let ctx = builder.refresh_async().await.unwrap();
        let mvc = MockMvc::from_context(&ctx).unwrap();
        let response = mvc.perform(get("/tx/missing")).await.unwrap();
        let body: Value = serde_json::from_slice(response.response().body()).unwrap();
        ctx.close_async().await;
        assert_eq!(response.response().status().value(), 500, "{body}");
        let error = body["error"].as_str().unwrap();
        assert!(error.contains("NoSuchBeanDefinitionException"), "{error}");
        assert!(error.contains("globalOnlyMockMvc"), "{error}");
    }
}

#[tokio::test]
async fn explicit_programmatic_override_wins_even_for_a_qualified_call() {
    let ctx = without_server()
        .register_definition(manager("secondary", "local").build())
        .refresh_async()
        .await
        .unwrap();
    let mvc = MockMvc::from_context(&ctx).unwrap();
    let forced: SharedTransactionManager = Arc::new(NamedManager("forced"));
    let response = with_transaction_manager(forced, mvc.perform(get("/tx/named")))
        .await
        .unwrap();
    ctx.close_async().await;
    response
        .and_expect(status().is_ok())
        .and_expect(json_path("$.manager", eq("forced")));
}

#[tokio::test]
async fn two_live_random_port_contexts_resolve_the_same_bean_name_independently() {
    let first = TestRestTemplate::start(
        builder().register_definition(manager("sharedServerManager", "first").build()),
    )
    .await
    .unwrap();
    let second = TestRestTemplate::start(
        builder().register_definition(manager("sharedServerManager", "second").build()),
    )
    .await
    .unwrap();
    assert_ne!(first.local_addr(), second.local_addr());
    let (a, b) = tokio::join!(first.get("/tx/server"), second.get("/tx/server"));
    let a = a.unwrap();
    let b = b.unwrap();
    let a_status = a.status();
    let b_status = b.status();
    let a = a.json::<Value>().await.unwrap();
    let b = b.json::<Value>().await.unwrap();
    first.close().await;
    second.close().await;
    assert_eq!(a_status, 200, "{a}");
    assert_eq!(b_status, 200, "{b}");
    assert_eq!(a, json!({"manager": "first"}));
    assert_eq!(b, json!({"manager": "second"}));
}

#[tokio::test]
async fn ordinary_server_still_uses_a_manually_registered_manager() {
    let global: SharedTransactionManager = Arc::new(NamedManager("ordinary"));
    register_transaction_manager("globalOnlyOrdinaryServer", &global);
    let mut builder = builder();
    builder
        .get_environment()
        .property_sources()
        .add_first(MapPropertySource::from_pairs(
            "ordinary-server",
            [("server.address", "127.0.0.1"), ("server.port", "0")],
        ));
    let ctx = builder.refresh_async().await.unwrap();
    let addr = ctx.get_bean::<WebServer>().unwrap().local_addr().unwrap();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://{addr}/tx/ordinary"))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    ctx.close_async().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, json!({"manager": "ordinary"}));
}
