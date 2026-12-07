//! Runs the `reactive` binary and calls it with `curl -N` (no buffering) and `reqwest`:
//! server-sent events must arrive one by one while the stream is still open, and the
//! streaming JSON endpoints must frame their items by `Accept`.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct App {
    child: Child,
    base: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> App {
    let mut child = Command::new(env!("CARGO_BIN_EXE_reactive"))
        .args(["--server.port=0", "--server.address=127.0.0.1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("SERVER_PORT")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start reactive");
    let stderr = child.stderr.take().unwrap();
    let mut lines = BufReader::new(stderr).lines();
    let port = loop {
        let line = lines.next().expect("server output").expect("read stderr");
        if let Some(rest) = line.strip_prefix("ultrafast-webflux: started on port ") {
            break rest.split_whitespace().next().unwrap().to_string();
        }
    };
    // Keep draining stderr so the child never blocks on a full pipe.
    std::thread::spawn(move || for _ in lines {});
    App {
        child,
        base: format!("http://127.0.0.1:{port}"),
    }
}

#[test]
fn curl_n_receives_server_sent_events_as_they_are_produced() {
    let app = start();
    let started = Instant::now();
    let mut curl = Command::new("curl")
        .args([
            "-sS",
            "-N",
            "--max-time",
            "20",
            &format!("{}/quotes/ticker?count=3&interval-ms=400", app.base),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .expect("curl is installed");
    let out = curl.stdout.take().unwrap();
    let mut data_lines = Vec::new();
    let mut first_at = None;
    for line in BufReader::new(out).lines() {
        let line = line.unwrap();
        if line.starts_with("data:") {
            first_at.get_or_insert_with(|| started.elapsed());
            data_lines.push(line);
        }
    }
    let total = started.elapsed();
    assert!(curl.wait().unwrap().success());
    assert_eq!(data_lines.len(), 3, "{data_lines:?}");
    assert!(data_lines[0].contains("\"symbol\":\"ACME\""));
    // The first event left the server about 800 ms before the stream completed.
    let first_at = first_at.unwrap();
    assert!(
        total - first_at >= Duration::from_millis(600),
        "events were not streamed: first after {first_at:?}, done after {total:?}"
    );
}

#[test]
fn curl_n_event_stream_format() {
    let app = start();
    let out = Command::new("curl")
        .args([
            "-sS",
            "-N",
            "-i",
            &format!("{}/quotes/ticker?count=2&interval-ms=1", app.base),
        ])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.to_ascii_lowercase()
            .contains("content-type: text/event-stream"),
        "{text}"
    );
    assert!(
        text.contains("id:1\nevent:quote\ndata:{\"symbol\":\"ACME\",\"price\":10001}\n\n"),
        "{text}"
    );
    assert!(text.contains("id:2\nevent:quote\ndata:"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn streaming_json_by_accept_header() {
    let app = tokio::task::spawn_blocking(start).await.unwrap();
    let client = reqwest::Client::new();

    let array = client
        .get(format!("{}/quotes", app.base))
        .send()
        .await
        .unwrap();
    assert_eq!(array.headers()["content-type"], "application/json");
    let quotes: Vec<serde_json::Value> = array.json().await.unwrap();
    assert_eq!(quotes.len(), 3);

    let ndjson = client
        .get(format!("{}/quotes", app.base))
        .header("Accept", "application/x-ndjson")
        .send()
        .await
        .unwrap();
    assert_eq!(ndjson.headers()["content-type"], "application/x-ndjson");
    let body = ndjson.text().await.unwrap();
    let lines: Vec<serde_json::Value> = body
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2]["symbol"], "INITECH");

    let one = client
        .get(format!("{}/quotes/globex", app.base))
        .send()
        .await
        .unwrap();
    assert_eq!(one.status().as_u16(), 200);
    assert_eq!(
        one.json::<serde_json::Value>().await.unwrap()["symbol"],
        "GLOBEX"
    );

    let missing = client
        .get(format!("{}/quotes/nope", app.base))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status().as_u16(), 404);

    let created = client
        .post(format!("{}/quotes", app.base))
        .json(&serde_json::json!({"symbol": "NEW", "price": 1}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status().as_u16(), 201);
    assert_eq!(
        created.json::<serde_json::Value>().await.unwrap()["symbol"],
        "NEW"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn functional_routes_and_web_filter() {
    let app = tokio::task::spawn_blocking(start).await.unwrap();
    let client = reqwest::Client::new();

    let hello = client
        .get(format!("{}/fn/hello/World", app.base))
        .send()
        .await
        .unwrap();
    assert_eq!(hello.headers()["x-router"], "functional");
    assert!(hello.headers().contains_key("x-response-time-started"));
    assert_eq!(hello.text().await.unwrap(), "Hello, World!");

    let numbers = client
        .get(format!("{}/fn/numbers?n=4", app.base))
        .send()
        .await
        .unwrap();
    assert_eq!(numbers.text().await.unwrap(), "[1,2,3,4]");

    let echo = client
        .post(format!("{}/fn/echo", app.base))
        .header("Content-Type", "text/plain")
        .body("shout")
        .send()
        .await
        .unwrap();
    assert_eq!(echo.text().await.unwrap(), "SHOUT");
}
