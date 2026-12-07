//! CORS configuration. Spring: `org.springframework.web.cors.CorsConfiguration`.

use regex::Regex;

use crate::http::HttpMethod;

/// Spring: `CorsConfiguration.ALL`.
pub const ALL: &str = "*";

/// A list that remembers whether it is one of Spring's "permit default" sentinel lists
/// (Spring compares those by identity: `DEFAULT_PERMIT_ALL`, `DEFAULT_PERMIT_METHODS`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct List {
    items: Vec<String>,
    default: bool,
}

impl List {
    fn new() -> Self {
        List {
            items: Vec::new(),
            default: false,
        }
    }
    fn of(items: Vec<String>) -> Self {
        List {
            items,
            default: false,
        }
    }
    fn default_of(items: &[&str]) -> Self {
        List {
            items: items.iter().map(|s| s.to_string()).collect(),
            default: true,
        }
    }
}

#[derive(Clone, Debug)]
struct OriginPattern {
    declared: String,
    regex: Regex,
}

impl PartialEq for OriginPattern {
    fn eq(&self, other: &Self) -> bool {
        self.declared == other.declared
    }
}

impl OriginPattern {
    fn new(declared: &str) -> Self {
        let ports = Regex::new(r"\A(.*):\[(\*|\d+(,\d+)*)]\z").expect("ports regex");
        let (value, port_list) = match ports.captures(declared) {
            Some(c) => (
                c.get(1).map_or("", |m| m.as_str()).to_string(),
                Some(c.get(2).map_or("", |m| m.as_str()).to_string()),
            ),
            None => (declared.to_string(), None),
        };
        let mut re = value
            .split('*')
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join(".*");
        if let Some(p) = port_list {
            if p == ALL {
                re.push_str(r"(:\d+)?");
            } else {
                re.push_str(&format!(":({})", p.replace(',', "|")));
            }
        }
        OriginPattern {
            declared: declared.to_string(),
            regex: Regex::new(&format!(r"\A(?:{re})\z")).expect("origin pattern"),
        }
    }
}

const DEFAULT_PERMIT_METHODS: [&str; 3] = ["GET", "HEAD", "POST"];

/// Spring: `org.springframework.web.cors.CorsConfiguration`.
#[derive(Clone, Debug, PartialEq)]
pub struct CorsConfiguration {
    allowed_origins: Option<List>,
    allowed_origin_patterns: Option<Vec<OriginPattern>>,
    allowed_methods: Option<List>,
    /// `None` = any method (`*`).
    resolved_methods: Option<Vec<HttpMethod>>,
    allowed_headers: Option<List>,
    exposed_headers: Option<Vec<String>>,
    allow_credentials: Option<bool>,
    allow_private_network: Option<bool>,
    max_age: Option<i64>,
}

impl Default for CorsConfiguration {
    fn default() -> Self {
        CorsConfiguration {
            allowed_origins: None,
            allowed_origin_patterns: None,
            allowed_methods: None,
            resolved_methods: Some(vec![HttpMethod::GET, HttpMethod::HEAD]),
            allowed_headers: None,
            exposed_headers: None,
            allow_credentials: None,
            allow_private_network: None,
            max_age: None,
        }
    }
}

fn trim_trailing_slash(s: &str) -> String {
    s.strip_suffix('/').unwrap_or(s).to_string()
}

fn parse_comma_delimited(raw: &str, mut f: impl FnMut(String)) {
    if !raw.contains(',') {
        f(raw.to_string());
        return;
    }
    let mut start = 0;
    let mut in_ports = false;
    for (i, c) in raw.char_indices() {
        match c {
            '[' => in_ports = true,
            ']' => in_ports = false,
            ',' if !in_ports => {
                f(raw[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < raw.len() {
        f(raw[start..].trim().to_string());
    }
}

impl CorsConfiguration {
    /// Spring: `new CorsConfiguration()` (nothing allowed until configured).
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setAllowedOrigins`.
    pub fn set_allowed_origins(&mut self, origins: Option<Vec<&str>>) {
        match origins {
            None => self.allowed_origins = None,
            Some(o) => {
                self.allowed_origins = Some(List::new());
                for x in o {
                    self.add_allowed_origin(x);
                }
            }
        }
    }

    /// Spring: `getAllowedOrigins`.
    pub fn get_allowed_origins(&self) -> Option<&[String]> {
        self.allowed_origins.as_ref().map(|l| l.items.as_slice())
    }

    /// Spring: `addAllowedOrigin` (comma-delimited values are split).
    pub fn add_allowed_origin(&mut self, origin: &str) {
        let pats_empty = self
            .allowed_origin_patterns
            .as_ref()
            .is_none_or(|p| p.is_empty());
        match &mut self.allowed_origins {
            None => self.allowed_origins = Some(List::new()),
            Some(l) if l.default && pats_empty => l.default = false,
            _ => {}
        }
        let list = self.allowed_origins.as_mut().expect("set above");
        parse_comma_delimited(origin, |v| list.items.push(trim_trailing_slash(&v)));
    }

    /// Spring: `setAllowedOriginPatterns`.
    pub fn set_allowed_origin_patterns(&mut self, patterns: Option<Vec<&str>>) -> &mut Self {
        match patterns {
            None => self.allowed_origin_patterns = None,
            Some(p) => {
                self.allowed_origin_patterns = Some(Vec::new());
                for x in p {
                    self.add_allowed_origin_pattern(x);
                }
            }
        }
        self
    }

    /// Spring: `getAllowedOriginPatterns`.
    pub fn get_allowed_origin_patterns(&self) -> Option<Vec<String>> {
        self.allowed_origin_patterns
            .as_ref()
            .map(|p| p.iter().map(|o| o.declared.clone()).collect())
    }

    /// Spring: `addAllowedOriginPattern` (`https://*.example.com`, `:[8080,8081]`, `:[*]`).
    pub fn add_allowed_origin_pattern(&mut self, pattern: &str) {
        let mut values = Vec::new();
        parse_comma_delimited(pattern, |v| values.push(trim_trailing_slash(&v)));
        let pats = self.allowed_origin_patterns.get_or_insert_with(Vec::new);
        for v in values {
            pats.push(OriginPattern::new(&v));
            if self.allowed_origins.as_ref().is_some_and(|l| l.default) {
                self.allowed_origins = None;
            }
        }
    }

    /// Spring: `setAllowedMethods`.
    pub fn set_allowed_methods(&mut self, methods: Option<Vec<&str>>) {
        let owned: Option<Vec<String>> = methods.map(|m| m.into_iter().map(String::from).collect());
        self.set_allowed_methods_owned(owned);
    }

    fn set_allowed_methods_owned(&mut self, methods: Option<Vec<String>>) {
        self.allowed_methods = methods.clone().map(List::of);
        match methods {
            Some(m) if !m.is_empty() => {
                let mut resolved = Vec::new();
                for x in &m {
                    if x == ALL {
                        self.resolved_methods = None;
                        return;
                    }
                    resolved.push(HttpMethod::value_of(x));
                }
                self.resolved_methods = Some(resolved);
            }
            _ => self.resolved_methods = Some(vec![HttpMethod::GET, HttpMethod::HEAD]),
        }
    }

    /// Spring: `getAllowedMethods`.
    pub fn get_allowed_methods(&self) -> Option<&[String]> {
        self.allowed_methods.as_ref().map(|l| l.items.as_slice())
    }

    /// Spring: `addAllowedMethod`.
    pub fn add_allowed_method(&mut self, method: &str) {
        if method.trim().is_empty() {
            return;
        }
        match &self.allowed_methods {
            None => {
                self.allowed_methods = Some(List::new());
                self.resolved_methods = Some(Vec::new());
            }
            Some(l) if l.default => {
                let items = l.items.clone();
                self.set_allowed_methods_owned(Some(items));
            }
            _ => {}
        }
        if let Some(l) = &mut self.allowed_methods {
            l.items.push(method.to_string());
        }
        if method == ALL {
            self.resolved_methods = None;
        } else if let Some(r) = &mut self.resolved_methods {
            r.push(HttpMethod::value_of(method));
        }
    }

    /// Spring: `setAllowedHeaders`.
    pub fn set_allowed_headers(&mut self, headers: Option<Vec<&str>>) {
        self.allowed_headers = headers.map(|h| List::of(h.into_iter().map(String::from).collect()));
    }

    /// Spring: `getAllowedHeaders`.
    pub fn get_allowed_headers(&self) -> Option<&[String]> {
        self.allowed_headers.as_ref().map(|l| l.items.as_slice())
    }

    /// Spring: `addAllowedHeader`.
    pub fn add_allowed_header(&mut self, header: &str) {
        match &mut self.allowed_headers {
            None => self.allowed_headers = Some(List::new()),
            Some(l) if l.default => l.default = false,
            _ => {}
        }
        if let Some(l) = &mut self.allowed_headers {
            l.items.push(header.to_string());
        }
    }

    /// Spring: `setExposedHeaders`.
    pub fn set_exposed_headers(&mut self, headers: Option<Vec<&str>>) {
        self.exposed_headers = headers.map(|h| h.into_iter().map(String::from).collect());
    }

    /// Spring: `getExposedHeaders`.
    pub fn get_exposed_headers(&self) -> Option<&[String]> {
        self.exposed_headers.as_deref()
    }

    /// Spring: `addExposedHeader`.
    pub fn add_exposed_header(&mut self, header: &str) {
        self.exposed_headers
            .get_or_insert_with(Vec::new)
            .push(header.to_string());
    }

    /// Spring: `setAllowCredentials`.
    pub fn set_allow_credentials(&mut self, v: Option<bool>) {
        self.allow_credentials = v;
    }

    /// Spring: `getAllowCredentials`.
    pub fn get_allow_credentials(&self) -> Option<bool> {
        self.allow_credentials
    }

    /// Spring: `setAllowPrivateNetwork`.
    pub fn set_allow_private_network(&mut self, v: Option<bool>) {
        self.allow_private_network = v;
    }

    /// Spring: `getAllowPrivateNetwork`.
    pub fn get_allow_private_network(&self) -> Option<bool> {
        self.allow_private_network
    }

    /// Spring: `setMaxAge(Long)` (seconds).
    pub fn set_max_age(&mut self, v: Option<i64>) {
        self.max_age = v;
    }

    /// Spring: `getMaxAge`.
    pub fn get_max_age(&self) -> Option<i64> {
        self.max_age
    }

    /// Spring: `applyPermitDefaultValues` (all origins, GET/HEAD/POST, all headers, 30 min).
    pub fn apply_permit_default_values(mut self) -> Self {
        if self.allowed_origins.is_none() && self.allowed_origin_patterns.is_none() {
            self.allowed_origins = Some(List::default_of(&[ALL]));
        }
        if self.allowed_methods.is_none() {
            self.allowed_methods = Some(List::default_of(&DEFAULT_PERMIT_METHODS));
            self.resolved_methods = Some(
                DEFAULT_PERMIT_METHODS
                    .iter()
                    .map(|m| HttpMethod::value_of(m))
                    .collect(),
            );
        }
        if self.allowed_headers.is_none() {
            self.allowed_headers = Some(List::default_of(&[ALL]));
        }
        if self.max_age.is_none() {
            self.max_age = Some(1800);
        }
        self
    }

    /// Spring: `validateAllowCredentials`.
    pub fn validate_allow_credentials(&self) -> Result<(), String> {
        if self.allow_credentials == Some(true)
            && self
                .allowed_origins
                .as_ref()
                .is_some_and(|l| l.items.iter().any(|o| o == ALL))
        {
            return Err("When allowCredentials is true, allowedOrigins cannot contain the special value \"*\" since that cannot be set on the \"Access-Control-Allow-Origin\" response header. To allow credentials to a set of origins, list them explicitly or consider using \"allowedOriginPatterns\" instead.".into());
        }
        Ok(())
    }

    /// Spring: `validateAllowPrivateNetwork`.
    pub fn validate_allow_private_network(&self) -> Result<(), String> {
        if self.allow_private_network == Some(true)
            && self
                .allowed_origins
                .as_ref()
                .is_some_and(|l| l.items.iter().any(|o| o == ALL))
        {
            return Err("When allowPrivateNetwork is true, allowedOrigins cannot contain the special value \"*\" as it is not recommended from a security perspective. To allow private network access to a set of origins, list them explicitly or consider using \"allowedOriginPatterns\" instead.".into());
        }
        Ok(())
    }

    fn combine_lists(source: Option<&List>, other: Option<&List>) -> List {
        match (source, other) {
            (s, None) => s.cloned().unwrap_or_else(List::new),
            (None, Some(o)) => o.clone(),
            (Some(s), Some(o)) => {
                if s.default {
                    return o.clone();
                }
                if o.default {
                    return s.clone();
                }
                if s.items.iter().any(|x| x == ALL) || o.items.iter().any(|x| x == ALL) {
                    return List::of(vec![ALL.to_string()]);
                }
                let mut out = s.items.clone();
                for x in &o.items {
                    if !out.contains(x) {
                        out.push(x.clone());
                    }
                }
                List::of(out)
            }
        }
    }

    /// Spring: `combine` (`other` wins for scalar values; lists are merged).
    pub fn combine(&self, other: Option<&CorsConfiguration>) -> CorsConfiguration {
        let Some(other) = other else {
            return self.clone();
        };
        let mut config = self.clone();
        let origins = Self::combine_lists(
            self.allowed_origins.as_ref(),
            other.allowed_origins.as_ref(),
        );
        let patterns: Vec<OriginPattern> = match (
            &self.allowed_origin_patterns,
            &other.allowed_origin_patterns,
        ) {
            (s, None) => s.clone().unwrap_or_default(),
            (None, Some(o)) => o.clone(),
            (Some(s), Some(o)) => {
                if s.iter().chain(o.iter()).any(|p| p.declared == ALL) {
                    vec![OriginPattern::new(ALL)]
                } else {
                    let mut out = s.clone();
                    for p in o {
                        if !out.contains(p) {
                            out.push(p.clone());
                        }
                    }
                    out
                }
            }
        };
        config.allowed_origins = if origins.default && !patterns.is_empty() {
            None
        } else {
            Some(origins)
        };
        config.allowed_origin_patterns = Some(patterns);
        let methods = Self::combine_lists(
            self.allowed_methods.as_ref(),
            other.allowed_methods.as_ref(),
        );
        config.set_allowed_methods_owned(Some(methods.items));
        let headers = Self::combine_lists(
            self.allowed_headers.as_ref(),
            other.allowed_headers.as_ref(),
        );
        config.allowed_headers = Some(List::of(headers.items));
        let exposed = Self::combine_lists(
            self.exposed_headers.clone().map(List::of).as_ref(),
            other.exposed_headers.clone().map(List::of).as_ref(),
        );
        config.exposed_headers = Some(exposed.items);
        if let Some(c) = other.allow_credentials {
            config.allow_credentials = Some(c);
        }
        if let Some(c) = other.allow_private_network {
            config.allow_private_network = Some(c);
        }
        if let Some(m) = other.max_age {
            config.max_age = Some(m);
        }
        config
    }

    /// Spring: `checkOrigin`: the value for `Access-Control-Allow-Origin`, `Ok(None)` when not
    /// allowed, `Err` for Spring's `IllegalArgumentException` (credentials with `*`).
    pub fn check_origin(&self, origin: Option<&str>) -> Result<Option<String>, String> {
        let Some(origin) = origin.filter(|o| !o.trim().is_empty()) else {
            return Ok(None);
        };
        let to_check = trim_trailing_slash(origin);
        if let Some(l) = self
            .allowed_origins
            .as_ref()
            .filter(|l| !l.items.is_empty())
        {
            if l.items.iter().any(|o| o == ALL) {
                self.validate_allow_credentials()?;
                self.validate_allow_private_network()?;
                return Ok(Some(ALL.to_string()));
            }
            if l.items.iter().any(|o| o.eq_ignore_ascii_case(&to_check)) {
                return Ok(Some(origin.to_string()));
            }
        }
        if let Some(p) = &self.allowed_origin_patterns {
            if p.iter()
                .any(|p| p.declared == ALL || p.regex.is_match(&to_check))
            {
                return Ok(Some(origin.to_string()));
            }
        }
        Ok(None)
    }

    /// Spring: `checkHttpMethod`: the methods to list in `Access-Control-Allow-Methods`.
    pub fn check_http_method(&self, method: Option<&HttpMethod>) -> Option<Vec<HttpMethod>> {
        let method = method?;
        match &self.resolved_methods {
            None => Some(vec![method.clone()]),
            Some(r) if r.contains(method) => Some(r.clone()),
            Some(_) => None,
        }
    }

    /// Spring: `checkHeaders`: the allowed subset of the requested headers.
    pub fn check_headers(&self, requested: Option<&[&str]>) -> Option<Vec<String>> {
        let requested = requested?;
        if requested.is_empty() {
            return Some(Vec::new());
        }
        let allowed = self
            .allowed_headers
            .as_ref()
            .filter(|l| !l.items.is_empty())?;
        let any = allowed.items.iter().any(|h| h == ALL);
        let mut out = Vec::new();
        for h in requested {
            if h.trim().is_empty() {
                continue;
            }
            let h = h.trim();
            if any || allowed.items.iter().any(|a| a.eq_ignore_ascii_case(h)) {
                out.push(h.to_string());
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }
}
