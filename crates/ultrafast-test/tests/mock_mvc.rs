use ultrafast_test::{MockMvc, eq, get, json_path, status};
use ultrafast_webmvc::{Dispatcher, rest_controller};

#[rest_controller]
struct Sample;

#[rest_controller]
impl Sample {
    #[get_mapping("/x")]
    fn sample(&self) -> serde_json::Value {
        serde_json::json!({"a": 1})
    }
}

#[tokio::test]
async fn dispatches_a_real_controller_and_chains_matchers() {
    let dispatcher = Dispatcher::builder()
        .controller(std::sync::Arc::new(Sample), Vec::new())
        .unwrap()
        .build();
    MockMvc::new(dispatcher)
        .perform(get("/x"))
        .await
        .unwrap()
        .and_expect(status().is_ok())
        .and_expect(json_path("$.a", eq(1)));
}
