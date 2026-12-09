use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener as StdListener};
use std::panic::catch_unwind;
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::{Buf, BufMut, Bytes, BytesMut};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Incoming};
use hyper::header::{CONNECTION, HeaderName, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, Version};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, oneshot};

const REQUEST_LIMIT: usize = 10 * 1024 * 1024;
const RESPONSE_LIMIT: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CONNECTIONS: usize = 1024;
const MAX_DISPATCHES: usize = 128;

// Rust lends the request bytes and an empty exchange slot to Java only for this call.
// The callback may call uf_reply synchronously once, but may not retain either pointer.
type Dispatch = extern "C" fn(*const u8, i32, *mut Reply);
struct Reply(Option<Bytes>);
struct Server {
    port: u16,
    shutdown: Option<oneshot::Sender<()>>,
    thread: JoinHandle<()>,
}

fn field(out: &mut BytesMut, value: &[u8]) {
    // All fields are bounded by the HTTP header/body limits before reaching here.
    out.put_u32(value.len() as u32);
    out.put_slice(value);
}

fn take_field(input: &mut Bytes) -> Option<Bytes> {
    let len = input.try_get_u32().ok()? as usize;
    (len <= input.len()).then(|| input.split_to(len))
}

fn decode_response(mut input: Bytes) -> Option<Response<Full<Bytes>>> {
    let status = StatusCode::from_u16(input.try_get_u32().ok()?.try_into().ok()?).ok()?;
    let count = input.try_get_u32().ok()?;
    let mut response = Response::builder().status(status);
    for _ in 0..count {
        let name = HeaderName::from_bytes(&take_field(&mut input)?).ok()?;
        let value = HeaderValue::from_maybe_shared(take_field(&mut input)?).ok()?;
        // The Rust HTTP engine alone controls framing. Content-Length is set by
        // Tomcat's servlet layer (including for HEAD) and validated below.
        match name.as_str() {
            "connection" | "transfer-encoding" | "upgrade" | "trailer" => continue,
            "content-length" => {
                value.to_str().ok()?.parse::<usize>().ok()?;
                response = response.header(name, value);
            }
            _ => response = response.header(name, value),
        }
    }
    // Mirror Tomcat Http11Processor.statusDropsConnection for servlet responses.
    // Hyper still performs the actual connection shutdown and HTTP framing.
    if matches!(
        status.as_u16(),
        400 | 408 | 411 | 413 | 414 | 500 | 501 | 503
    ) {
        response = response.header(CONNECTION, "close");
    }
    response.body(Full::new(input)).ok()
}

fn failure(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("close"));
    response
}

async fn request(
    req: Request<Incoming>,
    remote: SocketAddr,
    local: SocketAddr,
    dispatch: Dispatch,
    dispatches: &Semaphore,
) -> Response<Full<Bytes>> {
    if req.version() != Version::HTTP_11 && req.version() != Version::HTTP_10 {
        return failure(StatusCode::HTTP_VERSION_NOT_SUPPORTED);
    }
    if req.method() == Method::CONNECT || req.headers().contains_key("upgrade") {
        return failure(StatusCode::NOT_IMPLEMENTED);
    }
    let (head, body) = req.into_parts();
    let body =
        match tokio::time::timeout(TIMEOUT, Limited::new(body, REQUEST_LIMIT).collect()).await {
            Ok(Ok(value)) if value.trailers().is_none() => value.to_bytes(),
            Ok(Ok(_)) => return failure(StatusCode::NOT_IMPLEMENTED),
            Ok(Err(e)) if e.is::<http_body_util::LengthLimitError>() => {
                return failure(StatusCode::PAYLOAD_TOO_LARGE);
            }
            Ok(Err(_)) => return failure(StatusCode::BAD_REQUEST),
            Err(_) => return failure(StatusCode::REQUEST_TIMEOUT),
        };
    let mut frame = BytesMut::with_capacity(512 + body.len());
    field(&mut frame, head.method.as_str().as_bytes());
    field(&mut frame, head.uri.path().as_bytes());
    match head.uri.query() {
        Some(query) => field(&mut frame, query.as_bytes()),
        None => frame.put_u32(u32::MAX),
    }
    field(
        &mut frame,
        head.uri
            .authority()
            .map_or(b"".as_slice(), |a| a.as_str().as_bytes()),
    );
    frame.put_u32(u32::from(head.version == Version::HTTP_11));
    field(&mut frame, remote.ip().to_string().as_bytes());
    frame.put_u32(remote.port().into());
    field(&mut frame, local.ip().to_string().as_bytes());
    frame.put_u32(local.port().into());
    frame.put_u32(head.headers.len() as u32);
    for (name, value) in &head.headers {
        field(&mut frame, name.as_str().as_bytes());
        field(&mut frame, value.as_bytes());
    }
    frame.put(body);

    let Ok(_permit) = dispatches.acquire().await else {
        return failure(StatusCode::SERVICE_UNAVAILABLE);
    };
    let is_head = head.method == Method::HEAD;
    tokio::task::spawn_blocking(move || {
        let mut reply = Reply(None);
        dispatch(frame.as_ptr(), frame.len() as i32, &mut reply);
        let Some(mut response) = reply.0.and_then(decode_response) else {
            return failure(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let status = response.status();
        if status.is_informational() || status == StatusCode::NO_CONTENT {
            response.headers_mut().remove("content-length");
        } else if !is_head && status != StatusCode::NOT_MODIFIED {
            let size = response.body().size_hint().exact();
            if response
                .headers()
                .get("content-length")
                .is_some_and(|len| len.to_str().ok().and_then(|s| s.parse().ok()) != size)
            {
                return failure(StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
        if is_head || status == StatusCode::NO_CONTENT || status == StatusCode::NOT_MODIFIED {
            *response.body_mut() = Full::new(Bytes::new());
        }
        response
    })
    .await
    .unwrap_or_else(|_| failure(StatusCode::INTERNAL_SERVER_ERROR))
}

async fn serve(listener: TcpListener, dispatch: Dispatch, mut shutdown: oneshot::Receiver<()>) {
    // Same Hyper/Tokio connection and shutdown primitives as ultrafast-webmvc,
    // fixed to HTTP/1 and with the dispatcher replaced by the servlet upcall.
    let graceful = GracefulShutdown::new();
    let http = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(20))
        .max_buf_size(8192)
        .clone();
    let dispatches = std::sync::Arc::new(Semaphore::new(MAX_DISPATCHES));
    let sockets = std::sync::Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        tokio::select! {
            biased;
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                let Ok((socket, remote)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let (Ok(permit), Ok(local)) = (sockets.clone().try_acquire_owned(), socket.local_addr()) else { continue };
                let _ = socket.set_nodelay(true);
                let gate = dispatches.clone();
                let service = service_fn(move |req| {
                    let gate = gate.clone();
                    async move { Ok::<_, std::convert::Infallible>(request(req, remote, local, dispatch, &gate).await) }
                });
                let conn = graceful.watch(http.serve_connection(TokioIo::new(socket), service));
                tokio::spawn(async move {
                    let _permit = permit;
                    let _ = conn.await;
                });
            }
        }
    }
    drop(listener);
    let _ = tokio::time::timeout(TIMEOUT, graceful.shutdown()).await;
}

fn start(address: IpAddr, port: u16, dispatch: Dispatch) -> io::Result<Server> {
    let listener = StdListener::bind((address, port))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(MAX_DISPATCHES)
        .enable_all()
        .build()?;
    let listener = {
        let _enter = runtime.enter();
        TcpListener::from_std(listener)?
    };
    let (tx, rx) = oneshot::channel();
    let thread = std::thread::Builder::new()
        .name("ultrafast-http".into())
        .spawn(move || runtime.block_on(serve(listener, dispatch, rx)))?;
    Ok(Server {
        port,
        shutdown: Some(tx),
        thread,
    })
}

// The ABI uses void pointers for opaque Rust-owned handles (FFM ADDRESS).
// Java serializes all lifecycle calls and closes the upcall arena only after join.
#[unsafe(no_mangle)]
unsafe extern "C" fn uf_start(
    address: *const u8,
    len: i32,
    port: i32,
    dispatch: Option<Dispatch>,
) -> *mut Server {
    catch_unwind(|| {
        if address.is_null() || !(1..=64).contains(&len) {
            return std::ptr::null_mut();
        }
        // SAFETY: Java passes a live confined native segment of exactly len bytes for this call.
        let bytes = unsafe { std::slice::from_raw_parts(address, len as usize) };
        let Some(address) = std::str::from_utf8(bytes).ok().and_then(|s| s.parse().ok()) else {
            return std::ptr::null_mut();
        };
        let (Ok(port), Some(dispatch)) = (u16::try_from(port), dispatch) else {
            return std::ptr::null_mut();
        };
        match start(address, port, dispatch) {
            Ok(server) => Box::into_raw(Box::new(server)),
            Err(error) => {
                eprintln!("Ultrafast starter: bind/start {address}:{port}: {error}");
                std::ptr::null_mut()
            }
        }
    })
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn uf_port(server: *const Server) -> i32 {
    // SAFETY: same live handle from uf_start, serialized by the Java owner.
    unsafe { server.as_ref() }.map_or(-1, |s| s.port.into())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn uf_pause(server: *mut Server) {
    // SAFETY: Java serializes lifecycle calls and owns this handle until uf_stop.
    if let Some(tx) = unsafe { server.as_mut() }.and_then(|server| server.shutdown.take()) {
        let _ = tx.send(());
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn uf_stop(server: *mut Server) {
    if server.is_null() {
        return;
    }
    // SAFETY: Java passes the original Box pointer exactly once, without concurrent lifecycle calls.
    let mut server = unsafe { Box::from_raw(server) };
    if let Some(tx) = server.shutdown.take() {
        let _ = tx.send(());
    }
    // A Tokio runtime waits for already-running blocking upcalls on drop. The join
    // must finish before Java releases the callback stub, even on connection timeout.
    let _ = server.thread.join();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn uf_reply(reply: *mut Reply, bytes: *const u8, len: i32) -> i32 {
    if bytes.is_null() || !(8..=RESPONSE_LIMIT as i32).contains(&len) {
        return 0;
    }
    // SAFETY: the slot lives on this upcall's Rust stack; Java never retains it or
    // shares it with another thread. The source segment remains live for this copy.
    let (Some(reply), bytes) = (unsafe {
        (
            reply.as_mut(),
            std::slice::from_raw_parts(bytes, len as usize),
        )
    }) else {
        return 0;
    };
    if reply.0.is_some() {
        return 0;
    }
    reply.0 = Some(Bytes::copy_from_slice(bytes));
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_is_copied_once_and_invalid_lengths_are_refused() {
        let mut reply = Reply(None);
        let mut data = [0, 0, 0, 200, 0, 0, 0, 0];
        // SAFETY: both pointers refer to live, disjoint local allocations.
        unsafe {
            assert_eq!(uf_reply(&mut reply, data.as_ptr(), -1), 0);
            assert_eq!(uf_reply(&mut reply, data.as_ptr(), data.len() as i32), 1);
            data[3] = 0;
            assert_eq!(uf_reply(&mut reply, data.as_ptr(), data.len() as i32), 0);
        }
        assert_eq!(
            decode_response(reply.0.unwrap()).unwrap().status(),
            StatusCode::OK
        );
    }

    #[test]
    fn closes_connection_on_tomcat_error_statuses() {
        for (status, closes) in [(200_u32, false), (400, true), (404, false), (500, true)] {
            let mut frame = BytesMut::new();
            frame.put_u32(status);
            frame.put_u32(0);
            let response = decode_response(frame.freeze()).unwrap();
            assert_eq!(response.headers().get(CONNECTION).is_some(), closes);
        }
    }

    #[test]
    fn truncated_frames_are_rejected() {
        let input = Bytes::from_static(&[0, 0, 0, 200, 0, 0, 0, 1, 0, 0, 0, 8, b'x']);
        assert!(decode_response(input).is_none());
    }
}
