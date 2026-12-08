use ultrafast_context::ApplicationContext;
use ultrafast_test::{TestRestTemplate, get};
use ultrafast_webmvc::{rest_controller, web::ResponseEntity};

#[rest_controller]
struct Sample;

#[rest_controller]
impl Sample {
    #[get_mapping("/x")]
    fn sample(&self) -> serde_json::Value {
        serde_json::json!({"a": 1})
    }

    #[get_mapping("/moved")]
    fn moved(&self) -> ResponseEntity<String> {
        ResponseEntity::status(302_u16).location("/x").build()
    }
}

#[tokio::test]
async fn real_random_port_preserves_redirects_and_errors() {
    let client = TestRestTemplate::start(ApplicationContext::builder().scan(module_path!()))
        .await
        .unwrap();
    let addr = client.local_addr();
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);
    assert_eq!(
        client
            .get("/x")
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap(),
        serde_json::json!({"a": 1})
    );
    let redirect = client.get("/moved").await.unwrap();
    assert_eq!(redirect.status(), 302);
    assert_eq!(redirect.headers()["location"], "/x");
    assert_eq!(
        client.exchange(get("/missing")).await.unwrap().status(),
        404
    );
    assert!(client.get("https://example.invalid/x").await.is_err());
    client.close().await;
    assert!(std::net::TcpStream::connect(addr).is_err());
}
