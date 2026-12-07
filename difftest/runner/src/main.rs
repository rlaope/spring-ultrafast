//! `difftest-runner`: sends every case of `difftest/cases/*.yaml` to two servers and compares
//! the normalized responses.
//!
//! ```text
//! difftest-runner --left http://localhost:18080 --right http://localhost:18081 \
//!     [--cases difftest/cases/hello] [--filter name-substring]
//! ```
//!
//! Case file format (one YAML list per file; files run in name order, cases in file order, so
//! stateful sequences such as POST-then-GET stay ordered):
//!
//! ```yaml
//! - name: greet with path variable
//!   method: GET            # default GET
//!   path: /greet/Ann
//!   headers: { Accept: application/json }
//!   body: '{"name":"bob"}' # string, or a YAML map/list sent as JSON
//!   ignore_headers: [Last-Modified]  # extra headers to ignore for this case
//!   ignore_body: false     # compare only status and headers
//! ```
//!
//! Normalization: status code (the reason phrase is ignored: Tomcat sends none), header names
//! case-insensitive, `Date`, `Server`, `Keep-Alive`, `Transfer-Encoding`, `Vary`-free trace
//! headers (`X-*` except those listed in `compare_headers`) dropped, `Content-Length` dropped
//! when either side is chunked; `Connection` compared only for `close`. JSON bodies compared
//! structurally, HTML/XML whitespace-normalized, other bodies byte for byte.
//! Exit code: 0 when every case matches, 1 on any difference, 2 on usage or I/O errors.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use yaml_rust2::{Yaml, YamlLoader};

/// One request.
#[derive(Debug, Clone)]
struct Case {
    file: String,
    name: String,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    ignore_headers: Vec<String>,
    ignore_body: bool,
}

/// A normalized response.
#[derive(Debug, Clone, PartialEq)]
struct Normalized {
    status: u16,
    headers: BTreeMap<String, Vec<String>>,
    body: Body,
}

#[derive(Debug, Clone, PartialEq)]
enum Body {
    Empty,
    Json(serde_json::Value),
    Text(String),
    Bytes(Vec<u8>),
}

fn yaml_str(y: &Yaml) -> Option<String> {
    match y {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn yaml_to_json(y: &Yaml) -> serde_json::Value {
    use serde_json::Value;
    match y {
        Yaml::String(s) => Value::String(s.clone()),
        Yaml::Integer(i) => Value::from(*i),
        Yaml::Real(r) => r.parse::<f64>().map(Value::from).unwrap_or(Value::Null),
        Yaml::Boolean(b) => Value::Bool(*b),
        Yaml::Array(a) => Value::Array(a.iter().map(yaml_to_json).collect()),
        Yaml::Hash(h) => Value::Object(
            h.iter()
                .filter_map(|(k, v)| yaml_str(k).map(|k| (k, yaml_to_json(v))))
                .collect(),
        ),
        _ => Value::Null,
    }
}

fn parse_cases(file: &Path) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let docs = YamlLoader::load_from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let fname = file
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("?")
        .to_string();
    let mut out = Vec::new();
    for doc in docs {
        let Yaml::Array(items) = doc else {
            return Err(format!("{fname}: the document must be a list of cases"));
        };
        for (i, item) in items.iter().enumerate() {
            let get = |k: &str| &item[k];
            let path =
                yaml_str(get("path")).ok_or_else(|| format!("{fname} case {i}: missing path"))?;
            let name = yaml_str(get("name")).unwrap_or_else(|| path.clone());
            let method = yaml_str(get("method"))
                .unwrap_or_else(|| "GET".into())
                .to_uppercase();
            let mut headers = Vec::new();
            if let Yaml::Hash(h) = get("headers") {
                for (k, v) in h {
                    if let (Some(k), Some(v)) = (yaml_str(k), yaml_str(v)) {
                        headers.push((k, v));
                    }
                }
            }
            let body = match get("body") {
                Yaml::BadValue | Yaml::Null => None,
                y @ (Yaml::Hash(_) | Yaml::Array(_)) => Some(yaml_to_json(y).to_string()),
                y => yaml_str(y),
            };
            let ignore_headers = match get("ignore_headers") {
                Yaml::Array(a) => a
                    .iter()
                    .filter_map(yaml_str)
                    .map(|s| s.to_ascii_lowercase())
                    .collect(),
                _ => Vec::new(),
            };
            let ignore_body = matches!(get("ignore_body"), Yaml::Boolean(true));
            out.push(Case {
                file: fname.clone(),
                name,
                method,
                path,
                headers,
                body,
                ignore_headers,
                ignore_body,
            });
        }
    }
    Ok(out)
}

const DROPPED: &[&str] = &["date", "server", "keep-alive", "transfer-encoding"];

fn is_trace_header(name: &str) -> bool {
    name.starts_with("x-") && !matches!(name, "x-content-type-options" | "x-frame-options")
}

fn normalize_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() && !out.ends_with('>') && c != '<' {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

fn normalize(
    status: u16,
    raw_headers: &reqwest::header::HeaderMap,
    body: &[u8],
    case: &Case,
    chunked_either: bool,
) -> Normalized {
    let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (k, v) in raw_headers {
        let name = k.as_str().to_ascii_lowercase();
        if DROPPED.contains(&name.as_str())
            || is_trace_header(&name)
            || case.ignore_headers.contains(&name)
        {
            continue;
        }
        if name == "content-length" && chunked_either {
            continue;
        }
        let value = String::from_utf8_lossy(v.as_bytes()).trim().to_string();
        if name == "connection" && !value.eq_ignore_ascii_case("close") {
            continue;
        }
        headers.entry(name).or_default().push(value);
    }
    let ct = raw_headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let body = if case.ignore_body || body.is_empty() {
        Body::Empty
    } else if ct.contains("json") {
        match serde_json::from_slice::<serde_json::Value>(body) {
            Ok(v) => Body::Json(v),
            Err(_) => Body::Text(String::from_utf8_lossy(body).into_owned()),
        }
    } else if ct.contains("html") || ct.contains("xml") {
        Body::Text(normalize_ws(&String::from_utf8_lossy(body)))
    } else if ct.starts_with("text/") || ct.is_empty() {
        Body::Text(String::from_utf8_lossy(body).into_owned())
    } else {
        Body::Bytes(body.to_vec())
    };
    Normalized {
        status,
        headers,
        body,
    }
}

struct Raw {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: Vec<u8>,
    chunked: bool,
}

async fn send(client: &reqwest::Client, base: &str, case: &Case) -> Result<Raw, String> {
    let method = reqwest::Method::from_bytes(case.method.as_bytes()).map_err(|e| e.to_string())?;
    let url = format!("{}{}", base.trim_end_matches('/'), case.path);
    let mut rb = client.request(method, &url);
    for (k, v) in &case.headers {
        rb = rb.header(k, v);
    }
    if let Some(b) = &case.body {
        rb = rb.body(b.clone());
    }
    let res = rb.send().await.map_err(|e| format!("{url}: {e}"))?;
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    let chunked = headers
        .get(reqwest::header::TRANSFER_ENCODING)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"chunked"));
    let body = res
        .bytes()
        .await
        .map_err(|e| format!("{url}: {e}"))?
        .to_vec();
    Ok(Raw {
        status,
        headers,
        body,
        chunked,
    })
}

fn describe_diff(l: &Normalized, r: &Normalized) -> Vec<String> {
    let mut out = Vec::new();
    if l.status != r.status {
        out.push(format!("status: left {} != right {}", l.status, r.status));
    }
    let names: std::collections::BTreeSet<&String> =
        l.headers.keys().chain(r.headers.keys()).collect();
    for n in names {
        let (a, b) = (l.headers.get(n), r.headers.get(n));
        if a != b {
            out.push(format!("header {n}: left {a:?} != right {b:?}"));
        }
    }
    if l.body != r.body {
        let show = |b: &Body| match b {
            Body::Empty => "<empty>".to_string(),
            Body::Json(v) => v.to_string(),
            Body::Text(t) => t.clone(),
            Body::Bytes(b) => format!("<{} bytes>", b.len()),
        };
        out.push(format!(
            "body:\n      left:  {}\n      right: {}",
            show(&l.body),
            show(&r.body)
        ));
    }
    out
}

struct Args {
    left: String,
    right: String,
    cases: PathBuf,
    filter: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut left = None;
    let mut right = None;
    let mut cases = PathBuf::from("difftest/cases");
    let mut filter = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = |n: &str| it.next().ok_or_else(|| format!("{n} needs a value"));
        match a.as_str() {
            "--left" => left = Some(val("--left")?),
            "--right" => right = Some(val("--right")?),
            "--cases" => cases = PathBuf::from(val("--cases")?),
            "--filter" => filter = Some(val("--filter")?),
            "-h" | "--help" => {
                return Err("usage: difftest-runner --left URL --right URL [--cases DIR|FILE] [--filter TEXT]".into());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        left: left.ok_or("--left is required")?,
        right: right.ok_or("--right is required")?,
        cases,
        filter,
    })
}

fn case_files(p: &Path) -> Result<Vec<PathBuf>, String> {
    if p.is_file() {
        return Ok(vec![p.to_path_buf()]);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml" || e == "yml"))
        .collect();
    files.sort();
    Ok(files)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut cases = Vec::new();
    let files = match case_files(&args.cases) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    for f in files {
        match parse_cases(&f) {
            Ok(c) => cases.extend(c),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        }
    }
    if let Some(f) = &args.filter {
        cases.retain(|c| c.name.contains(f.as_str()));
    }
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let (mut same, mut different, mut errors) = (0, 0, 0);
    for case in &cases {
        let (l, r) = (
            send(&client, &args.left, case).await,
            send(&client, &args.right, case).await,
        );
        let (l, r) = match (l, r) {
            (Ok(l), Ok(r)) => (l, r),
            (l, r) => {
                errors += 1;
                println!(
                    "ERROR [{}] {}: left {:?} right {:?}",
                    case.file,
                    case.name,
                    l.err(),
                    r.err()
                );
                continue;
            }
        };
        let chunked = l.chunked || r.chunked;
        let ln = normalize(l.status, &l.headers, &l.body, case, chunked);
        let rn = normalize(r.status, &r.headers, &r.body, case, chunked);
        let diffs = describe_diff(&ln, &rn);
        if diffs.is_empty() {
            same += 1;
            println!(
                "ok   [{}] {} {} {} -> {}",
                case.file, case.name, case.method, case.path, ln.status
            );
        } else {
            different += 1;
            println!(
                "DIFF [{}] {} {} {}",
                case.file, case.name, case.method, case.path
            );
            for d in diffs {
                println!("    {d}");
            }
        }
    }
    println!(
        "\n{} cases: {same} identical, {different} different, {errors} errors",
        cases.len()
    );
    if different == 0 && errors == 0 && !cases.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_normalization_ignores_layout() {
        assert_eq!(
            normalize_ws("<p>\n  a   b\n</p>\n"),
            normalize_ws("<p>a b</p>")
        );
    }

    #[test]
    fn trace_headers_are_dropped() {
        assert!(is_trace_header("x-request-id"));
        assert!(!is_trace_header("x-frame-options"));
        assert!(!is_trace_header("location"));
    }
}
