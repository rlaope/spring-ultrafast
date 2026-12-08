//! `bench-startup-probe <url> <dir> <cmd> [args...]`
//!
//! Starts `<cmd>` in `<dir>` (stdout/stderr discarded), polls `<url>` with a plain HTTP/1.1
//! `GET` every 2 ms until the response status is 200, then kills the server and exits 0.
//! `bench/run.sh` runs it under `hyperfine -N`, so the measured wall time is
//! "process start to first successful HTTP 200" plus a constant probe overhead (a few ms:
//! one process spawn and one SIGKILL, identical for every target).
//!
//! Exit 1 when the server exits early or no 200 arrives within 120 s.
//! The server is killed in every case.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(2);
const DEADLINE: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: bench-startup-probe <http://host:port/path> <dir> <cmd> [args...]");
        return ExitCode::from(2);
    }
    let (addr, host, path) = match parse_url(&args[0]) {
        Some(v) => v,
        None => {
            eprintln!("bench-startup-probe: unsupported url {}", args[0]);
            return ExitCode::from(2);
        }
    };
    let mut child = match Command::new(&args[2])
        .args(&args[3..])
        .current_dir(&args[1])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("bench-startup-probe: cannot start {}: {e}", args[2]);
            return ExitCode::from(1);
        }
    };
    let started = Instant::now();
    let code = loop {
        if get_status(addr, &host, &path) == Some(200) {
            break ExitCode::SUCCESS;
        }
        if let Ok(Some(status)) = child.try_wait() {
            eprintln!("bench-startup-probe: server exited early ({status})");
            break ExitCode::from(1);
        }
        if started.elapsed() > DEADLINE {
            eprintln!("bench-startup-probe: no HTTP 200 within {DEADLINE:?}");
            break ExitCode::from(1);
        }
        std::thread::sleep(POLL);
    };
    stop(&mut child);
    code
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// `http://host:port/path` → (socket address, Host header, path).
fn parse_url(url: &str) -> Option<(SocketAddr, String, String)> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let addr = authority.to_socket_addrs().ok()?.next()?;
    Some((addr, authority.to_string(), path))
}

/// One `GET`; the status code, or `None` when the connection or the response fails.
fn get_status(addr: SocketAddr, host: &str, path: &str) -> Option<u16> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut head = Vec::new();
    let mut buf = [0u8; 256];
    while !head.windows(2).any(|w| w == b"\r\n") {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let line = std::str::from_utf8(&head).ok()?.lines().next()?;
    let mut parts = line.split_whitespace();
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    parts.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_url_with_path_and_query() {
        let (addr, host, path) = parse_url("http://127.0.0.1:18080/owners?lastName=").unwrap();
        assert_eq!(addr.port(), 18080);
        assert_eq!(host, "127.0.0.1:18080");
        assert_eq!(path, "/owners?lastName=");
    }

    #[test]
    fn parses_url_without_path() {
        let (_, _, path) = parse_url("http://127.0.0.1:1").unwrap();
        assert_eq!(path, "/");
        assert!(parse_url("https://127.0.0.1:1/").is_none());
    }

    #[test]
    fn reads_status_from_a_live_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });
        assert_eq!(get_status(addr, "x", "/"), Some(503));
        server.join().unwrap();
    }
}
