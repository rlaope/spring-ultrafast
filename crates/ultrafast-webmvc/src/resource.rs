//! Static resources. Spring: `ResourceHttpRequestHandler` (+ Spring Boot's default `/**`
//! mapping to the static locations and the `index.html` welcome page).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use ultrafast_web::{HttpHeaders, HttpMethod, MediaType, PathContainer, PathPattern};

use crate::error::{HandlerError, MvcError};
use crate::reply::Reply;
use crate::request::Request;

/// Spring: `ResourceHandlerUtils#normalizeInputPath` (`\` to `/`, duplicate slashes
/// collapsed, leading slashes and control characters removed).
pub fn normalize_input_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut out = String::with_capacity(path.len());
    let mut prev_slash = false;
    for c in path.chars() {
        if c == '/' {
            if !prev_slash {
                out.push(c);
            }
            prev_slash = true;
        } else {
            out.push(c);
            prev_slash = false;
        }
    }
    out.trim_start_matches(|c: char| c == '/' || c.is_control() || c == ' ')
        .to_string()
}

/// Spring: `ResourceHandlerUtils#isInvalidPath`: rejects `..` segments, URLs and absolute
/// paths, also after one round of decoding (Spring's `isInvalidEncodedPath`).
pub fn is_invalid_path(path: &str) -> bool {
    let check = |p: &str| {
        p.contains("WEB-INF")
            || p.contains("META-INF")
            || p.contains(':')
            || p.starts_with('/')
            || p.contains('\0')
            || p.split(['/', '\\']).any(|s| s == "..")
    };
    if check(path) {
        return true;
    }
    match ultrafast_web::util::uri_decode(path) {
        Ok(decoded) => check(&decoded) || decoded.contains('\\'),
        Err(_) => true,
    }
}

/// The `Content-Type` for a file name, as a servlet container's mime mapping gives it.
pub fn media_type_for(path: &Path) -> MediaType {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let t = match ext.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };
    MediaType::parse_media_type(t).unwrap_or_else(|_| MediaType::application_octet_stream())
}

/// One resource handler: a URL pattern served from directories.
#[derive(Clone, Debug)]
pub struct ResourceHandler {
    pattern: PathPattern,
    locations: Arc<Vec<PathBuf>>,
    packed: Arc<BTreeMap<String, &'static [u8]>>,
    cache_control: Option<Arc<str>>,
}

impl ResourceHandler {
    /// A handler for `pattern` (e.g. `/**`) over `locations`.
    pub fn new(pattern: PathPattern, locations: Vec<PathBuf>) -> Self {
        ResourceHandler {
            pattern,
            locations: Arc::new(locations),
            packed: Arc::default(),
            cache_control: None,
        }
    }

    /// Resources embedded in a translated application's classpath.
    pub fn packed(
        pattern: PathPattern,
        files: BTreeMap<String, &'static [u8]>,
        cache_control: Option<Arc<str>>,
    ) -> Self {
        Self {
            pattern,
            packed: Arc::new(files),
            locations: Arc::default(),
            cache_control,
        }
    }

    /// Whether this handler serves a static welcome resource.
    pub fn has_index(&self) -> bool {
        self.pattern.get_pattern_string() == "/**"
            && (self.packed.contains_key("index.html") || self.resolve("index.html").is_some())
    }

    /// The URL pattern.
    pub fn pattern(&self) -> &PathPattern {
        &self.pattern
    }

    /// Finds a readable file for the (raw) path within the mapping.
    pub fn resolve(&self, path_within: &str) -> Option<PathBuf> {
        let path = normalize_input_path(path_within);
        if path.is_empty() || is_invalid_path(&path) {
            return None;
        }
        let decoded = ultrafast_web::util::uri_decode(&path).ok()?;
        for loc in self.locations.iter() {
            let candidate = loc.join(&decoded);
            if let (Ok(base), Ok(file)) = (loc.canonicalize(), candidate.canonicalize())
                && file.starts_with(&base)
                && file.is_file()
            {
                return Some(file);
            }
        }
        None
    }

    /// Spring: `ResourceHttpRequestHandler#handleRequest` (404 is `NoResourceFoundException`
    /// with the path within the mapping).
    pub fn handle(&self, req: &Request, path: &PathContainer) -> Result<Reply, HandlerError> {
        let within = self
            .pattern
            .extract_path_within_pattern(path)
            .value()
            .to_string();
        self.handle_path(req, &within)
    }

    pub(crate) fn handle_path(&self, req: &Request, within: &str) -> Result<Reply, HandlerError> {
        let path = normalize_input_path(within);
        let path = req
            .requested_url_session()
            .and_then(|id| path.strip_suffix(id))
            .and_then(|path| path.strip_suffix(";jsessionid="))
            .unwrap_or(&path);
        if !is_invalid_path(path)
            && let Ok(decoded) = ultrafast_web::util::uri_decode(path)
            && let Some(&data) = self.packed.get(&decoded)
        {
            if let Some(reply) = check_method(req)? {
                return Ok(reply);
            }
            let mut reply = Reply::bytes(
                bytes::Bytes::from_static(data),
                Some(media_type_for(Path::new(&decoded))),
            )
            .with_header("Accept-Ranges", "bytes");
            if let Some(value) = &self.cache_control {
                reply = reply.with_header(HttpHeaders::CACHE_CONTROL, value.to_string());
            }
            return Ok(reply);
        }
        let Some(file) = self.resolve(within) else {
            return Err(MvcError::NoResourceFound {
                method: req.method().clone(),
                uri: req.path().to_string(),
                path: within.to_owned(),
            }
            .into());
        };
        serve_file(req, &file)
    }
}

fn check_method(req: &Request) -> Result<Option<Reply>, HandlerError> {
    match req.method() {
        HttpMethod::OPTIONS => Ok(Some(
            Reply::empty().with_header(HttpHeaders::ALLOW, "GET,HEAD,OPTIONS"),
        )),
        HttpMethod::GET | HttpMethod::HEAD => Ok(None),
        method => Err(MvcError::MethodNotSupported {
            method: method.clone(),
            supported: vec![HttpMethod::GET, HttpMethod::HEAD],
        }
        .into()),
    }
}

/// Writes a file like `ResourceHttpRequestHandler`: `OPTIONS` gets `Allow`, methods other
/// than `GET`/`HEAD` get 405, `If-Modified-Since` may give 304.
pub fn serve_file(req: &Request, file: &Path) -> Result<Reply, HandlerError> {
    if let Some(reply) = check_method(req)? {
        return Ok(reply);
    }
    let meta = std::fs::metadata(file)?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| UNIX_EPOCH + std::time::Duration::from_secs(d.as_secs()));
    if let (Some(m), Some(since)) = (modified, req.header("If-Modified-Since"))
        && let Ok(since) = httpdate::parse_http_date(since)
        && m <= since
    {
        return Ok(Reply::empty().with_status(304u16));
    }
    let bytes = std::fs::read(file)?;
    let mut reply = Reply::bytes(bytes, Some(media_type_for(file)));
    if let Some(m) = modified {
        reply = reply.with_header(HttpHeaders::LAST_MODIFIED, httpdate::fmt_http_date(m));
    }
    Ok(reply.with_header("Accept-Ranges", "bytes"))
}
