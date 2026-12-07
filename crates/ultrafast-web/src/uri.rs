//! URI building. Spring: `org.springframework.web.util.UriComponentsBuilder`,
//! `UriComponents` (hierarchical and opaque) and `UriUtils` encoding.
//!
//! `to_uri()` returns the URI as a `String` (there is no `java.net.URI` here).

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

/// Which URI component a string belongs to; decides which characters are percent-encoded.
/// Spring: `HierarchicalUriComponents.Type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UriComponentType {
    /// `scheme`
    Scheme,
    /// `user:pass`
    UserInfo,
    /// a host name or IPv4 address
    HostIpv4,
    /// `[...]`
    HostIpv6,
    /// digits
    Port,
    /// a full path (`/` allowed)
    Path,
    /// one path segment (`/` encoded)
    PathSegment,
    /// a query parameter name or value (`=` and `&` encoded)
    QueryParam,
    /// the fragment
    Fragment,
    /// an opaque scheme-specific part
    Uri,
}

fn unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~')
}

fn sub_delim(c: u8) -> bool {
    matches!(
        c,
        b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'='
    )
}

fn pchar(c: u8) -> bool {
    unreserved(c) || sub_delim(c) || c == b':' || c == b'@'
}

impl UriComponentType {
    fn allowed(&self, c: u8) -> bool {
        match self {
            UriComponentType::Scheme => {
                c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')
            }
            UriComponentType::UserInfo => unreserved(c) || sub_delim(c) || c == b':',
            UriComponentType::HostIpv4 => unreserved(c) || sub_delim(c),
            UriComponentType::HostIpv6 => {
                unreserved(c) || sub_delim(c) || matches!(c, b'[' | b']' | b':')
            }
            UriComponentType::Port => c.is_ascii_digit(),
            UriComponentType::Path => pchar(c) || c == b'/',
            UriComponentType::PathSegment => pchar(c),
            UriComponentType::QueryParam => {
                if c == b'=' || c == b'&' {
                    false
                } else {
                    pchar(c) || c == b'/' || c == b'?'
                }
            }
            UriComponentType::Fragment => pchar(c) || c == b'/' || c == b'?',
            UriComponentType::Uri => {
                unreserved(c)
                    || sub_delim(c)
                    || matches!(c, b':' | b'/' | b'?' | b'#' | b'[' | b']' | b'@')
            }
        }
    }
}

/// Spring: `UriUtils.encodeUriComponent(source, UTF_8, type)`.
pub fn encode_uri_component(source: &str, t: UriComponentType) -> String {
    let mut out = String::with_capacity(source.len());
    for &b in source.as_bytes() {
        if t.allowed(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Spring: `UriUtils.encode(source, UTF_8)`: encodes everything except unreserved characters
/// (used for URI variable values in template-encoding mode).
pub fn encode_strict(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for &b in source.as_bytes() {
        if unreserved(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Encodes the literal parts of a template and keeps `{var}` placeholders as they are.
/// Spring: `HierarchicalUriComponents#encodeTemplate`.
fn encode_template(source: &str, t: UriComponentType) -> String {
    let mut out = String::new();
    let mut literal = String::new();
    let mut depth = 0;
    let mut var = String::new();
    for c in source.chars() {
        if depth == 0 {
            if c == '{' {
                out.push_str(&encode_uri_component(&literal, t));
                literal.clear();
                depth = 1;
                var.push(c);
            } else {
                literal.push(c);
            }
        } else {
            var.push(c);
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if depth == 0 {
                    out.push_str(&var);
                    var.clear();
                }
            }
        }
    }
    literal.push_str(&var);
    out.push_str(&encode_uri_component(&literal, t));
    out
}

/// URI template variable values. Spring: `UriComponents.UriTemplateVariables`.
pub trait UriTemplateVariables {
    /// The value for `name`, or `None` to leave the placeholder in place.
    fn value(&mut self, name: &str) -> Option<String>;
}

impl UriTemplateVariables for HashMap<String, String> {
    fn value(&mut self, name: &str) -> Option<String> {
        self.get(name).cloned()
    }
}

impl UriTemplateVariables for HashMap<&str, &str> {
    fn value(&mut self, name: &str) -> Option<String> {
        self.get(name).map(|s| s.to_string())
    }
}

/// Positional values: each placeholder takes the next value (Spring: `VarArgsTemplateVariables`).
pub struct VarArgs<'a> {
    values: std::slice::Iter<'a, String>,
}

impl<'a> VarArgs<'a> {
    /// Positional values in order.
    pub fn new(values: &'a [String]) -> Self {
        VarArgs {
            values: values.iter(),
        }
    }
}

impl UriTemplateVariables for VarArgs<'_> {
    fn value(&mut self, _name: &str) -> Option<String> {
        self.values.next().cloned()
    }
}

fn expand_str(
    source: &str,
    vars: &mut dyn UriTemplateVariables,
    encode: bool,
) -> Result<String, String> {
    if !source.contains('{') {
        return Ok(source.to_string());
    }
    let mut out = String::new();
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut depth = 1;
            let mut j = i + 1;
            while j < chars.len() && depth > 0 {
                if chars[j] == '{' {
                    depth += 1;
                } else if chars[j] == '}' {
                    depth -= 1;
                }
                j += 1;
            }
            if depth != 0 {
                out.extend(&chars[i..]);
                break;
            }
            let inner: String = chars[i + 1..j - 1].iter().collect();
            let name = inner.split(':').next().unwrap_or("").trim().to_string();
            match vars.value(&name) {
                Some(v) => out.push_str(&if encode { encode_strict(&v) } else { v }),
                None => {
                    return Err(format!("Map has no value for '{name}'"));
                }
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// Query parameters with optional values (`?a` has no value, `?a=` an empty one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryParams {
    entries: Vec<(String, Vec<Option<String>>)>,
}

impl QueryParams {
    /// Spring: `MultiValueMap#add`.
    pub fn add(&mut self, name: &str, value: Option<&str>) {
        let v = value.map(str::to_string);
        match self.entries.iter_mut().find(|(k, _)| k == name) {
            Some((_, vs)) => vs.push(v),
            None => self.entries.push((name.to_string(), vec![v])),
        }
    }
    /// Spring: `MultiValueMap#get`.
    pub fn get(&self, name: &str) -> Option<&Vec<Option<String>>> {
        self.entries.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    /// Spring: `MultiValueMap#getFirst`.
    pub fn get_first(&self, name: &str) -> Option<&str> {
        self.get(name)
            .and_then(|v| v.first())
            .and_then(|v| v.as_deref())
    }
    /// Spring: `Map#containsKey`.
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    /// Removes a parameter.
    pub fn remove(&mut self, name: &str) {
        self.entries.retain(|(k, _)| k != name);
    }
    /// Spring: `Map#isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Names and values in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Vec<Option<String>>)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    /// Names in insertion order.
    pub fn keys(&self) -> Vec<&str> {
        self.entries.iter().map(|(k, _)| k.as_str()).collect()
    }
    fn query_string(&self) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let mut parts = Vec::new();
        for (k, vs) in &self.entries {
            if vs.is_empty() {
                parts.push(k.clone());
            }
            for v in vs {
                match v {
                    Some(v) => parts.push(format!("{k}={v}")),
                    None => parts.push(k.clone()),
                }
            }
        }
        Some(parts.join("&"))
    }
    fn parse_into(&mut self, query: &str) {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            match pair.find('=') {
                Some(i) => self.add(&pair[..i], Some(&pair[i + 1..])),
                None => self.add(pair, None),
            }
        }
    }
}

/// An immutable set of URI components. Spring: `org.springframework.web.util.UriComponents`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UriComponents {
    scheme: Option<String>,
    ssp: Option<String>,
    user_info: Option<String>,
    host: Option<String>,
    port: Option<String>,
    path: String,
    query_params: QueryParams,
    fragment: Option<String>,
    encoded: bool,
    /// Template-encoding mode: literal parts are encoded, variable values get strict encoding.
    encode_vars: bool,
}

impl UriComponents {
    /// Spring: `getScheme`.
    pub fn get_scheme(&self) -> Option<&str> {
        self.scheme.as_deref()
    }
    /// Spring: `getSchemeSpecificPart`.
    pub fn get_scheme_specific_part(&self) -> Option<String> {
        if self.ssp.is_some() {
            return self.ssp.clone();
        }
        let s = self.to_uri_string();
        let s = match &self.scheme {
            Some(sc) => s[sc.len() + 1..].to_string(),
            None => s,
        };
        Some(match s.find('#') {
            Some(i) => s[..i].to_string(),
            None => s,
        })
    }
    /// Spring: `getUserInfo`.
    pub fn get_user_info(&self) -> Option<&str> {
        self.user_info.as_deref()
    }
    /// Spring: `getHost`.
    pub fn get_host(&self) -> Option<&str> {
        self.host.as_deref()
    }
    /// Spring: `getPort` (-1 when absent). An invalid port reads as -1; [`Self::to_uri`] rejects it.
    pub fn get_port(&self) -> i32 {
        match self.port.as_deref() {
            None | Some("") => -1,
            Some(p) => p.parse().unwrap_or(-1),
        }
    }
    /// Spring: `getPath` (`None` for opaque URIs).
    pub fn get_path(&self) -> Option<String> {
        if self.ssp.is_some() {
            return None;
        }
        Some(self.path.replace('\u{0}', "/"))
    }
    /// Spring: `getPathSegments`.
    pub fn get_path_segments(&self) -> Vec<String> {
        self.path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|s| s.replace('\u{0}', "/"))
            .collect()
    }
    /// Spring: `getQuery`.
    pub fn get_query(&self) -> Option<String> {
        self.query_params.query_string()
    }
    /// Spring: `getQueryParams`.
    pub fn get_query_params(&self) -> &QueryParams {
        &self.query_params
    }
    /// Spring: `getFragment`.
    pub fn get_fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// Spring: `encode()`: percent-encodes every component by its type.
    pub fn encode(&self) -> UriComponents {
        if self.encoded {
            return self.clone();
        }
        let enc = |s: &Option<String>, t| s.as_ref().map(|v| encode_uri_component(v, t));
        let mut q = QueryParams::default();
        for (k, vs) in self.query_params.iter() {
            let k = encode_uri_component(k, UriComponentType::QueryParam);
            for v in vs {
                q.add(
                    &k,
                    v.as_ref()
                        .map(|v| encode_uri_component(v, UriComponentType::QueryParam))
                        .as_deref(),
                );
            }
        }
        let host_type = if self.host.as_deref().is_some_and(|h| h.starts_with('[')) {
            UriComponentType::HostIpv6
        } else {
            UriComponentType::HostIpv4
        };
        UriComponents {
            scheme: enc(&self.scheme, UriComponentType::Scheme),
            ssp: enc(&self.ssp, UriComponentType::Uri),
            user_info: enc(&self.user_info, UriComponentType::UserInfo),
            host: enc(&self.host, host_type),
            port: self.port.clone(),
            // `pathSegment` data slashes (marked with NUL) become `%2F`.
            path: self
                .path
                .split('\u{0}')
                .map(|p| encode_uri_component(p, UriComponentType::Path))
                .collect::<Vec<_>>()
                .join("%2F"),
            query_params: q,
            fragment: enc(&self.fragment, UriComponentType::Fragment),
            encoded: true,
            encode_vars: false,
        }
    }

    /// Spring: `expand(UriTemplateVariables)`.
    pub fn expand_with(
        &self,
        vars: &mut dyn UriTemplateVariables,
    ) -> Result<UriComponents, String> {
        let e = self.encode_vars;
        let mut ex = |s: &Option<String>| -> Result<Option<String>, String> {
            s.as_ref().map(|v| expand_str(v, vars, e)).transpose()
        };
        let scheme = ex(&self.scheme)?;
        let ssp = ex(&self.ssp)?;
        let user_info = ex(&self.user_info)?;
        let host = ex(&self.host)?;
        let port = ex(&self.port)?;
        let path = expand_str(&self.path, vars, e)?;
        let mut q = QueryParams::default();
        for (k, vs) in self.query_params.iter() {
            let k = expand_str(k, vars, e)?;
            for v in vs {
                let v = v.as_ref().map(|v| expand_str(v, vars, e)).transpose()?;
                q.add(&k, v.as_deref());
            }
        }
        let fragment = self
            .fragment
            .as_ref()
            .map(|v| expand_str(v, vars, e))
            .transpose()?;
        Ok(UriComponents {
            scheme,
            ssp,
            user_info,
            host,
            port,
            path,
            query_params: q,
            fragment,
            encoded: self.encoded || self.encode_vars,
            encode_vars: false,
        })
    }

    /// Spring: `expand(Object...)` (positional).
    pub fn expand(&self, values: &[&str]) -> Result<UriComponents, String> {
        let owned: Vec<String> = values.iter().map(|s| s.to_string()).collect();
        self.expand_with(&mut VarArgs::new(&owned))
    }

    /// Spring: `expand(Map)`.
    pub fn expand_map(&self, values: &HashMap<&str, &str>) -> Result<UriComponents, String> {
        let mut m = values.clone();
        self.expand_with(&mut m)
    }

    /// Spring: `toUriString`.
    pub fn to_uri_string(&self) -> String {
        let mut s = String::new();
        if let Some(sc) = &self.scheme {
            s.push_str(sc);
            s.push(':');
        }
        if let Some(ssp) = &self.ssp {
            s.push_str(ssp);
        } else {
            if self.user_info.is_some() || self.host.is_some() {
                s.push_str("//");
                if let Some(u) = &self.user_info {
                    s.push_str(u);
                    s.push('@');
                }
                if let Some(h) = &self.host {
                    s.push_str(h);
                }
                if let Some(p) = self.port.as_deref().filter(|p| !p.is_empty() && *p != "-1") {
                    s.push(':');
                    s.push_str(p);
                }
            }
            if !self.path.is_empty() {
                if !s.is_empty() && !self.path.starts_with('/') && self.host.is_some() {
                    s.push('/');
                }
                s.push_str(&self.path.replace('\u{0}', "/"));
            }
            if let Some(q) = self.get_query() {
                s.push('?');
                s.push_str(&q);
            }
        }
        if let Some(f) = &self.fragment {
            s.push('#');
            s.push_str(f);
        }
        s
    }

    /// Spring: `toUri` (as a string). Fails for an invalid port, like `java.net.URI`.
    pub fn to_uri(&self) -> Result<String, String> {
        if let Some(p) = self.port.as_deref() {
            if !p.is_empty() && !p.contains('{') && p.parse::<u32>().is_err() {
                return Err(format!("The port must be an integer: {p}"));
            }
        }
        Ok(self.to_uri_string())
    }
}

impl std::fmt::Display for UriComponents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_uri_string())
    }
}

/// Builder for [`UriComponents`]. Spring: `org.springframework.web.util.UriComponentsBuilder`.
#[derive(Clone, Debug, Default)]
pub struct UriComponentsBuilder {
    scheme: Option<String>,
    ssp: Option<String>,
    user_info: Option<String>,
    host: Option<String>,
    port: Option<String>,
    path: String,
    query_params: QueryParams,
    fragment: Option<String>,
    encode_template: bool,
}

fn uri_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"\A(?:([^:/?#]+):)?",
            r"(?://(?:([^@\[/?#]*)@)?(\[[0-9A-Fa-f:.]*[%0-9A-Za-z]*\]|\[[^/?#]*|[^\[/?#:]*)(?::(\{[^}]+\}?|[^/?#]*))?)?",
            r"([^?#]*)(?:\?([^#]*))?(?:#(.*))?\z"
        ))
        .expect("uri regex")
    })
}

impl UriComponentsBuilder {
    /// Spring: `UriComponentsBuilder.newInstance()`.
    pub fn new_instance() -> Self {
        Self::default()
    }

    /// Spring: `UriComponentsBuilder.fromPath(path)`.
    pub fn from_path(path: &str) -> Self {
        Self::default().path(path)
    }

    /// Spring: `UriComponentsBuilder.fromUriString(uri)`. `Err` = Spring's
    /// `IllegalArgumentException` (e.g. an unterminated IPv6 host).
    pub fn from_uri_string(uri: &str) -> Result<Self, String> {
        let c = uri_regex()
            .captures(uri)
            .ok_or_else(|| format!("[{uri}] is not a valid URI"))?;
        let g = |i: usize| c.get(i).map(|m| m.as_str().to_string());
        let mut b = UriComponentsBuilder::default();
        let scheme = g(1);
        b.scheme = scheme.map(|s| if s.contains('{') { s } else { s.to_lowercase() });
        let has_authority = uri
            .get(c.get(1).map_or(0, |m| m.end() + 1)..)
            .is_some_and(|r| r.starts_with("//"));
        if b.scheme.is_some() && !has_authority {
            let rest = &uri[c.get(1).map_or(0, |m| m.end() + 1)..];
            let opaque = !rest.starts_with('/');
            if opaque {
                let (ssp, frag) = match rest.find('#') {
                    Some(i) => (&rest[..i], Some(&rest[i + 1..])),
                    None => (rest, None),
                };
                b.ssp = Some(ssp.to_string());
                b.fragment = frag.filter(|f| !f.is_empty()).map(str::to_string);
                return Ok(b);
            }
        }
        if has_authority {
            b.user_info = g(2);
            let host = g(3).unwrap_or_default();
            if host.starts_with('[') {
                if !host.ends_with(']') {
                    return Err("Invalid IPv6 host in [".to_string() + uri + "]");
                }
                // Something other than a port, path, query or fragment after the host.
                let after = c.get(3).map_or(0, |m| m.end());
                if let Some(ch) = uri[after..].chars().next() {
                    if !matches!(ch, ':' | '/' | '?' | '#') {
                        return Err(format!(
                            "Invalid character '{ch}' after IPv6 host in [{uri}]"
                        ));
                    }
                }
            }
            b.host = Some(host);
            b.port = g(4);
        }
        b.path = g(5).unwrap_or_default();
        if let Some(q) = g(6) {
            b.query_params.parse_into(&q);
        }
        b.fragment = g(7).filter(|f| !f.is_empty());
        Ok(b)
    }

    /// Spring: `scheme`.
    pub fn scheme(mut self, s: &str) -> Self {
        self.scheme = Some(s.to_string());
        self
    }
    /// Spring: `schemeSpecificPart`.
    pub fn scheme_specific_part(mut self, ssp: &str) -> Self {
        self.ssp = Some(ssp.to_string());
        self
    }
    /// Spring: `userInfo`.
    pub fn user_info(mut self, u: &str) -> Self {
        self.ssp = None;
        self.user_info = Some(u.to_string());
        self
    }
    /// Spring: `host`.
    pub fn host(mut self, h: &str) -> Self {
        self.ssp = None;
        self.host = Some(h.to_string());
        self
    }
    /// Spring: `port(int)`.
    pub fn port(mut self, p: i32) -> Self {
        self.port = if p < 0 { None } else { Some(p.to_string()) };
        self
    }
    /// Spring: `port(String)` (may be a template variable).
    pub fn port_str(mut self, p: &str) -> Self {
        self.port = Some(p.to_string());
        self
    }

    /// Spring: `path` (appends; duplicate slashes are collapsed).
    pub fn path(mut self, p: &str) -> Self {
        self.ssp = None;
        let mut s = std::mem::take(&mut self.path);
        s.push_str(p);
        self.path = collapse_slashes(&s);
        self
    }

    /// Spring: `pathSegment(String...)` (empty segments are skipped).
    pub fn path_segment(mut self, segments: &[&str]) -> Self {
        self.ssp = None;
        for seg in segments.iter().filter(|s| !s.is_empty()) {
            if !self.path.ends_with('/') {
                self.path.push('/');
            }
            // A `/` inside a segment is data: mark it with NUL so `encode()` emits `%2F`.
            self.path.push_str(&seg.replace('/', "\u{0}"));
        }
        self
    }

    /// Spring: `replacePath` (`None` clears).
    pub fn replace_path(mut self, p: Option<&str>) -> Self {
        self.path.clear();
        if let Some(p) = p {
            self = self.path(p);
        }
        self
    }

    /// Spring: `query` (parses and appends; `None` is a no-op).
    pub fn query(mut self, q: Option<&str>) -> Self {
        if let Some(q) = q {
            self.query_params.parse_into(q);
        }
        self
    }

    /// Spring: `replaceQuery` (`None` clears).
    pub fn replace_query(mut self, q: Option<&str>) -> Self {
        self.query_params = QueryParams::default();
        self.query(q)
    }

    /// Spring: `queryParam(name, values...)` (no values = a name-only parameter).
    pub fn query_param(mut self, name: &str, values: &[&str]) -> Self {
        if values.is_empty() {
            self.query_params.add(name, None);
        } else {
            for v in values {
                self.query_params.add(name, Some(v));
            }
        }
        self
    }

    /// Spring: `queryParamIfPresent(name, Optional)`.
    pub fn query_param_if_present(self, name: &str, value: Option<&[&str]>) -> Self {
        match value {
            Some(v) => self.query_param(name, v),
            None => self,
        }
    }

    /// Spring: `replaceQueryParam(name, values...)` (no values removes it).
    pub fn replace_query_param(mut self, name: &str, values: &[&str]) -> Self {
        self.query_params.remove(name);
        if values.is_empty() {
            self
        } else {
            self.query_param(name, values)
        }
    }

    /// Spring: `fragment`.
    pub fn fragment(mut self, f: &str) -> Self {
        self.fragment = if f.is_empty() {
            None
        } else {
            Some(f.to_string())
        };
        self
    }

    /// Spring: `uriComponents(UriComponents)`: copies the non-null components.
    pub fn uri_components(mut self, c: &UriComponents) -> Self {
        if let Some(s) = &c.scheme {
            self.scheme = Some(s.clone());
        }
        if let Some(s) = &c.ssp {
            self.ssp = Some(s.clone());
        }
        if let Some(s) = &c.user_info {
            self.user_info = Some(s.clone());
        }
        if let Some(s) = &c.host {
            self.host = Some(s.clone());
        }
        if let Some(s) = &c.port {
            self.port = Some(s.clone());
        }
        if !c.path.is_empty() {
            self.path = c.path.clone();
        }
        for (k, vs) in c.query_params.iter() {
            for v in vs {
                self.query_params.add(k, v.as_deref());
            }
        }
        if let Some(s) = &c.fragment {
            self.fragment = Some(s.clone());
        }
        self
    }

    /// Spring: `encode()`: template-encoding mode (literal parts encoded at build time,
    /// variable values strictly encoded at expand time).
    pub fn encode(mut self) -> Self {
        self.encode_template = true;
        self
    }

    fn assemble(&self, encoded: bool) -> UriComponents {
        let t = self.encode_template;
        let enc = |s: &Option<String>, ty| {
            s.as_ref()
                .map(|v| if t { encode_template(v, ty) } else { v.clone() })
        };
        let path = if t {
            // Encode per segment so data slashes from `pathSegment` become `%2F`.
            self.path
                .split('/')
                .map(|seg| {
                    encode_template(&seg.replace('\u{0}', "/"), UriComponentType::PathSegment)
                })
                .collect::<Vec<_>>()
                .join("/")
        } else {
            self.path.clone()
        };
        let mut q = QueryParams::default();
        for (k, vs) in self.query_params.iter() {
            let k = if t {
                encode_template(k, UriComponentType::QueryParam)
            } else {
                k.to_string()
            };
            for v in vs {
                let v = v.as_ref().map(|v| {
                    if t {
                        encode_template(v, UriComponentType::QueryParam)
                    } else {
                        v.clone()
                    }
                });
                q.add(&k, v.as_deref());
            }
        }
        UriComponents {
            scheme: self.scheme.clone(),
            ssp: enc(&self.ssp, UriComponentType::Uri),
            user_info: enc(&self.user_info, UriComponentType::UserInfo),
            host: enc(&self.host, UriComponentType::HostIpv4),
            port: self.port.clone(),
            path,
            query_params: q,
            fragment: enc(&self.fragment, UriComponentType::Fragment),
            encoded,
            encode_vars: t,
        }
    }

    /// Spring: `build()`.
    pub fn build(&self) -> UriComponents {
        self.assemble(false)
    }

    /// Spring: `build(boolean encoded)`: `true` = the components are already encoded.
    pub fn build_encoded(&self, encoded: bool) -> UriComponents {
        self.assemble(encoded)
    }

    /// Spring: `buildAndExpand(Object...)`.
    pub fn build_and_expand(&self, values: &[&str]) -> Result<UriComponents, String> {
        self.build().expand(values)
    }

    /// Spring: `buildAndExpand(Map)`.
    pub fn build_and_expand_map(
        &self,
        values: &HashMap<&str, &str>,
    ) -> Result<UriComponents, String> {
        self.build().expand_map(values)
    }

    /// Spring: `build(Object...)` (template-encodes, expands, returns the URI).
    pub fn build_uri(&self, values: &[&str]) -> Result<String, String> {
        self.clone().encode().build().expand(values)?.to_uri()
    }

    /// Spring: `toUriString` (encodes the components when there are no variables).
    pub fn to_uri_string(&self) -> String {
        self.build().encode().to_uri_string()
    }
}

fn collapse_slashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for c in s.chars() {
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
    out
}
