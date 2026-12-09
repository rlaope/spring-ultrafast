#![cfg(feature = "webmvc")]
use std::io::Read;
use ultrafast_boot::{
    BootEnvironment, Plan, SpringApplication, WebApplication,
    web::{self, WebResources},
};

#[tokio::test]
async fn listening_server_applies_context_path_and_boot_error_and_compression() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("hello.txt"),
        "Hello from Boot\n".repeat(200),
    )
    .unwrap();
    let plan = web::register(
        Plan::new().web(WebApplication::Servlet),
        WebResources::new().static_root(tmp.path()),
    );
    let env = BootEnvironment::new().without_system_environment().args([
        "--spring.main.banner-mode=off",
        "--server.port=0",
        "--server.address=127.0.0.1",
        "--server.servlet.context-path=/clinic",
        "--server.compression.enabled=true",
    ]);
    let server = SpringApplication::new(plan)
        .environment(env)
        .run_servlet()
        .await
        .unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let (stop, signal) = tokio::sync::oneshot::channel();
    let running = tokio::spawn(server.serve(async {
        let _ = signal.await;
    }));
    let client = reqwest::Client::new();
    let response = client
        .get(format!("{base}/clinic/hello.txt"))
        .header("accept-encoding", "gzip")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-encoding"], "gzip");
    let raw = response.bytes().await.unwrap();
    let mut decoded = String::new();
    flate2::read::GzDecoder::new(raw.as_ref())
        .read_to_string(&mut decoded)
        .unwrap();
    assert_eq!(decoded, "Hello from Boot\n".repeat(200));
    let response = client
        .get(format!("{base}/clinic/missing"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
    let value: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    assert_eq!(value["status"], 404);
    assert_eq!(value["error"], "Not Found");
    assert_eq!(value["path"], "/clinic/missing");
    assert!(value["timestamp"].is_string());
    assert!(value.get("message").is_none());
    let response = client
        .get(format!("{base}/clinic/missing"))
        .header("accept", "text/html")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
    assert!(
        response
            .text()
            .await
            .unwrap()
            .contains("Whitelabel Error Page")
    );
    assert_eq!(
        client
            .get(format!("{base}/hello.txt"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    stop.send(()).unwrap();
    running.await.unwrap().unwrap();
}
