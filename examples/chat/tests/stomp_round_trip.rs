//! Runs the `chat` binary and talks to it with a Rust WebSocket client (tokio-tungstenite)
//! speaking raw STOMP 1.2 frames: CONNECT -> CONNECTED, SUBSCRIBE, SEND to `/app/chat/{room}`
//! -> MESSAGE on `/topic/room.{room}`, `@SubscribeMapping`, a broadcast from an HTTP endpoint
//! through `SimpMessagingTemplate`, heart-beats, the origin check and the raw echo handler.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

struct App {
    child: Child,
    port: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> App {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chat"))
        .args(["--server.port=0", "--server.address=127.0.0.1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("SERVER_PORT")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start chat");
    let stderr = child.stderr.take().unwrap();
    let mut lines = BufReader::new(stderr).lines();
    let port = loop {
        let line = lines.next().expect("server output").expect("read stderr");
        if let Some(rest) = line.strip_prefix("ultrafast-webmvc: started on port ") {
            break rest.split_whitespace().next().unwrap().to_string();
        }
    };
    std::thread::spawn(move || for _ in lines {});
    App { child, port }
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect(port: &str, path: &str, protocol: Option<&str>) -> Ws {
    let mut req = format!("ws://127.0.0.1:{port}{path}")
        .into_client_request()
        .unwrap();
    if let Some(p) = protocol {
        req.headers_mut()
            .insert("Sec-WebSocket-Protocol", p.parse().unwrap());
    }
    let (ws, res) = tokio_tungstenite::connect_async(req)
        .await
        .expect("handshake");
    if let Some(p) = protocol {
        assert_eq!(
            res.headers().get("sec-websocket-protocol").unwrap(),
            p,
            "negotiated sub-protocol"
        );
    }
    ws
}

fn frame(command: &str, headers: &[(&str, &str)], body: &str) -> Message {
    let mut s = format!("{command}\n");
    for (k, v) in headers {
        s.push_str(&format!("{k}:{v}\n"));
    }
    s.push('\n');
    s.push_str(body);
    s.push('\0');
    Message::text(s)
}

/// The next STOMP frame (heart-beat `\n` frames skipped): (command, headers, body).
async fn next_frame(ws: &mut Ws) -> (String, Vec<(String, String)>, String) {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("a frame within 10s")
            .expect("stream open")
            .expect("frame");
        let text = match msg {
            Message::Text(t) => t.as_str().to_string(),
            Message::Binary(b) => String::from_utf8(b.to_vec()).unwrap(),
            _ => continue,
        };
        if text.trim_matches(['\n', '\r']).is_empty() {
            continue;
        }
        let (head, body) = text.split_once("\n\n").expect("frame head");
        let mut lines = head.lines();
        let command = lines.next().unwrap().to_string();
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        return (command, headers, body.trim_end_matches('\0').to_string());
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

async fn stomp_connect(port: &str, heart_beat: &str) -> (Ws, Vec<(String, String)>) {
    let mut ws = connect(port, "/ws", Some("v12.stomp")).await;
    ws.send(frame(
        "CONNECT",
        &[
            ("accept-version", "1.1,1.2"),
            ("host", "localhost"),
            ("heart-beat", heart_beat),
        ],
        "",
    ))
    .await
    .unwrap();
    let (command, headers, _) = next_frame(&mut ws).await;
    assert_eq!(command, "CONNECTED");
    (ws, headers)
}

#[tokio::test]
async fn stomp_round_trip_send_to_app_and_receive_from_topic() {
    let app = start();
    let (mut alice, connected) = stomp_connect(&app.port, "0,0").await;
    assert_eq!(header(&connected, "version"), Some("1.2"));
    assert_eq!(header(&connected, "heart-beat"), Some("0,0"));
    let (mut bob, _) = stomp_connect(&app.port, "0,0").await;
    for (ws, id) in [(&mut alice, "sub-a"), (&mut bob, "sub-b")] {
        ws.send(frame(
            "SUBSCRIBE",
            &[
                ("id", id),
                ("destination", "/topic/room.general"),
                ("receipt", "r-1"),
            ],
            "",
        ))
        .await
        .unwrap();
    }
    // The broker handles SUBSCRIBE synchronously, so a SEND after it is seen by both.
    tokio::time::sleep(Duration::from_millis(200)).await;
    alice
        .send(frame(
            "SEND",
            &[
                ("destination", "/app/chat/general"),
                ("content-type", "application/json"),
            ],
            r#"{"from":"alice","text":"hello"}"#,
        ))
        .await
        .unwrap();
    for (ws, id) in [(&mut alice, "sub-a"), (&mut bob, "sub-b")] {
        let (command, headers, body) = next_frame(ws).await;
        assert_eq!(command, "MESSAGE", "{headers:?} {body}");
        assert_eq!(header(&headers, "destination"), Some("/topic/room.general"));
        assert_eq!(header(&headers, "subscription"), Some(id));
        assert!(header(&headers, "message-id").is_some());
        assert!(
            header(&headers, "content-type")
                .unwrap()
                .starts_with("application/json")
        );
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["room"], "general");
        assert_eq!(v["from"], "alice");
        assert_eq!(v["text"], "hello");
        assert_eq!(v["seq"], 1);
    }
    // UNSUBSCRIBE, then a SEND is no longer delivered to bob; DISCONNECT with a receipt.
    bob.send(frame("UNSUBSCRIBE", &[("id", "sub-b")], ""))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    alice
        .send(frame(
            "SEND",
            &[
                ("destination", "/app/chat/general"),
                ("content-type", "application/json"),
            ],
            r#"{"from":"alice","text":"second"}"#,
        ))
        .await
        .unwrap();
    let (_, _, body) = next_frame(&mut alice).await;
    assert!(body.contains("second"));
    assert!(
        tokio::time::timeout(Duration::from_millis(500), bob.next())
            .await
            .is_err(),
        "bob unsubscribed"
    );
    alice
        .send(frame("DISCONNECT", &[("receipt", "bye")], ""))
        .await
        .unwrap();
    let (command, headers, _) = next_frame(&mut alice).await;
    assert_eq!(command, "RECEIPT");
    assert_eq!(header(&headers, "receipt-id"), Some("bye"));
}

#[tokio::test]
async fn subscribe_mapping_replies_to_the_subscriber_only() {
    let app = start();
    let (mut ws, _) = stomp_connect(&app.port, "0,0").await;
    ws.send(frame(
        "SUBSCRIBE",
        &[("id", "rooms"), ("destination", "/app/rooms")],
        "",
    ))
    .await
    .unwrap();
    let (command, headers, body) = next_frame(&mut ws).await;
    assert_eq!(command, "MESSAGE");
    assert_eq!(header(&headers, "subscription"), Some("rooms"));
    assert_eq!(header(&headers, "destination"), Some("/app/rooms"));
    assert_eq!(body, r#"["general","random"]"#);
}

#[tokio::test]
async fn http_endpoint_broadcasts_through_the_messaging_template() {
    let app = start();
    let (mut ws, _) = stomp_connect(&app.port, "0,0").await;
    ws.send(frame(
        "SUBSCRIBE",
        &[("id", "s"), ("destination", "/topic/room.ops")],
        "",
    ))
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Plain HTTP on the same port as the WebSocket endpoint.
    let mut tcp = TcpStream::connect(format!("127.0.0.1:{}", app.port))
        .await
        .unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let body = "deploy at noon";
    tcp.write_all(
        format!(
            "POST /announce/ops HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut res = String::new();
    tcp.read_to_string(&mut res).await.unwrap();
    assert!(res.starts_with("HTTP/1.1 200"), "{res}");
    assert!(res.ends_with("sent"), "{res}");
    let (command, headers, body) = next_frame(&mut ws).await;
    assert_eq!(command, "MESSAGE");
    assert_eq!(header(&headers, "destination"), Some("/topic/room.ops"));
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["from"], "system");
    assert_eq!(v["text"], "deploy at noon");
}

#[tokio::test]
async fn invalid_frame_gets_an_error_frame_and_close() {
    let app = start();
    let mut ws = connect(&app.port, "/ws", Some("v12.stomp")).await;
    ws.send(Message::text("FOO\n\n\0")).await.unwrap();
    let (command, _, _) = next_frame(&mut ws).await;
    assert_eq!(command, "ERROR");
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) => return None,
                Some(Ok(Message::Close(f))) => return f.map(|f| u16::from(f.code)),
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .expect("closed");
    assert_eq!(closed, Some(1002), "PROTOCOL_ERROR");
}

#[tokio::test]
async fn cross_origin_handshake_is_checked_on_the_raw_handler() {
    let app = start();
    // `/echo` allows any origin pattern; a raw WebSocket round trip.
    let mut req = format!("ws://127.0.0.1:{}/echo", app.port)
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("Origin", "https://elsewhere.example".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .expect("allowed");
    ws.send(Message::text("ping")).await.unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reply.into_text().unwrap().as_str(), "echo: ping");
    // A plain HTTP GET on a non-WebSocket path still goes to the dispatcher (404 here).
    let mut tcp = TcpStream::connect(format!("127.0.0.1:{}", app.port))
        .await
        .unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    tcp.write_all(b"GET /nothing HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut res = String::new();
    tcp.read_to_string(&mut res).await.unwrap();
    assert!(res.starts_with("HTTP/1.1 404"), "{res}");
    // A GET on the WebSocket path without the upgrade headers is rejected by the handshake.
    let mut tcp = TcpStream::connect(format!("127.0.0.1:{}", app.port))
        .await
        .unwrap();
    tcp.write_all(b"GET /echo HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut res = String::new();
    tcp.read_to_string(&mut res).await.unwrap();
    assert!(res.starts_with("HTTP/1.1 400"), "{res}");
    assert!(
        res.contains("Can \"Upgrade\" only to \"WebSocket\"."),
        "{res}"
    );
}
