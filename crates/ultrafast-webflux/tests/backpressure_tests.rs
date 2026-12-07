//! Backpressure: a response stream is pulled only as fast as the client reads, so a producer
//! behind a client that stops reading stalls instead of buffering without bound (Spring:
//! Reactive Streams `request(n)` from the server's write side). Not a Spring port (not in the
//! ledger).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::{
    HandlerFunction, RequestPredicates, RouterFunctions, ServerResponse, to_http_handler,
};

#[tokio::test(flavor = "multi_thread")]
async fn slow_client_stalls_the_producer() {
    let produced = Arc::new(AtomicUsize::new(0));
    let p = produced.clone();
    // 100 000 items of 1 KiB each: 100 MB if it were all buffered.
    let router = RouterFunctions::route(
        RequestPredicates::GET("/firehose"),
        HandlerFunction::sync(move |_| {
            let p = p.clone();
            let items = stream::iter(0..100_000u32).map(move |i| {
                p.fetch_add(1, Ordering::SeqCst);
                format!("{i:01024}")
            });
            Ok(ServerResponse::ok()
                .content_type(&ultrafast_webflux::application_ndjson())
                .body_stream(items))
        }),
    );
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(1)).unwrap();
    let addr = server.local_addr().unwrap();

    let mut sock = tokio::net::TcpStream::connect(addr).await.unwrap();
    sock.write_all(b"GET /firehose HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    // Read a little, then stop reading.
    let mut buf = vec![0u8; 16 * 1024];
    let n = sock.read(&mut buf).await.unwrap();
    assert!(n > 0);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let stalled_at = produced.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let later = produced.load(Ordering::SeqCst);
    assert_eq!(
        stalled_at, later,
        "producer kept running while the client was not reading"
    );
    assert!(
        stalled_at < 20_000,
        "{stalled_at} items were produced for a client that read {n} bytes"
    );

    // Reading again lets the producer continue.
    let mut total = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while produced.load(Ordering::SeqCst) == later && tokio::time::Instant::now() < deadline {
        total += sock.read(&mut buf).await.unwrap();
    }
    assert!(
        produced.load(Ordering::SeqCst) > later,
        "read {total} bytes, producer did not resume"
    );
    drop(sock);
}
