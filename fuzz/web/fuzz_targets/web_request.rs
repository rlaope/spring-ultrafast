//! Fuzzes path pattern parsing/matching and request parsing + dispatch.
//!
//! Input layout: `pattern \n path \n header-lines... \n\n body`. The pattern is parsed and, when
//! valid, matched against the path (match, extract, start-of-path, within-pattern, combine).
//! The whole input also becomes a request dispatched through a dispatcher with JSON, text and
//! param-converting handlers. Nothing may panic.
#![no_main]

use std::sync::Arc;

use bytes::Bytes;
use libfuzzer_sys::fuzz_target;
use ultrafast_web::{HttpHeaders, HttpMethod, PathContainer, PathPatternParser, UriComponentsBuilder};
use ultrafast_webmvc::condition::RequestMappingInfo;
use ultrafast_webmvc::{Dispatcher, HandlerMethod, Invocation, Reply, Request};

fn handler(name: &str, f: fn(Invocation) -> Result<Reply, ultrafast_webmvc::HandlerError>) -> HandlerMethod {
    HandlerMethod {
        name: name.to_string(),
        mapping: RequestMappingInfo::default(),
        response_status: None,
        invoke: Arc::new(move |inv| Box::pin(async move { f(inv) })),
    }
}

fn dispatcher() -> &'static Dispatcher {
    static D: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let route = |p: &str, m: &[HttpMethod]| RequestMappingInfo::paths(&[p]).methods(m).build().unwrap();
        Dispatcher::builder()
            .route(
                route("/greet/{name}", &[HttpMethod::GET]),
                handler("greet", |inv| {
                    let n: String = ultrafast_webmvc::args::path_variable(&inv, "name")?;
                    Ok(Reply::value(n))
                }),
            )
            .route(
                route("/add", &[HttpMethod::GET]),
                handler("add", |inv| {
                    let a: i64 = ultrafast_webmvc::args::request_param(&inv, "a", None)?;
                    let b: i64 = ultrafast_webmvc::args::request_param(&inv, "b", Some("0"))?;
                    Ok(Reply::value(a.wrapping_add(b)))
                }),
            )
            .route(
                route("/json/{*rest}", &[HttpMethod::POST, HttpMethod::PUT]),
                handler("json", |inv| {
                    let v: Option<std::collections::BTreeMap<String, u32>> =
                        ultrafast_webmvc::args::request_body(&inv, false)?;
                    let _ = ultrafast_webmvc::args::cookie_value_opt::<String>(&inv, "s", None)?;
                    let _ = ultrafast_webmvc::args::request_header_opt::<u16>(&inv, "X-N", None)?;
                    Ok(Reply::value(v.map(|m| m.len()).unwrap_or(0)))
                }),
            )
            .resources("/**", vec![std::env::temp_dir().join("ultrafast-web-fuzz-static")])
            .unwrap()
            .build()
    })
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.splitn(3, '\n');
    let pattern = lines.next().unwrap_or("");
    let path = lines.next().unwrap_or("");
    let rest = lines.next().unwrap_or("");

    // Path patterns.
    let container = PathContainer::parse_path(path);
    let _ = container.value();
    for case_sensitive in [true, false] {
        let mut parser = PathPatternParser::new();
        parser.set_case_sensitive(case_sensitive);
        if let Ok(p) = parser.parse(pattern) {
            let _ = p.try_matches(&container);
            let _ = p.try_match_and_extract(&container);
            let _ = p.match_start_of_path(&container);
            let _ = p.extract_path_within_pattern(&container);
            if let Ok(other) = parser.parse(path) {
                let _ = p.combine(&other);
                let _ = p.cmp(&other);
            }
        }
    }
    let _ = UriComponentsBuilder::from_uri_string(path).map(|b| b.build().encode().to_uri_string());

    // Request parsing and dispatch.
    let (head, body) = rest.split_once("\n\n").unwrap_or((rest, ""));
    let mut headers = HttpHeaders::new();
    let mut method = HttpMethod::GET;
    for (i, line) in head.lines().enumerate() {
        if i == 0 && !line.contains(':') {
            method = HttpMethod::value_of(line.trim());
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.add(k.trim(), v.trim());
        }
    }
    let uri = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let req = Request::new(method, &uri, headers, Bytes::from(body.as_bytes().to_vec()));
    let _ = req.content_type();
    let res = futures_executor::block_on(dispatcher().dispatch(req));
    assert!(res.status().value() >= 100);
});
