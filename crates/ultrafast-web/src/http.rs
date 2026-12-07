//! HTTP model types. Spring: `org.springframework.http` (`HttpStatus`, `HttpMethod`,
//! `HttpHeaders`, `MediaType`, `CacheControl`, `ResponseEntity`, `ProblemDetail`).

use std::cmp::Ordering;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

macro_rules! statuses {
    ($($name:ident = $code:literal, $series:ident, $reason:literal;)*) => {
        /// Spring: `org.springframework.http.HttpStatus`.
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum HttpStatus {
            $(
                #[doc = concat!("`", stringify!($code), " ", $reason, "`")]
                $name,
            )*
        }

        impl HttpStatus {
            /// Every constant, in declaration order (Spring: `HttpStatus.values()`).
            pub const VALUES: &'static [HttpStatus] = &[$(HttpStatus::$name),*];

            /// Spring: `HttpStatus#value`.
            pub fn value(&self) -> u16 {
                match self { $(HttpStatus::$name => $code),* }
            }

            /// Spring: `HttpStatus#name` (the Java constant name).
            pub fn name(&self) -> &'static str {
                match self { $(HttpStatus::$name => stringify!($name)),* }
            }

            /// Spring: `HttpStatus#getReasonPhrase`.
            pub fn reason_phrase(&self) -> &'static str {
                match self { $(HttpStatus::$name => $reason),* }
            }

            /// Spring: `HttpStatus#series`.
            pub fn series(&self) -> Series {
                match self { $(HttpStatus::$name => Series::$series),* }
            }
        }
    };
}

statuses! {
    CONTINUE = 100, INFORMATIONAL, "Continue";
    SWITCHING_PROTOCOLS = 101, INFORMATIONAL, "Switching Protocols";
    PROCESSING = 102, INFORMATIONAL, "Processing";
    EARLY_HINTS = 103, INFORMATIONAL, "Early Hints";
    OK = 200, SUCCESSFUL, "OK";
    CREATED = 201, SUCCESSFUL, "Created";
    ACCEPTED = 202, SUCCESSFUL, "Accepted";
    NON_AUTHORITATIVE_INFORMATION = 203, SUCCESSFUL, "Non-Authoritative Information";
    NO_CONTENT = 204, SUCCESSFUL, "No Content";
    RESET_CONTENT = 205, SUCCESSFUL, "Reset Content";
    PARTIAL_CONTENT = 206, SUCCESSFUL, "Partial Content";
    MULTI_STATUS = 207, SUCCESSFUL, "Multi-Status";
    ALREADY_REPORTED = 208, SUCCESSFUL, "Already Reported";
    IM_USED = 226, SUCCESSFUL, "IM Used";
    MULTIPLE_CHOICES = 300, REDIRECTION, "Multiple Choices";
    MOVED_PERMANENTLY = 301, REDIRECTION, "Moved Permanently";
    FOUND = 302, REDIRECTION, "Found";
    SEE_OTHER = 303, REDIRECTION, "See Other";
    NOT_MODIFIED = 304, REDIRECTION, "Not Modified";
    TEMPORARY_REDIRECT = 307, REDIRECTION, "Temporary Redirect";
    PERMANENT_REDIRECT = 308, REDIRECTION, "Permanent Redirect";
    BAD_REQUEST = 400, CLIENT_ERROR, "Bad Request";
    UNAUTHORIZED = 401, CLIENT_ERROR, "Unauthorized";
    PAYMENT_REQUIRED = 402, CLIENT_ERROR, "Payment Required";
    FORBIDDEN = 403, CLIENT_ERROR, "Forbidden";
    NOT_FOUND = 404, CLIENT_ERROR, "Not Found";
    METHOD_NOT_ALLOWED = 405, CLIENT_ERROR, "Method Not Allowed";
    NOT_ACCEPTABLE = 406, CLIENT_ERROR, "Not Acceptable";
    PROXY_AUTHENTICATION_REQUIRED = 407, CLIENT_ERROR, "Proxy Authentication Required";
    REQUEST_TIMEOUT = 408, CLIENT_ERROR, "Request Timeout";
    CONFLICT = 409, CLIENT_ERROR, "Conflict";
    GONE = 410, CLIENT_ERROR, "Gone";
    LENGTH_REQUIRED = 411, CLIENT_ERROR, "Length Required";
    PRECONDITION_FAILED = 412, CLIENT_ERROR, "Precondition Failed";
    CONTENT_TOO_LARGE = 413, CLIENT_ERROR, "Content Too Large";
    PAYLOAD_TOO_LARGE = 413, CLIENT_ERROR, "Payload Too Large";
    URI_TOO_LONG = 414, CLIENT_ERROR, "URI Too Long";
    UNSUPPORTED_MEDIA_TYPE = 415, CLIENT_ERROR, "Unsupported Media Type";
    REQUESTED_RANGE_NOT_SATISFIABLE = 416, CLIENT_ERROR, "Requested range not satisfiable";
    EXPECTATION_FAILED = 417, CLIENT_ERROR, "Expectation Failed";
    I_AM_A_TEAPOT = 418, CLIENT_ERROR, "I'm a teapot";
    MISDIRECTED_REQUEST = 421, CLIENT_ERROR, "Misdirected Request";
    UNPROCESSABLE_CONTENT = 422, CLIENT_ERROR, "Unprocessable Content";
    UNPROCESSABLE_ENTITY = 422, CLIENT_ERROR, "Unprocessable Entity";
    LOCKED = 423, CLIENT_ERROR, "Locked";
    FAILED_DEPENDENCY = 424, CLIENT_ERROR, "Failed Dependency";
    TOO_EARLY = 425, CLIENT_ERROR, "Too Early";
    UPGRADE_REQUIRED = 426, CLIENT_ERROR, "Upgrade Required";
    PRECONDITION_REQUIRED = 428, CLIENT_ERROR, "Precondition Required";
    TOO_MANY_REQUESTS = 429, CLIENT_ERROR, "Too Many Requests";
    REQUEST_HEADER_FIELDS_TOO_LARGE = 431, CLIENT_ERROR, "Request Header Fields Too Large";
    UNAVAILABLE_FOR_LEGAL_REASONS = 451, CLIENT_ERROR, "Unavailable For Legal Reasons";
    INTERNAL_SERVER_ERROR = 500, SERVER_ERROR, "Internal Server Error";
    NOT_IMPLEMENTED = 501, SERVER_ERROR, "Not Implemented";
    BAD_GATEWAY = 502, SERVER_ERROR, "Bad Gateway";
    SERVICE_UNAVAILABLE = 503, SERVER_ERROR, "Service Unavailable";
    GATEWAY_TIMEOUT = 504, SERVER_ERROR, "Gateway Timeout";
    HTTP_VERSION_NOT_SUPPORTED = 505, SERVER_ERROR, "HTTP Version not supported";
    VARIANT_ALSO_NEGOTIATES = 506, SERVER_ERROR, "Variant Also Negotiates";
    INSUFFICIENT_STORAGE = 507, SERVER_ERROR, "Insufficient Storage";
    LOOP_DETECTED = 508, SERVER_ERROR, "Loop Detected";
    BANDWIDTH_LIMIT_EXCEEDED = 509, SERVER_ERROR, "Bandwidth Limit Exceeded";
    NOT_EXTENDED = 510, SERVER_ERROR, "Not Extended";
    NETWORK_AUTHENTICATION_REQUIRED = 511, SERVER_ERROR, "Network Authentication Required";
}

impl HttpStatus {
    /// Spring: `HttpStatus#resolve`. Deprecated aliases (`PAYLOAD_TOO_LARGE`,
    /// `UNPROCESSABLE_ENTITY`) are never returned when a current constant exists.
    pub fn resolve(code: u16) -> Option<HttpStatus> {
        Self::VALUES.iter().copied().find(|s| s.value() == code)
    }

    /// Spring: `HttpStatus#valueOf` (`Err` = Spring's `IllegalArgumentException`).
    pub fn value_of(code: u16) -> Result<HttpStatus, String> {
        Self::resolve(code).ok_or_else(|| format!("No matching constant for [{code}]"))
    }

    /// Whether the constant is deprecated in Spring 7.
    pub fn is_deprecated(&self) -> bool {
        matches!(
            self,
            HttpStatus::PAYLOAD_TOO_LARGE | HttpStatus::UNPROCESSABLE_ENTITY
        )
    }
}

impl fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.value(), self.name())
    }
}

/// Spring: `HttpStatus.Series`.
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Series {
    /// 1xx
    INFORMATIONAL,
    /// 2xx
    SUCCESSFUL,
    /// 3xx
    REDIRECTION,
    /// 4xx
    CLIENT_ERROR,
    /// 5xx
    SERVER_ERROR,
}

impl Series {
    /// Spring: `Series#resolve`.
    pub fn resolve(code: u16) -> Option<Series> {
        match code / 100 {
            1 => Some(Series::INFORMATIONAL),
            2 => Some(Series::SUCCESSFUL),
            3 => Some(Series::REDIRECTION),
            4 => Some(Series::CLIENT_ERROR),
            5 => Some(Series::SERVER_ERROR),
            _ => None,
        }
    }
}

/// Any status code, known or not. Spring: `org.springframework.http.HttpStatusCode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HttpStatusCode(pub u16);

impl HttpStatusCode {
    /// Spring: `HttpStatusCode#value`.
    pub fn value(&self) -> u16 {
        self.0
    }

    /// Spring: `HttpStatusCode#is4xxClientError`.
    pub fn is_4xx_client_error(&self) -> bool {
        self.0 / 100 == 4
    }

    /// Spring: `HttpStatusCode#is5xxServerError`.
    pub fn is_5xx_server_error(&self) -> bool {
        self.0 / 100 == 5
    }

    /// Spring: `HttpStatusCode#is2xxSuccessful`.
    pub fn is_2xx_successful(&self) -> bool {
        self.0 / 100 == 2
    }

    /// Spring: `HttpStatusCode#isError`.
    pub fn is_error(&self) -> bool {
        self.is_4xx_client_error() || self.is_5xx_server_error()
    }

    /// The matching [`HttpStatus`], if known.
    pub fn status(&self) -> Option<HttpStatus> {
        HttpStatus::resolve(self.0)
    }
}

impl From<HttpStatus> for HttpStatusCode {
    fn from(s: HttpStatus) -> Self {
        HttpStatusCode(s.value())
    }
}

impl From<u16> for HttpStatusCode {
    fn from(v: u16) -> Self {
        HttpStatusCode(v)
    }
}

impl PartialEq<HttpStatus> for HttpStatusCode {
    fn eq(&self, other: &HttpStatus) -> bool {
        self.0 == other.value()
    }
}

/// Spring: `org.springframework.http.HttpMethod`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HttpMethod {
    /// `GET`
    GET,
    /// `HEAD`
    HEAD,
    /// `POST`
    POST,
    /// `PUT`
    PUT,
    /// `PATCH`
    PATCH,
    /// `DELETE`
    DELETE,
    /// `OPTIONS`
    OPTIONS,
    /// `TRACE`
    TRACE,
    /// Any other method name.
    Other(String),
}

impl HttpMethod {
    /// Spring: `HttpMethod.valueOf`.
    pub fn value_of(name: &str) -> HttpMethod {
        match name {
            "GET" => HttpMethod::GET,
            "HEAD" => HttpMethod::HEAD,
            "POST" => HttpMethod::POST,
            "PUT" => HttpMethod::PUT,
            "PATCH" => HttpMethod::PATCH,
            "DELETE" => HttpMethod::DELETE,
            "OPTIONS" => HttpMethod::OPTIONS,
            "TRACE" => HttpMethod::TRACE,
            other => HttpMethod::Other(other.to_string()),
        }
    }

    /// Spring: `HttpMethod#name`.
    pub fn name(&self) -> &str {
        match self {
            HttpMethod::GET => "GET",
            HttpMethod::HEAD => "HEAD",
            HttpMethod::POST => "POST",
            HttpMethod::PUT => "PUT",
            HttpMethod::PATCH => "PATCH",
            HttpMethod::DELETE => "DELETE",
            HttpMethod::OPTIONS => "OPTIONS",
            HttpMethod::TRACE => "TRACE",
            HttpMethod::Other(s) => s,
        }
    }

    /// Spring: `HttpMethod.values()` (the standard methods).
    pub fn values() -> [HttpMethod; 8] {
        [
            HttpMethod::GET,
            HttpMethod::HEAD,
            HttpMethod::POST,
            HttpMethod::PUT,
            HttpMethod::PATCH,
            HttpMethod::DELETE,
            HttpMethod::OPTIONS,
            HttpMethod::TRACE,
        ]
    }
}

impl fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Case-insensitive, insertion-ordered HTTP headers. Spring: `org.springframework.http.HttpHeaders`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpHeaders {
    entries: Vec<(String, Vec<String>)>,
}

impl HttpHeaders {
    /// `Accept`
    pub const ACCEPT: &'static str = "Accept";
    /// `Accept-Language`
    pub const ACCEPT_LANGUAGE: &'static str = "Accept-Language";
    /// `Access-Control-Allow-Credentials`
    pub const ACCESS_CONTROL_ALLOW_CREDENTIALS: &'static str = "Access-Control-Allow-Credentials";
    /// `Access-Control-Allow-Headers`
    pub const ACCESS_CONTROL_ALLOW_HEADERS: &'static str = "Access-Control-Allow-Headers";
    /// `Access-Control-Allow-Methods`
    pub const ACCESS_CONTROL_ALLOW_METHODS: &'static str = "Access-Control-Allow-Methods";
    /// `Access-Control-Allow-Origin`
    pub const ACCESS_CONTROL_ALLOW_ORIGIN: &'static str = "Access-Control-Allow-Origin";
    /// `Access-Control-Expose-Headers`
    pub const ACCESS_CONTROL_EXPOSE_HEADERS: &'static str = "Access-Control-Expose-Headers";
    /// `Access-Control-Max-Age`
    pub const ACCESS_CONTROL_MAX_AGE: &'static str = "Access-Control-Max-Age";
    /// `Access-Control-Request-Headers`
    pub const ACCESS_CONTROL_REQUEST_HEADERS: &'static str = "Access-Control-Request-Headers";
    /// `Access-Control-Request-Method`
    pub const ACCESS_CONTROL_REQUEST_METHOD: &'static str = "Access-Control-Request-Method";
    /// `Allow`
    pub const ALLOW: &'static str = "Allow";
    /// `Cache-Control`
    pub const CACHE_CONTROL: &'static str = "Cache-Control";
    /// `Content-Length`
    pub const CONTENT_LENGTH: &'static str = "Content-Length";
    /// `Content-Type`
    pub const CONTENT_TYPE: &'static str = "Content-Type";
    /// `Cookie`
    pub const COOKIE: &'static str = "Cookie";
    /// `ETag`
    pub const ETAG: &'static str = "ETag";
    /// `Last-Modified`
    pub const LAST_MODIFIED: &'static str = "Last-Modified";
    /// `Location`
    pub const LOCATION: &'static str = "Location";
    /// `Origin`
    pub const ORIGIN: &'static str = "Origin";
    /// `Vary`
    pub const VARY: &'static str = "Vary";

    /// An empty header map.
    pub fn new() -> Self {
        Self::default()
    }

    fn idx(&self, name: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(name))
    }

    /// Spring: `HttpHeaders#add`.
    pub fn add(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        match self.idx(&name) {
            Some(i) => self.entries[i].1.push(value.into()),
            None => self.entries.push((name, vec![value.into()])),
        }
    }

    /// Spring: `HttpHeaders#set` (replaces all values).
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        match self.idx(&name) {
            Some(i) => self.entries[i].1 = vec![value.into()],
            None => self.entries.push((name, vec![value.into()])),
        }
    }

    /// Spring: `HttpHeaders#put` (replaces all values with a list).
    pub fn put(&mut self, name: impl Into<String>, values: Vec<String>) {
        let name = name.into();
        match self.idx(&name) {
            Some(i) => self.entries[i].1 = values,
            None => self.entries.push((name, values)),
        }
    }

    /// Spring: `HttpHeaders#get`.
    pub fn get(&self, name: &str) -> Option<&Vec<String>> {
        self.idx(name).map(|i| &self.entries[i].1)
    }

    /// Spring: `HttpHeaders#getFirst`.
    pub fn get_first(&self, name: &str) -> Option<&str> {
        self.get(name).and_then(|v| v.first()).map(String::as_str)
    }

    /// Spring: `HttpHeaders#containsHeader`.
    pub fn contains_header(&self, name: &str) -> bool {
        self.idx(name).is_some()
    }

    /// Spring: `HttpHeaders#remove`.
    pub fn remove(&mut self, name: &str) -> Option<Vec<String>> {
        self.idx(name).map(|i| self.entries.remove(i).1)
    }

    /// Spring: `HttpHeaders#size` (number of header names).
    pub fn size(&self) -> usize {
        self.entries.len()
    }

    /// Spring: `HttpHeaders#isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Spring: `HttpHeaders#addAll(HttpHeaders)`.
    pub fn add_all(&mut self, other: &HttpHeaders) {
        for (k, vs) in &other.entries {
            for v in vs {
                self.add(k.clone(), v.clone());
            }
        }
    }

    /// Every header name and its values, in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Vec<String>)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Spring: `HttpHeaders#getContentType`.
    pub fn get_content_type(&self) -> Option<MediaType> {
        self.get_first(Self::CONTENT_TYPE)
            .and_then(|v| MediaType::parse_media_type(v).ok())
    }

    /// Spring: `HttpHeaders#setContentType`.
    pub fn set_content_type(&mut self, mt: &MediaType) {
        self.set(Self::CONTENT_TYPE, mt.to_string());
    }

    /// Spring: `HttpHeaders#getAccept`.
    pub fn get_accept(&self) -> Result<Vec<MediaType>, InvalidMediaTypeException> {
        let mut out = Vec::new();
        for v in self.get(Self::ACCEPT).into_iter().flatten() {
            out.extend(MediaType::parse_media_types(v)?);
        }
        Ok(out)
    }

    /// Spring: `HttpHeaders#setContentLength`.
    pub fn set_content_length(&mut self, len: u64) {
        self.set(Self::CONTENT_LENGTH, len.to_string());
    }

    /// Spring: `HttpHeaders#getContentLength` (-1 when unknown).
    pub fn get_content_length(&self) -> i64 {
        self.get_first(Self::CONTENT_LENGTH)
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1)
    }

    /// Spring: `HttpHeaders#setLocation`.
    pub fn set_location(&mut self, location: &str) {
        self.set(Self::LOCATION, location);
    }

    /// Spring: `HttpHeaders#getLocation`.
    pub fn get_location(&self) -> Option<&str> {
        self.get_first(Self::LOCATION)
    }

    /// Spring: `HttpHeaders#setAllow` (comma-joined).
    pub fn set_allow(&mut self, methods: &[HttpMethod]) {
        let v = methods
            .iter()
            .map(HttpMethod::name)
            .collect::<Vec<_>>()
            .join(",");
        self.set(Self::ALLOW, v);
    }

    /// Spring: `HttpHeaders#setLastModified(long)` (epoch millis, RFC 1123 date).
    pub fn set_last_modified(&mut self, epoch_millis: u64) {
        let t = UNIX_EPOCH + Duration::from_millis(epoch_millis);
        self.set(Self::LAST_MODIFIED, httpdate::fmt_http_date(t));
    }

    /// Spring: `HttpHeaders#setDate`-style helper with a `SystemTime`.
    pub fn set_date_header(&mut self, name: &str, t: SystemTime) {
        self.set(name, httpdate::fmt_http_date(t));
    }

    /// Spring: `HttpHeaders#setETag` (quotes the tag if necessary; `None` removes it).
    pub fn set_etag(&mut self, tag: Option<&str>) {
        match tag {
            Some(t) => self.set(Self::ETAG, quote_etag_if_necessary(t)),
            None => {
                self.remove(Self::ETAG);
            }
        }
    }

    /// Spring: `HttpHeaders#getETag`.
    pub fn get_etag(&self) -> Option<&str> {
        self.get_first(Self::ETAG)
    }

    /// Spring: `HttpHeaders#setCacheControl(String)`.
    pub fn set_cache_control(&mut self, v: &str) {
        self.set(Self::CACHE_CONTROL, v);
    }

    /// Spring: `HttpHeaders#getCacheControl` (comma-joined).
    pub fn get_cache_control(&self) -> Option<String> {
        self.get(Self::CACHE_CONTROL).map(|v| v.join(", "))
    }
}

/// Spring: `ETag.quoteETagIfNecessary`.
pub fn quote_etag_if_necessary(tag: &str) -> String {
    if let Some(rest) = tag.strip_prefix("W/\"") {
        if !rest.is_empty() && tag.ends_with('"') {
            return tag.to_string();
        }
    } else if tag.starts_with('"') && tag.len() > 1 && tag.ends_with('"') {
        return tag.to_string();
    }
    format!("\"{tag}\"")
}

/// Spring: `org.springframework.http.InvalidMediaTypeException`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Invalid mime type \"{media_type}\": {message}")]
pub struct InvalidMediaTypeException {
    /// The offending value.
    pub media_type: String,
    /// What is wrong with it.
    pub message: String,
}

impl InvalidMediaTypeException {
    fn new(media_type: &str, message: impl Into<String>) -> Self {
        InvalidMediaTypeException {
            media_type: media_type.to_string(),
            message: message.into(),
        }
    }
}

fn is_token_char(c: char) -> bool {
    let c = c as u32;
    if c >= 128 || c <= 31 || c == 127 {
        return false;
    }
    !matches!(
        char::from_u32(c).unwrap_or('\0'),
        '(' | ')'
            | '<'
            | '>'
            | '@'
            | ','
            | ';'
            | ':'
            | '\\'
            | '"'
            | '/'
            | '['
            | ']'
            | '?'
            | '='
            | '{'
            | '}'
            | ' '
            | '\t'
    )
}

fn check_token(token: &str) -> Result<(), String> {
    match token.chars().find(|c| !is_token_char(*c)) {
        Some(ch) => Err(format!(
            "Invalid token character '{ch}' in token \"{token}\""
        )),
        None => Ok(()),
    }
}

fn is_quoted(s: &str) -> bool {
    s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
}

fn unquote(s: &str) -> &str {
    if is_quoted(s) { &s[1..s.len() - 1] } else { s }
}

/// Charsets this crate recognises (Spring resolves `java.nio.charset.Charset`).
fn known_charset(name: &str) -> Option<&'static str> {
    const KNOWN: &[&str] = &[
        "UTF-8",
        "US-ASCII",
        "ISO-8859-1",
        "UTF-16",
        "UTF-16BE",
        "UTF-16LE",
        "UTF-32",
        "windows-1252",
        "Shift_JIS",
        "EUC-JP",
        "EUC-KR",
        "GB2312",
        "GBK",
        "Big5",
    ];
    let n = unquote(name);
    KNOWN
        .iter()
        .copied()
        .find(|k| k.eq_ignore_ascii_case(n))
        .or_else(|| match n.to_ascii_lowercase().as_str() {
            "utf8" => Some("UTF-8"),
            "latin1" | "iso8859-1" | "iso_8859_1" => Some("ISO-8859-1"),
            "ascii" => Some("US-ASCII"),
            _ => None,
        })
}

/// A media type with parameters. Spring: `org.springframework.http.MediaType` (and
/// `org.springframework.util.MimeType`).
#[derive(Clone, Debug)]
pub struct MediaType {
    type_: String,
    subtype: String,
    /// Parameters, insertion-ordered, keys compared case-insensitively.
    parameters: Vec<(String, String)>,
}

impl MediaType {
    /// `*/*`
    pub fn all() -> MediaType {
        Self::of("*", "*")
    }
    /// `application/json`
    pub fn application_json() -> MediaType {
        Self::of("application", "json")
    }
    /// `application/problem+json`
    pub fn application_problem_json() -> MediaType {
        Self::of("application", "problem+json")
    }
    /// `application/x-www-form-urlencoded`
    pub fn application_form_urlencoded() -> MediaType {
        Self::of("application", "x-www-form-urlencoded")
    }
    /// `application/octet-stream`
    pub fn application_octet_stream() -> MediaType {
        Self::of("application", "octet-stream")
    }
    /// `application/xml`
    pub fn application_xml() -> MediaType {
        Self::of("application", "xml")
    }
    /// `text/plain`
    pub fn text_plain() -> MediaType {
        Self::of("text", "plain")
    }
    /// `text/html`
    pub fn text_html() -> MediaType {
        Self::of("text", "html")
    }
    /// `text/xml`
    pub fn text_xml() -> MediaType {
        Self::of("text", "xml")
    }

    fn of(t: &str, s: &str) -> MediaType {
        MediaType {
            type_: t.into(),
            subtype: s.into(),
            parameters: Vec::new(),
        }
    }

    /// Spring: `new MediaType(type)` (subtype `*`).
    pub fn new_type(type_: &str) -> Result<MediaType, String> {
        Self::with_params(type_, "*", &[])
    }

    /// Spring: `new MediaType(type, subtype)`.
    pub fn new(type_: &str, subtype: &str) -> Result<MediaType, String> {
        Self::with_params(type_, subtype, &[])
    }

    /// Spring: `new MediaType(type, subtype, qualityValue)`.
    pub fn with_quality(type_: &str, subtype: &str, q: f64) -> Result<MediaType, String> {
        Self::with_params(type_, subtype, &[("q", &format_quality(q))])
    }

    /// Spring: `new MediaType(type, subtype, charset)`.
    pub fn with_charset(type_: &str, subtype: &str, charset: &str) -> Result<MediaType, String> {
        Self::with_params(type_, subtype, &[("charset", charset)])
    }

    /// Spring: `new MediaType(type, subtype, parameters)`.
    pub fn with_params(
        type_: &str,
        subtype: &str,
        params: &[(&str, &str)],
    ) -> Result<MediaType, String> {
        if type_.is_empty() {
            return Err("'type' must not be empty".into());
        }
        if subtype.is_empty() {
            return Err("'subtype' must not be empty".into());
        }
        check_token(type_)?;
        check_token(subtype)?;
        let mut mt = MediaType {
            type_: type_.to_lowercase(),
            subtype: subtype.to_lowercase(),
            parameters: Vec::new(),
        };
        for (k, v) in params {
            mt.check_parameter(k, v)?;
            match mt
                .parameters
                .iter_mut()
                .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
            {
                Some(e) => e.1 = v.to_string(),
                None => mt.parameters.push((k.to_string(), v.to_string())),
            }
        }
        if let Some(cs) = mt.get_parameter("charset") {
            if known_charset(cs).is_none() {
                return Err(format!("unsupported charset '{}'", unquote(cs)));
            }
        }
        Ok(mt)
    }

    fn check_parameter(&self, k: &str, v: &str) -> Result<(), String> {
        if k.is_empty() {
            return Err("'parameter' must not be empty".into());
        }
        if v.is_empty() {
            return Err("'value' must not be empty".into());
        }
        check_token(k)?;
        if !is_quoted(v) {
            check_token(v)?;
        }
        if k == "q" {
            let u = unquote(v);
            let d: f64 = u
                .parse()
                .map_err(|_| format!("For input string: \"{u}\""))?;
            if !(0.0..=1.0).contains(&d) {
                return Err(format!(
                    "Invalid quality value \"{u}\": should be between 0.0 and 1.0"
                ));
            }
        }
        Ok(())
    }

    /// Spring: `MediaType.parseMediaType`.
    pub fn parse_media_type(value: &str) -> Result<MediaType, InvalidMediaTypeException> {
        let err = |m: &str| InvalidMediaTypeException::new(value, m);
        let index = value.find(';');
        let mut full = match index {
            Some(i) => &value[..i],
            None => value,
        }
        .trim()
        .to_string();
        if full.is_empty() {
            return Err(err("'mimeType' must not be empty"));
        }
        if full == "*" {
            full = "*/*".into();
        }
        let Some(sub) = full.find('/') else {
            return Err(err("does not contain '/'"));
        };
        if sub == full.len() - 1 {
            return Err(err("does not contain subtype after '/'"));
        }
        let t = &full[..sub];
        let s = &full[sub + 1..];
        if t == "*" && s != "*" {
            return Err(err("wildcard type is legal only in '*/*' (all mime types)"));
        }
        let mut params: Vec<(String, String)> = Vec::new();
        if let Some(mut idx) = index {
            let bytes: Vec<char> = value.chars().collect();
            // Work on char indices for the parameter scan.
            let mut cidx = value[..idx].chars().count();
            loop {
                let mut next = cidx + 1;
                let mut quoted = false;
                while next < bytes.len() {
                    let ch = bytes[next];
                    if ch == ';' {
                        if !quoted {
                            break;
                        }
                    } else if ch == '"' && (next == 0 || bytes[next - 1] != '\\') {
                        quoted = !quoted;
                    }
                    next += 1;
                }
                let p: String = bytes[cidx + 1..next].iter().collect();
                let p = p.trim();
                if !p.is_empty() {
                    if let Some(eq) = p.find('=') {
                        let a = p[..eq].trim().to_string();
                        let v = p[eq + 1..].trim().to_string();
                        match params.iter_mut().find(|(k, _)| *k == a) {
                            Some(e) => e.1 = v,
                            None => params.push((a, v)),
                        }
                    }
                }
                cidx = next;
                if cidx >= bytes.len() {
                    break;
                }
            }
            idx = 0;
            let _ = idx;
        }
        let refs: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        MediaType::with_params(t, s, &refs).map_err(|m| err(&m))
    }

    /// Spring: `MediaType.valueOf`.
    pub fn value_of(value: &str) -> Result<MediaType, InvalidMediaTypeException> {
        Self::parse_media_type(value)
    }

    /// Spring: `MediaType.parseMediaTypes` (comma-separated, quote-aware).
    pub fn parse_media_types(value: &str) -> Result<Vec<MediaType>, InvalidMediaTypeException> {
        if value.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for token in tokenize(value) {
            if !token.trim().is_empty() {
                out.push(Self::parse_media_type(&token)?);
            }
        }
        Ok(out)
    }

    /// Spring: `getType`.
    pub fn get_type(&self) -> &str {
        &self.type_
    }

    /// Spring: `getSubtype`.
    pub fn get_subtype(&self) -> &str {
        &self.subtype
    }

    /// Spring: `getSubtypeSuffix` (`json` for `problem+json`).
    pub fn get_subtype_suffix(&self) -> Option<&str> {
        self.subtype.rfind('+').map(|i| &self.subtype[i + 1..])
    }

    /// Spring: `getParameter` (case-insensitive name).
    pub fn get_parameter(&self, name: &str) -> Option<&str> {
        self.parameters
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Spring: `getParameters`.
    pub fn get_parameters(&self) -> &[(String, String)] {
        &self.parameters
    }

    /// Spring: `getCharset` (canonical name).
    pub fn get_charset(&self) -> Option<&'static str> {
        self.get_parameter("charset").and_then(known_charset)
    }

    /// Spring: `getQualityValue` (default 1.0).
    pub fn get_quality_value(&self) -> f64 {
        self.get_parameter("q")
            .and_then(|q| unquote(q).parse().ok())
            .unwrap_or(1.0)
    }

    /// Spring: `isWildcardType`.
    pub fn is_wildcard_type(&self) -> bool {
        self.type_ == "*"
    }

    /// Spring: `isWildcardSubtype` (`*` or `*+suffix`).
    pub fn is_wildcard_subtype(&self) -> bool {
        self.subtype == "*" || self.subtype.starts_with("*+")
    }

    /// Spring: `isConcrete`.
    pub fn is_concrete(&self) -> bool {
        !self.is_wildcard_type() && !self.is_wildcard_subtype()
    }

    /// Spring: `includes`.
    pub fn includes(&self, other: &MediaType) -> bool {
        if self.is_wildcard_type() {
            return true;
        }
        if self.type_ == other.type_ {
            if self.subtype == other.subtype {
                return true;
            }
            if self.is_wildcard_subtype() {
                let Some(this_plus) = self.subtype.rfind('+') else {
                    return true;
                };
                if let Some(other_plus) = other.subtype.rfind('+') {
                    let no_suffix = &self.subtype[..this_plus];
                    let this_suffix = &self.subtype[this_plus + 1..];
                    let other_suffix = &other.subtype[other_plus + 1..];
                    if this_suffix == other_suffix && no_suffix == "*" {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Spring: `isCompatibleWith`.
    pub fn is_compatible_with(&self, other: &MediaType) -> bool {
        if self.is_wildcard_type() || other.is_wildcard_type() {
            return true;
        }
        if self.type_ == other.type_ {
            if self.subtype == other.subtype {
                return true;
            }
            if self.is_wildcard_subtype() || other.is_wildcard_subtype() {
                let ts = self.get_subtype_suffix();
                let os = other.get_subtype_suffix();
                if self.subtype == "*" || other.subtype == "*" {
                    return true;
                } else if self.is_wildcard_subtype() && ts.is_some() {
                    let ts = ts.unwrap_or_default();
                    return ts == other.subtype || Some(ts) == os;
                } else if other.is_wildcard_subtype() && os.is_some() {
                    let os = os.unwrap_or_default();
                    return self.subtype == os || Some(os) == ts;
                }
            }
        }
        false
    }

    /// Spring: `equalsTypeAndSubtype`.
    pub fn equals_type_and_subtype(&self, other: &MediaType) -> bool {
        self.type_.eq_ignore_ascii_case(&other.type_)
            && self.subtype.eq_ignore_ascii_case(&other.subtype)
    }

    /// Spring: `MimeType#isMoreSpecific` overridden by `MediaType` (quality first).
    pub fn is_more_specific(&self, other: &MediaType) -> bool {
        let q1 = self.get_quality_value();
        let q2 = other.get_quality_value();
        if q1 > q2 {
            return true;
        } else if q1 < q2 {
            return false;
        }
        let tw = self.is_wildcard_type();
        let ow = other.is_wildcard_type();
        if tw && !ow {
            return false;
        } else if !tw && ow {
            return true;
        }
        let tws = self.is_wildcard_subtype();
        let ows = other.is_wildcard_subtype();
        if tws && !ows {
            false
        } else if !tws && ows {
            true
        } else if self.type_ == other.type_ && self.subtype == other.subtype {
            self.parameters.len() > other.parameters.len()
        } else {
            false
        }
    }

    /// Spring: `isLessSpecific`.
    pub fn is_less_specific(&self, other: &MediaType) -> bool {
        other.is_more_specific(self)
    }

    /// Spring: `MediaType#removeQualityValue`.
    pub fn remove_quality_value(&self) -> MediaType {
        let mut m = self.clone();
        m.parameters.retain(|(k, _)| !k.eq_ignore_ascii_case("q"));
        m
    }

    /// Spring: `MimeTypeUtils.sortBySpecificity` (stable bubble sort, more specific first).
    pub fn sort_by_specificity(list: &mut [MediaType]) {
        let len = list.len();
        for i in 0..len {
            for j in 1..len - i {
                if list[j - 1].is_less_specific(&list[j]) {
                    list.swap(j - 1, j);
                }
            }
        }
    }

    fn params_equal(&self, other: &MediaType) -> bool {
        if self.parameters.len() != other.parameters.len() {
            return false;
        }
        self.parameters
            .iter()
            .all(|(k, v)| match other.get_parameter(k) {
                None => false,
                Some(ov) if k.eq_ignore_ascii_case("charset") => {
                    known_charset(v) == known_charset(ov)
                }
                Some(ov) => v == ov,
            })
    }
}

fn format_quality(q: f64) -> String {
    let s = format!("{q}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Spring: `MimeTypeUtils.tokenize` (comma split that respects quotes).
pub fn tokenize(value: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b',' if !in_quotes => {
                tokens.push(value[start..i].to_string());
                start = i + 1;
            }
            b'\\' => i += 1,
            _ => {}
        }
        i += 1;
    }
    tokens.push(value[start.min(value.len())..].to_string());
    tokens
}

impl PartialEq for MediaType {
    fn eq(&self, other: &Self) -> bool {
        self.equals_type_and_subtype(other) && self.params_equal(other)
    }
}

impl Eq for MediaType {}

impl PartialOrd for MediaType {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for MediaType {
    /// Spring: `MimeType#compareTo`.
    fn cmp(&self, other: &Self) -> Ordering {
        let ci = |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase());
        ci(&self.type_, &other.type_)
            .then_with(|| ci(&self.subtype, &other.subtype))
            .then_with(|| self.parameters.len().cmp(&other.parameters.len()))
            .then_with(|| {
                let mut a: Vec<&(String, String)> = self.parameters.iter().collect();
                let mut b: Vec<&(String, String)> = other.parameters.iter().collect();
                a.sort_by(|x, y| ci(&x.0, &y.0));
                b.sort_by(|x, y| ci(&x.0, &y.0));
                for ((ak, av), (bk, _)) in a
                    .iter()
                    .map(|p| (&p.0, &p.1))
                    .zip(b.iter().map(|p| (&p.0, &p.1)))
                {
                    let c = ci(ak, bk);
                    if c != Ordering::Equal {
                        return c;
                    }
                    if ak.eq_ignore_ascii_case("charset") {
                        let c =
                            known_charset(av).cmp(&other.get_parameter(bk).and_then(known_charset));
                        if c != Ordering::Equal {
                            return c;
                        }
                    } else {
                        let ov = other.get_parameter(bk).unwrap_or("");
                        let c = av.as_str().cmp(ov);
                        if c != Ordering::Equal {
                            return c;
                        }
                    }
                }
                Ordering::Equal
            })
    }
}

impl fmt::Display for MediaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.type_, self.subtype)?;
        for (k, v) in &self.parameters {
            write!(f, ";{k}={v}")?;
        }
        Ok(())
    }
}

impl std::str::FromStr for MediaType {
    type Err = InvalidMediaTypeException;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        MediaType::parse_media_type(s)
    }
}

/// Spring: `org.springframework.http.CacheControl` (`Cache-Control` header builder).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheControl {
    max_age: Option<Duration>,
    no_cache: bool,
    no_store: bool,
    must_revalidate: bool,
    no_transform: bool,
    cache_public: bool,
    cache_private: bool,
    proxy_revalidate: bool,
    s_max_age: Option<Duration>,
    stale_if_error: Option<Duration>,
    stale_while_revalidate: Option<Duration>,
    immutable: bool,
}

impl CacheControl {
    /// Spring: `CacheControl.empty()`.
    pub fn empty() -> Self {
        Self::default()
    }
    /// Spring: `CacheControl.maxAge(Duration)`.
    pub fn max_age(d: Duration) -> Self {
        CacheControl {
            max_age: Some(d),
            ..Self::default()
        }
    }
    /// Spring: `CacheControl.noCache()`.
    pub fn no_cache() -> Self {
        CacheControl {
            no_cache: true,
            ..Self::default()
        }
    }
    /// Spring: `CacheControl.noStore()`.
    pub fn no_store() -> Self {
        CacheControl {
            no_store: true,
            ..Self::default()
        }
    }
    /// Spring: `mustRevalidate()`.
    pub fn must_revalidate(mut self) -> Self {
        self.must_revalidate = true;
        self
    }
    /// Spring: `noTransform()`.
    pub fn no_transform(mut self) -> Self {
        self.no_transform = true;
        self
    }
    /// Spring: `cachePublic()`.
    pub fn cache_public(mut self) -> Self {
        self.cache_public = true;
        self
    }
    /// Spring: `cachePrivate()`.
    pub fn cache_private(mut self) -> Self {
        self.cache_private = true;
        self
    }
    /// Spring: `proxyRevalidate()`.
    pub fn proxy_revalidate(mut self) -> Self {
        self.proxy_revalidate = true;
        self
    }
    /// Spring: `sMaxAge(Duration)`.
    pub fn s_max_age(mut self, d: Duration) -> Self {
        self.s_max_age = Some(d);
        self
    }
    /// Spring: `staleIfError(Duration)`.
    pub fn stale_if_error(mut self, d: Duration) -> Self {
        self.stale_if_error = Some(d);
        self
    }
    /// Spring: `staleWhileRevalidate(Duration)`.
    pub fn stale_while_revalidate(mut self, d: Duration) -> Self {
        self.stale_while_revalidate = Some(d);
        self
    }
    /// Spring: `immutable()`.
    pub fn immutable(mut self) -> Self {
        self.immutable = true;
        self
    }

    /// Spring: `getHeaderValue` (`None` when no directive is set).
    pub fn get_header_value(&self) -> Option<String> {
        let mut d: Vec<String> = Vec::new();
        if let Some(a) = self.max_age {
            d.push(format!("max-age={}", a.as_secs()));
        }
        if self.no_cache {
            d.push("no-cache".into());
        }
        if self.no_store {
            d.push("no-store".into());
        }
        if self.must_revalidate {
            d.push("must-revalidate".into());
        }
        if self.no_transform {
            d.push("no-transform".into());
        }
        if self.cache_public {
            d.push("public".into());
        }
        if self.cache_private {
            d.push("private".into());
        }
        if self.proxy_revalidate {
            d.push("proxy-revalidate".into());
        }
        if let Some(a) = self.s_max_age {
            d.push(format!("s-maxage={}", a.as_secs()));
        }
        if let Some(a) = self.stale_if_error {
            d.push(format!("stale-if-error={}", a.as_secs()));
        }
        if let Some(a) = self.stale_while_revalidate {
            d.push(format!("stale-while-revalidate={}", a.as_secs()));
        }
        if self.immutable {
            d.push("immutable".into());
        }
        if d.is_empty() {
            None
        } else {
            Some(d.join(", "))
        }
    }
}

/// An HTTP response: status, headers and an optional body. Spring:
/// `org.springframework.http.ResponseEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResponseEntity<T> {
    status: HttpStatusCode,
    headers: HttpHeaders,
    body: Option<T>,
}

impl<T> ResponseEntity<T> {
    /// Spring: `new ResponseEntity(body, headers, status)`.
    pub fn new(body: Option<T>, headers: HttpHeaders, status: impl Into<HttpStatusCode>) -> Self {
        ResponseEntity {
            status: status.into(),
            headers,
            body,
        }
    }

    /// Spring: `getStatusCode`.
    pub fn get_status_code(&self) -> HttpStatusCode {
        self.status
    }

    /// Spring: `getHeaders`.
    pub fn get_headers(&self) -> &HttpHeaders {
        &self.headers
    }

    /// Mutable headers.
    pub fn headers_mut(&mut self) -> &mut HttpHeaders {
        &mut self.headers
    }

    /// Spring: `getBody`.
    pub fn get_body(&self) -> Option<&T> {
        self.body.as_ref()
    }

    /// Spring: `hasBody`.
    pub fn has_body(&self) -> bool {
        self.body.is_some()
    }

    /// Splits into parts.
    pub fn into_parts(self) -> (HttpStatusCode, HttpHeaders, Option<T>) {
        (self.status, self.headers, self.body)
    }

    /// Spring: `ResponseEntity.ok(body)`.
    pub fn ok_body(body: T) -> Self {
        ResponseEntity::ok().body(body)
    }

    /// Spring: `ResponseEntity.of(Optional)` (404 when empty).
    pub fn of(body: Option<T>) -> Self {
        match body {
            Some(b) => ResponseEntity::ok().body(b),
            None => ResponseEntity::not_found().build(),
        }
    }

    /// Spring: `ResponseEntity.ofNullable(body)`.
    pub fn of_nullable(body: Option<T>) -> Self {
        Self::of(body)
    }
}

impl ResponseEntity<()> {
    /// Spring: `ResponseEntity.status(status)`.
    pub fn status(status: impl Into<HttpStatusCode>) -> BodyBuilder {
        BodyBuilder {
            status: status.into(),
            headers: HttpHeaders::new(),
        }
    }
    /// Spring: `ResponseEntity.ok()`.
    pub fn ok() -> BodyBuilder {
        Self::status(HttpStatus::OK)
    }
    /// Spring: `ResponseEntity.created(location)`.
    pub fn created(location: &str) -> BodyBuilder {
        Self::status(HttpStatus::CREATED).location(location)
    }
    /// Spring: `ResponseEntity.accepted()`.
    pub fn accepted() -> BodyBuilder {
        Self::status(HttpStatus::ACCEPTED)
    }
    /// Spring: `ResponseEntity.noContent()`.
    pub fn no_content() -> BodyBuilder {
        Self::status(HttpStatus::NO_CONTENT)
    }
    /// Spring: `ResponseEntity.badRequest()`.
    pub fn bad_request() -> BodyBuilder {
        Self::status(HttpStatus::BAD_REQUEST)
    }
    /// Spring: `ResponseEntity.notFound()`.
    pub fn not_found() -> BodyBuilder {
        Self::status(HttpStatus::NOT_FOUND)
    }
    /// Spring: `ResponseEntity.unprocessableContent()`.
    pub fn unprocessable_content() -> BodyBuilder {
        Self::status(HttpStatus::UNPROCESSABLE_CONTENT)
    }
    /// Spring: `ResponseEntity.unprocessableEntity()` (deprecated alias).
    pub fn unprocessable_entity() -> BodyBuilder {
        Self::status(HttpStatus::UNPROCESSABLE_ENTITY)
    }
    /// Spring: `ResponseEntity.internalServerError()`.
    pub fn internal_server_error() -> BodyBuilder {
        Self::status(HttpStatus::INTERNAL_SERVER_ERROR)
    }
}

/// Spring: `ResponseEntity.BodyBuilder` / `HeadersBuilder`.
#[derive(Clone, Debug)]
pub struct BodyBuilder {
    status: HttpStatusCode,
    headers: HttpHeaders,
}

impl BodyBuilder {
    /// Spring: `header(name, values...)`.
    pub fn header(mut self, name: &str, values: &[&str]) -> Self {
        for v in values {
            self.headers.add(name, *v);
        }
        self
    }
    /// Spring: `headers(HttpHeaders)` (copies; `None` is a no-op).
    pub fn headers(mut self, h: Option<&HttpHeaders>) -> Self {
        if let Some(h) = h {
            self.headers.add_all(h);
        }
        self
    }
    /// Spring: `headers(Consumer<HttpHeaders>)`.
    pub fn headers_with(mut self, f: impl FnOnce(&mut HttpHeaders)) -> Self {
        f(&mut self.headers);
        self
    }
    /// Spring: `allow(methods...)`.
    pub fn allow(mut self, methods: &[HttpMethod]) -> Self {
        self.headers.set_allow(methods);
        self
    }
    /// Spring: `eTag(tag)`.
    pub fn etag(mut self, tag: Option<&str>) -> Self {
        self.headers.set_etag(tag);
        self
    }
    /// Spring: `lastModified(long)` (epoch millis).
    pub fn last_modified(mut self, epoch_millis: u64) -> Self {
        self.headers.set_last_modified(epoch_millis);
        self
    }
    /// Spring: `location(URI)`.
    pub fn location(mut self, location: &str) -> Self {
        self.headers.set_location(location);
        self
    }
    /// Spring: `cacheControl(CacheControl)`.
    pub fn cache_control(mut self, cc: CacheControl) -> Self {
        if let Some(v) = cc.get_header_value() {
            self.headers.set_cache_control(&v);
        }
        self
    }
    /// Spring: `contentLength(long)`.
    pub fn content_length(mut self, len: u64) -> Self {
        self.headers.set_content_length(len);
        self
    }
    /// Spring: `contentType(MediaType)`.
    pub fn content_type(mut self, mt: &MediaType) -> Self {
        self.headers.set_content_type(mt);
        self
    }
    /// Spring: `build()` (no body).
    pub fn build<T>(self) -> ResponseEntity<T> {
        ResponseEntity {
            status: self.status,
            headers: self.headers,
            body: None,
        }
    }
    /// Spring: `body(T)`.
    pub fn body<T>(self, body: T) -> ResponseEntity<T> {
        ResponseEntity {
            status: self.status,
            headers: self.headers,
            body: Some(body),
        }
    }
}

/// RFC 9457 problem details. Spring: `org.springframework.http.ProblemDetail`.
///
/// Serializes like Spring's Jackson mixin: fields in alphabetical order (`detail`, `instance`,
/// `status`, `title`, `type`), `type` omitted when `about:blank`, `title` defaulting to the
/// status reason phrase, extra properties inlined after them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProblemDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    type_: Option<String>,
    #[serde(flatten)]
    properties: serde_json::Map<String, serde_json::Value>,
}

impl ProblemDetail {
    /// Spring: `ProblemDetail.forStatus`.
    pub fn for_status(status: impl Into<HttpStatusCode>) -> Self {
        let status = status.into();
        ProblemDetail {
            type_: None,
            title: status.status().map(|s| s.reason_phrase().to_string()),
            status: status.value(),
            detail: None,
            instance: None,
            properties: serde_json::Map::new(),
        }
    }

    /// Spring: `ProblemDetail.forStatusAndDetail`.
    pub fn for_status_and_detail(status: impl Into<HttpStatusCode>, detail: &str) -> Self {
        let mut p = Self::for_status(status);
        p.detail = Some(detail.to_string());
        p
    }

    /// Spring: `getType` (`about:blank` by default).
    pub fn get_type(&self) -> &str {
        self.type_.as_deref().unwrap_or("about:blank")
    }
    /// Spring: `setType`.
    pub fn set_type(&mut self, t: &str) {
        self.type_ = if t == "about:blank" {
            None
        } else {
            Some(t.to_string())
        };
    }
    /// Spring: `getTitle`.
    pub fn get_title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    /// Spring: `setTitle`.
    pub fn set_title(&mut self, t: &str) {
        self.title = Some(t.to_string());
    }
    /// Spring: `getStatus`.
    pub fn get_status(&self) -> u16 {
        self.status
    }
    /// Spring: `getDetail`.
    pub fn get_detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
    /// Spring: `setDetail`.
    pub fn set_detail(&mut self, d: &str) {
        self.detail = Some(d.to_string());
    }
    /// Spring: `getInstance`.
    pub fn get_instance(&self) -> Option<&str> {
        self.instance.as_deref()
    }
    /// Spring: `setInstance`.
    pub fn set_instance(&mut self, i: &str) {
        self.instance = Some(i.to_string());
    }
    /// Spring: `setProperty`.
    pub fn set_property(&mut self, name: &str, value: impl Into<serde_json::Value>) {
        self.properties.insert(name.to_string(), value.into());
    }
    /// Spring: `getProperties`.
    pub fn get_properties(&self) -> &serde_json::Map<String, serde_json::Value> {
        &self.properties
    }
}

impl std::hash::Hash for ProblemDetail {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.type_.hash(state);
        self.title.hash(state);
        self.status.hash(state);
        self.detail.hash(state);
        self.instance.hash(state);
        serde_json::to_string(&self.properties)
            .unwrap_or_default()
            .hash(state);
    }
}
