//! Ports of Spring's `ResourceHttpRequestHandlerTests` (`servlet.resource`; nested classes
//! `ResourceHandlingTests`, `RangeRequestTests`, `HttpCachingTests`, `ResourceLocationTests`).
//!
//! The Spring fixtures (`test/` and `testalternatepath/` class path directories) are recreated in
//! a temporary directory with the same file contents; the handler is ultrafast's
//! `ResourceHandler` behind a `/**` mapping, driven through `Dispatcher::dispatch` (the path
//! within the mapping is the request path).
#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod};
use ultrafast_webmvc::{Dispatcher, Request, Response};

const CSS: &str = "h1 { color:red; }";
const JS: &str = "function foo() { console.log(\"hello world\"); }";

/// Creates `<tmp>/test`, `<tmp>/testalternatepath` and `<tmp>/testsecret` like Spring's fixtures.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "uf-webmvc-ported-resource-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let w = |p: &str, c: &str| {
            let f = root.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, c).unwrap();
        };
        w("test/foo.css", CSS);
        w("test/foo.txt", "Some text.");
        w("test/foo.html", "<!DOCTYPE html><html></html>");
        w("test/foo.bar", CSS);
        w("test/js/foo.js", JS);
        w("testalternatepath/baz.css", CSS);
        w("testalternatepath/js/baz.js", JS);
        w("testsecret/secret.txt", "big secret");
        Fixture { root }
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn dispatcher(&self) -> Dispatcher {
        Dispatcher::builder()
            .resources("/**", vec![self.dir("test"), self.dir("testalternatepath")])
            .expect("resource pattern")
            .build()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn handle(d: &Dispatcher, method: &str, path: &str, headers: &[(&str, &str)]) -> Response {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    let uri = format!("/{}", path.trim_start_matches('/'));
    let r = Request::new(HttpMethod::value_of(method), &uri, h, Bytes::new());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(r))
}

fn content_type(res: &Response) -> Option<&str> {
    res.headers().get_first("Content-Type")
}

fn assert_not_found(res: &Response) {
    assert_eq!(
        res.status().value(),
        404,
        "expected NoResourceFoundException"
    );
}

fn last_modified(p: &Path) -> String {
    httpdate::fmt_http_date(std::fs::metadata(p).unwrap().modified().unwrap())
}

// ------------------------------------------------------------------------ ResourceHandlingTests

#[test]
fn resource_http_request_handler_tests__serves_resource() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "foo.css", &[]);
    assert_eq!(content_type(&res), Some("text/css"));
    assert_eq!(res.body().len(), 17);
    assert_eq!(res.body_text(), CSS);
}

#[test]
fn resource_http_request_handler_tests__supports_head_requests() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "HEAD", "foo.css", &[]);
    assert_eq!(res.status().value(), 200);
    assert_eq!(content_type(&res), Some("text/css"));
    assert_eq!(res.headers().get_first("Content-Length"), Some("17"));
    assert!(res.body().is_empty());
}

#[test]
fn resource_http_request_handler_tests__supports_options_requests() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "OPTIONS", "foo.css", &[]);
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.headers().get_first("Allow"), Some("GET,HEAD,OPTIONS"));
}

#[test]
fn resource_http_request_handler_tests__serves_html_resources() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "foo.html", &[]);
    assert_eq!(content_type(&res), Some("text/html"));
}

#[test]
fn resource_http_request_handler_tests__get_media_type_with_favor_path_extension_off() {
    let f = Fixture::new();
    let res = handle(
        &f.dispatcher(),
        "GET",
        "foo.html",
        &[("Accept", "application/json,text/plain,*/*")],
    );
    assert_eq!(content_type(&res), Some("text/html"));
}

#[test]
fn resource_http_request_handler_tests__unsupported_http_method() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "POST", "foo.css", &[]);
    assert_eq!(
        res.status().value(),
        405,
        "HttpRequestMethodNotSupportedException"
    );
}

#[test]
fn resource_http_request_handler_tests__resource_not_found() {
    let f = Fixture::new();
    let d = f.dispatcher();
    for m in HttpMethod::values() {
        assert_not_found(&handle(&d, m.name(), "not-there.css", &[]));
    }
}

// ---------------------------------------------------------------------------- RangeRequestTests

#[test]
fn resource_http_request_handler_tests__supports_range_request() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "foo.css", &[]);
    assert_eq!(res.headers().get_first("Accept-Ranges"), Some("bytes"));
    assert_eq!(res.headers().get("Accept-Ranges").map(Vec::len), Some(1));
}

// ----------------------------------------------------------------------------- HttpCachingTests

#[test]
fn resource_http_request_handler_tests__default_caching_headers() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "foo.css", &[]);
    assert_eq!(
        res.headers().get_first("Last-Modified"),
        Some(last_modified(&f.dir("test/foo.css")).as_str())
    );
}

#[test]
fn resource_http_request_handler_tests__should_respond_with_modified_resource() {
    let f = Fixture::new();
    let modified = std::fs::metadata(f.dir("test/foo.css"))
        .unwrap()
        .modified()
        .unwrap();
    let before = httpdate::fmt_http_date(modified - std::time::Duration::from_secs(1));
    let res = handle(
        &f.dispatcher(),
        "GET",
        "foo.css",
        &[("If-Modified-Since", &before)],
    );
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), CSS);
}

// ------------------------------------------------------------------------ ResourceLocationTests

#[test]
fn resource_http_request_handler_tests__serves_resources_from_alternate_path() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "baz.css", &[]);
    assert_eq!(content_type(&res), Some("text/css"));
    assert_eq!(res.body().len(), 17);
    assert_eq!(res.body_text(), CSS);
}

#[test]
fn resource_http_request_handler_tests__serves_resources_from_sub_directory() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "js/foo.js", &[]);
    assert_eq!(content_type(&res), Some("text/javascript"));
    assert_eq!(res.body_text(), JS);
}

#[test]
fn resource_http_request_handler_tests__serves_resources_from_sub_directory_of_alternate_path() {
    let f = Fixture::new();
    let res = handle(&f.dispatcher(), "GET", "js/baz.js", &[]);
    assert_eq!(content_type(&res), Some("text/javascript"));
    assert_eq!(res.body_text(), JS);
}

#[test]
fn resource_http_request_handler_tests__should_reject_path_with_traversal() {
    let f = Fixture::new();
    let d = Dispatcher::builder()
        .resources("/**", vec![f.dir("test")])
        .unwrap()
        .build();
    let secret = f.dir("testsecret/secret.txt");
    let secret = secret.to_str().unwrap();
    for m in HttpMethod::values() {
        for p in [
            "../testsecret/secret.txt".to_string(),
            "test/../../testsecret/secret.txt".to_string(),
            ":/../../testsecret/secret.txt".to_string(),
            format!("file:{secret}"),
            format!("/file:{secret}"),
            format!("url:{secret}"),
            format!("/url:{secret}"),
            format!("/{secret}"),
            format!("////../..{secret}"),
            "/%2E%2E/testsecret/secret.txt".to_string(),
            "%2F%2F%2E%2E%2F%2Ftestsecret/secret.txt".to_string(),
        ] {
            let res = handle(&d, m.name(), &p, &[]);
            assert_not_found(&res);
            assert_ne!(res.body_text(), "big secret", "{p}");
        }
    }
}

#[test]
fn resource_http_request_handler_tests__ignore_invalid_escape_sequence() {
    let f = Fixture::new();
    assert_not_found(&handle(&f.dispatcher(), "GET", "/%foo%/bar.txt", &[]));
}

#[test]
fn resource_http_request_handler_tests__should_not_serve_directory() {
    let f = Fixture::new();
    assert_not_found(&handle(&f.dispatcher(), "GET", "js/", &[]));
}

#[test]
fn resource_http_request_handler_tests__should_not_serve_missing_resource_path() {
    let f = Fixture::new();
    assert_not_found(&handle(&f.dispatcher(), "GET", "", &[]));
}
