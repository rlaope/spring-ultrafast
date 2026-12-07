//! Request mapping conditions. Spring: `org.springframework.web.servlet.mvc.condition.*` and
//! `RequestMappingInfo`.
//!
//! Each condition has `combine` (type-level + method-level), `get_matching_condition` (the
//! subset that matches a request, or `None`) and `compare_to` (which of two matches is more
//! specific for a request), as in Spring.

use std::cmp::Ordering;

use ultrafast_web::{
    HttpHeaders, HttpMethod, MediaType, PathContainer, PathPattern, PathPatternParser,
};

use crate::request::Request;

fn is_pre_flight(req: &Request) -> bool {
    *req.method() == HttpMethod::OPTIONS
        && req.header(HttpHeaders::ORIGIN).is_some()
        && req
            .header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)
            .is_some()
}

fn ord(i: i64) -> Ordering {
    i.cmp(&0)
}

// ------------------------------------------------------------------------------ methods

/// Spring: `RequestMethodsRequestCondition`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestMethodsRequestCondition {
    methods: Vec<HttpMethod>,
}

impl RequestMethodsRequestCondition {
    /// A condition on the given methods (none: any method except a transparent `OPTIONS`).
    pub fn new(methods: &[HttpMethod]) -> Self {
        let mut out: Vec<HttpMethod> = Vec::new();
        for m in methods {
            if !out.contains(m) {
                out.push(m.clone());
            }
        }
        RequestMethodsRequestCondition { methods: out }
    }
    /// Spring: `getMethods`.
    pub fn get_methods(&self) -> &[HttpMethod] {
        &self.methods
    }
    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.methods.is_empty()
    }
    /// Spring: `combine` (union, type-level first).
    pub fn combine(&self, other: &Self) -> Self {
        if other.is_empty() {
            return self.clone();
        }
        if self.is_empty() {
            return other.clone();
        }
        let mut all = self.methods.clone();
        all.extend(other.methods.iter().cloned());
        Self::new(&all)
    }
    /// Spring: `getMatchingCondition`.
    pub fn get_matching_condition(&self, req: &Request) -> Option<Self> {
        if is_pre_flight(req) {
            if self.is_empty() {
                return Some(self.clone());
            }
            let expected = req.header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)?;
            return self.match_method(&HttpMethod::value_of(expected));
        }
        if self.is_empty() {
            if *req.method() == HttpMethod::OPTIONS {
                // OPTIONS is handled transparently unless declared explicitly.
                return None;
            }
            return Some(self.clone());
        }
        self.match_method(req.method())
    }
    fn match_method(&self, m: &HttpMethod) -> Option<Self> {
        if matches!(m, HttpMethod::Other(_)) {
            return None;
        }
        if self.methods.contains(m) {
            return Some(Self::new(std::slice::from_ref(m)));
        }
        if *m == HttpMethod::HEAD && self.methods.contains(&HttpMethod::GET) {
            return Some(Self::new(&[HttpMethod::GET]));
        }
        None
    }
    /// Spring: `compareTo` (more methods is less specific; HEAD beats GET).
    pub fn compare_to(&self, other: &Self, _req: &Request) -> Ordering {
        if other.methods.len() != self.methods.len() {
            return ord(other.methods.len() as i64 - self.methods.len() as i64);
        }
        if self.methods.len() == 1 {
            if self.methods.contains(&HttpMethod::HEAD) && other.methods.contains(&HttpMethod::GET)
            {
                return Ordering::Less;
            }
            if self.methods.contains(&HttpMethod::GET) && other.methods.contains(&HttpMethod::HEAD)
            {
                return Ordering::Greater;
            }
        }
        Ordering::Equal
    }
}

// ------------------------------------------------------------------- name=value expressions

/// A `name`, `!name`, `name=value` or `name!=value` expression. Spring:
/// `AbstractNameValueExpression` (`ParamExpression`, `HeaderExpression`).
#[derive(Clone, Debug)]
pub struct NameValueExpression {
    name: String,
    value: Option<String>,
    negated: bool,
    case_sensitive_name: bool,
}

impl PartialEq for NameValueExpression {
    fn eq(&self, o: &Self) -> bool {
        let names = if self.case_sensitive_name {
            self.name == o.name
        } else {
            self.name.eq_ignore_ascii_case(&o.name)
        };
        names && self.value == o.value && self.negated == o.negated
    }
}

impl NameValueExpression {
    fn parse(expression: &str, case_sensitive_name: bool) -> Self {
        match expression.find('=') {
            None => {
                let negated = expression.starts_with('!');
                NameValueExpression {
                    name: if negated {
                        expression[1..].to_string()
                    } else {
                        expression.to_string()
                    },
                    value: None,
                    negated,
                    case_sensitive_name,
                }
            }
            Some(sep) => {
                let negated = sep > 0 && expression.as_bytes()[sep - 1] == b'!';
                let name = if negated {
                    &expression[..sep - 1]
                } else {
                    &expression[..sep]
                };
                NameValueExpression {
                    name: name.to_string(),
                    value: Some(expression[sep + 1..].to_string()),
                    negated,
                    case_sensitive_name,
                }
            }
        }
    }
    /// Spring: `getName`.
    pub fn get_name(&self) -> &str {
        &self.name
    }
    /// Spring: `getValue`.
    pub fn get_value(&self) -> Option<&str> {
        self.value.as_deref()
    }
    /// Spring: `isNegated`.
    pub fn is_negated(&self) -> bool {
        self.negated
    }
    fn matches(&self, lookup: impl Fn(&str) -> Option<String>) -> bool {
        let found = lookup(&self.name);
        let is_match = match &self.value {
            Some(v) => found.as_deref() == Some(v.as_str()),
            None => found.is_some(),
        };
        self.negated != is_match
    }
}

impl std::fmt::Display for NameValueExpression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.value {
            Some(v) => write!(
                f,
                "{}{}={}",
                self.name,
                if self.negated { "!" } else { "" },
                v
            ),
            None => write!(f, "{}{}", if self.negated { "!" } else { "" }, self.name),
        }
    }
}

fn union(a: &[NameValueExpression], b: &[NameValueExpression]) -> Vec<NameValueExpression> {
    let mut out = a.to_vec();
    for e in b {
        if !out.contains(e) {
            out.push(e.clone());
        }
    }
    out
}

fn value_match_count(exprs: &[NameValueExpression]) -> i64 {
    exprs
        .iter()
        .filter(|e| e.value.is_some() && !e.negated)
        .count() as i64
}

/// Spring: `ParamsRequestCondition`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamsRequestCondition {
    expressions: Vec<NameValueExpression>,
}

impl ParamsRequestCondition {
    /// Parses `params` expressions.
    pub fn new(params: &[&str]) -> Self {
        let exprs: Vec<NameValueExpression> = params
            .iter()
            .map(|p| NameValueExpression::parse(p, true))
            .collect();
        ParamsRequestCondition {
            expressions: union(&[], &exprs),
        }
    }
    /// Spring: `getExpressions`.
    pub fn get_expressions(&self) -> &[NameValueExpression] {
        &self.expressions
    }
    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.expressions.is_empty()
    }
    /// Spring: `combine` (union).
    pub fn combine(&self, other: &Self) -> Self {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        ParamsRequestCondition {
            expressions: union(&self.expressions, &other.expressions),
        }
    }
    /// Spring: `getMatchingCondition` (every expression matches).
    pub fn get_matching_condition(&self, req: &Request) -> Option<Self> {
        let all = self
            .expressions
            .iter()
            .all(|e| e.matches(|n| req.param(n).map(str::to_string)));
        all.then(|| self.clone())
    }
    /// Spring: `compareTo` (more expressions, then more `name=value` ones, win).
    pub fn compare_to(&self, other: &Self, _req: &Request) -> Ordering {
        let r = other.expressions.len() as i64 - self.expressions.len() as i64;
        if r != 0 {
            return ord(r);
        }
        ord(value_match_count(&other.expressions) - value_match_count(&self.expressions))
    }
}

/// Spring: `HeadersRequestCondition` (`Accept` / `Content-Type` expressions go to
/// produces / consumes instead).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadersRequestCondition {
    expressions: Vec<NameValueExpression>,
}

impl HeadersRequestCondition {
    /// Parses `headers` expressions.
    pub fn new(headers: &[&str]) -> Self {
        let exprs: Vec<NameValueExpression> = headers
            .iter()
            .map(|h| NameValueExpression::parse(h, false))
            .filter(|e| {
                !e.name.eq_ignore_ascii_case("Accept")
                    && !e.name.eq_ignore_ascii_case("Content-Type")
            })
            .collect();
        HeadersRequestCondition {
            expressions: union(&[], &exprs),
        }
    }
    /// Spring: `getExpressions`.
    pub fn get_expressions(&self) -> &[NameValueExpression] {
        &self.expressions
    }
    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.expressions.is_empty()
    }
    /// Spring: `combine` (union).
    pub fn combine(&self, other: &Self) -> Self {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        HeadersRequestCondition {
            expressions: union(&self.expressions, &other.expressions),
        }
    }
    /// Spring: `getMatchingCondition` (a CORS pre-flight matches an empty condition).
    pub fn get_matching_condition(&self, req: &Request) -> Option<Self> {
        if is_pre_flight(req) {
            return Some(HeadersRequestCondition::default());
        }
        let all = self
            .expressions
            .iter()
            .all(|e| e.matches(|n| req.header(n).map(str::to_string)));
        all.then(|| self.clone())
    }
    /// Spring: `compareTo`.
    pub fn compare_to(&self, other: &Self, _req: &Request) -> Ordering {
        let r = other.expressions.len() as i64 - self.expressions.len() as i64;
        if r != 0 {
            return ord(r);
        }
        ord(value_match_count(&other.expressions) - value_match_count(&self.expressions))
    }
}

// --------------------------------------------------------------------- media type expressions

/// A `type/subtype` or `!type/subtype` expression. Spring: `AbstractMediaTypeExpression`.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaTypeExpression {
    media_type: MediaType,
    negated: bool,
}

impl MediaTypeExpression {
    fn parse(expression: &str) -> Result<Self, String> {
        let (negated, rest) = match expression.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, expression),
        };
        Ok(MediaTypeExpression {
            media_type: MediaType::parse_media_type(rest).map_err(|e| e.to_string())?,
            negated,
        })
    }
    /// Spring: `getMediaType`.
    pub fn get_media_type(&self) -> &MediaType {
        &self.media_type
    }
    /// Spring: `isNegated`.
    pub fn is_negated(&self) -> bool {
        self.negated
    }
    fn specificity(&self, other: &Self) -> Ordering {
        if self.media_type.is_more_specific(&other.media_type) {
            Ordering::Less
        } else if self.media_type.is_less_specific(&other.media_type) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
    fn match_parameters(&self, ct: &MediaType) -> bool {
        self.media_type.get_parameters().iter().all(|(k, v)| {
            if v.trim().is_empty() {
                return true;
            }
            match ct.get_parameter(k) {
                Some(cv) if !cv.trim().is_empty() => v.eq_ignore_ascii_case(cv),
                _ => true,
            }
        })
    }
}

impl std::fmt::Display for MediaTypeExpression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}",
            if self.negated { "!" } else { "" },
            self.media_type
        )
    }
}

fn parse_media_expressions(
    values: &[&str],
    headers: &[&str],
    header_name: &str,
) -> Result<Vec<MediaTypeExpression>, String> {
    let mut out: Vec<MediaTypeExpression> = Vec::new();
    let mut push = |e: MediaTypeExpression| {
        if !out.contains(&e) {
            out.push(e);
        }
    };
    for h in headers {
        let e = NameValueExpression::parse(h, false);
        if e.name.eq_ignore_ascii_case(header_name) {
            if let Some(v) = &e.value {
                for m in MediaType::parse_media_types(v).map_err(|x| x.to_string())? {
                    push(MediaTypeExpression {
                        media_type: m,
                        negated: e.negated,
                    });
                }
            }
        }
    }
    for v in values {
        push(MediaTypeExpression::parse(v)?);
    }
    // Stable sort by specificity, as Collections.sort.
    out.sort_by(|a, b| a.specificity(b));
    Ok(out)
}

/// Spring: `ConsumesRequestCondition#hasBody` (decided from the headers, not the bytes).
fn has_body(req: &Request) -> bool {
    let te = req.header("Transfer-Encoding").map(str::trim).unwrap_or("");
    let cl = req
        .header(HttpHeaders::CONTENT_LENGTH)
        .map(str::trim)
        .unwrap_or("");
    !te.is_empty() || (!cl.is_empty() && cl != "0")
}

/// Spring: `ConsumesRequestCondition`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsumesRequestCondition {
    expressions: Vec<MediaTypeExpression>,
    body_required: bool,
}

impl Default for ConsumesRequestCondition {
    fn default() -> Self {
        ConsumesRequestCondition {
            expressions: Vec::new(),
            body_required: true,
        }
    }
}

impl ConsumesRequestCondition {
    /// Parses `consumes` values (plus `Content-Type` expressions from `headers`).
    pub fn new(consumes: &[&str], headers: &[&str]) -> Result<Self, String> {
        Ok(ConsumesRequestCondition {
            expressions: parse_media_expressions(consumes, headers, "Content-Type")?,
            body_required: true,
        })
    }
    /// Spring: `getExpressions`.
    pub fn get_expressions(&self) -> &[MediaTypeExpression] {
        &self.expressions
    }
    /// Spring: `getConsumableMediaTypes` (non-negated).
    pub fn get_consumable_media_types(&self) -> Vec<MediaType> {
        self.expressions
            .iter()
            .filter(|e| !e.negated)
            .map(|e| e.media_type.clone())
            .collect()
    }
    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.expressions.is_empty()
    }
    /// Spring: `isBodyRequired`.
    pub fn is_body_required(&self) -> bool {
        self.body_required
    }
    /// Spring: `setBodyRequired` (from `@RequestBody(required)`).
    pub fn set_body_required(&mut self, required: bool) {
        self.body_required = required;
    }
    /// Spring: `combine` (method-level replaces type-level).
    pub fn combine(&self, other: &Self) -> Self {
        if other.is_empty() {
            self.clone()
        } else {
            other.clone()
        }
    }
    /// Spring: `getMatchingCondition`. A missing `Content-Type` counts as
    /// `application/octet-stream`; an unparseable one matches nothing.
    pub fn get_matching_condition(&self, req: &Request) -> Option<Self> {
        if is_pre_flight(req) || self.is_empty() {
            return Some(if self.is_empty() {
                self.clone()
            } else {
                Self::default()
            });
        }
        if !has_body(req) && !self.body_required {
            return Some(Self::default());
        }
        let ct = match req.content_type() {
            Ok(Some(ct)) => ct,
            Ok(None) => MediaType::application_octet_stream(),
            Err(_) => return None,
        };
        let result: Vec<MediaTypeExpression> = self
            .expressions
            .iter()
            .filter(|e| {
                let m = e.media_type.includes(&ct) && e.match_parameters(&ct);
                e.negated != m
            })
            .cloned()
            .collect();
        (!result.is_empty()).then_some(ConsumesRequestCondition {
            expressions: result,
            body_required: self.body_required,
        })
    }
    /// Spring: `compareTo` (any condition beats none; then the first expressions).
    pub fn compare_to(&self, other: &Self, _req: &Request) -> Ordering {
        match (self.is_empty(), other.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ => self.expressions[0].specificity(&other.expressions[0]),
        }
    }
}

/// The media types a request accepts (`Accept`, `*/*` when absent). Spring:
/// `ContentNegotiationManager` with the header strategy.
pub fn accepted_media_types(req: &Request) -> Result<Vec<MediaType>, String> {
    let mut out = req.headers().get_accept().map_err(|e| e.to_string())?;
    if out.is_empty() {
        return Ok(vec![MediaType::all()]);
    }
    MediaType::sort_by_specificity(&mut out);
    Ok(out)
}

/// Spring: `ProducesRequestCondition`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProducesRequestCondition {
    expressions: Vec<MediaTypeExpression>,
}

impl ProducesRequestCondition {
    /// Parses `produces` values (plus `Accept` expressions from `headers`).
    pub fn new(produces: &[&str], headers: &[&str]) -> Result<Self, String> {
        Ok(ProducesRequestCondition {
            expressions: parse_media_expressions(produces, headers, "Accept")?,
        })
    }
    /// Spring: `getExpressions`.
    pub fn get_expressions(&self) -> &[MediaTypeExpression] {
        &self.expressions
    }
    /// Spring: `getProducibleMediaTypes` (non-negated).
    pub fn get_producible_media_types(&self) -> Vec<MediaType> {
        self.expressions
            .iter()
            .filter(|e| !e.negated)
            .map(|e| e.media_type.clone())
            .collect()
    }
    /// Spring: `isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.expressions.is_empty()
    }
    /// Spring: `combine` (method-level replaces type-level).
    pub fn combine(&self, other: &Self) -> Self {
        if other.is_empty() {
            self.clone()
        } else {
            other.clone()
        }
    }
    /// Spring: `getMatchingCondition`.
    pub fn get_matching_condition(&self, req: &Request) -> Option<Self> {
        if is_pre_flight(req) {
            return Some(Self::default());
        }
        if self.is_empty() {
            return Some(self.clone());
        }
        let accepted = accepted_media_types(req).ok()?;
        let result: Vec<MediaTypeExpression> = self
            .expressions
            .iter()
            .filter(|e| {
                let m = accepted
                    .iter()
                    .any(|a| e.media_type.is_compatible_with(a) && e.match_parameters(a));
                e.negated != m
            })
            .cloned()
            .collect();
        if !result.is_empty() {
            Some(ProducesRequestCondition {
                expressions: result,
            })
        } else if accepted
            .iter()
            .any(|a| a.equals_type_and_subtype(&MediaType::all()))
        {
            Some(Self::default())
        } else {
            None
        }
    }
    fn to_compare(&self) -> Vec<MediaTypeExpression> {
        if self.expressions.is_empty() {
            vec![MediaTypeExpression {
                media_type: MediaType::all(),
                negated: false,
            }]
        } else {
            self.expressions.clone()
        }
    }
    /// Spring: `compareTo` (by position of the accepted types among the expressions).
    pub fn compare_to(&self, other: &Self, req: &Request) -> Ordering {
        if self.is_empty() && other.is_empty() {
            return Ordering::Equal;
        }
        let Ok(accepted) = accepted_media_types(req) else {
            return Ordering::Equal;
        };
        let (mine, theirs) = (self.to_compare(), other.to_compare());
        let idx_eq = |list: &[MediaTypeExpression], m: &MediaType| {
            list.iter()
                .position(|e| {
                    m.get_type().eq_ignore_ascii_case(e.media_type.get_type())
                        && m.get_subtype()
                            .eq_ignore_ascii_case(e.media_type.get_subtype())
                })
                .map_or(-1, |i| i as i64)
        };
        let idx_inc = |list: &[MediaTypeExpression], m: &MediaType| {
            list.iter()
                .position(|e| m.includes(&e.media_type))
                .map_or(-1, |i| i as i64)
        };
        let cmp_idx = |i1: i64, i2: i64| -> Ordering {
            if i1 != i2 {
                ord(i2 - i1)
            } else if i1 != -1 {
                let (e1, e2) = (&mine[i1 as usize], &theirs[i2 as usize]);
                match e1.specificity(e2) {
                    Ordering::Equal => e1.media_type.cmp(&e2.media_type),
                    o => o,
                }
            } else {
                Ordering::Equal
            }
        };
        for a in &accepted {
            let r = cmp_idx(idx_eq(&mine, a), idx_eq(&theirs, a));
            if r != Ordering::Equal {
                return r;
            }
            let r = cmp_idx(idx_inc(&mine, a), idx_inc(&theirs, a));
            if r != Ordering::Equal {
                return r;
            }
        }
        Ordering::Equal
    }
}

// ---------------------------------------------------------------------------- path patterns

/// Spring: `PathPatternsRequestCondition`.
#[derive(Clone, Debug, PartialEq)]
pub struct PathPatternsRequestCondition {
    patterns: Vec<PathPattern>,
    empty_mapping: bool,
}

impl Default for PathPatternsRequestCondition {
    fn default() -> Self {
        PathPatternsRequestCondition {
            patterns: vec![PathPatternParser::new().parse("").expect("empty pattern")],
            empty_mapping: true,
        }
    }
}

impl PathPatternsRequestCondition {
    /// Parses patterns (a missing leading `/` is added) with `parser`. No patterns is the
    /// "empty path mapping" (matches `""` and `/`).
    pub fn new(parser: &PathPatternParser, patterns: &[&str]) -> Result<Self, String> {
        if patterns.is_empty() {
            return Ok(Self::default());
        }
        let mut out: Vec<PathPattern> = Vec::new();
        for p in patterns {
            let p = if !p.trim().is_empty() && !p.starts_with('/') {
                format!("/{p}")
            } else {
                p.to_string()
            };
            let parsed = parser.parse(&p).map_err(|e| e.to_string())?;
            insert_sorted(&mut out, parsed);
        }
        Ok(PathPatternsRequestCondition {
            patterns: out,
            empty_mapping: false,
        })
    }
    /// Spring: `getPatterns` (sorted, most specific first).
    pub fn get_patterns(&self) -> &[PathPattern] {
        &self.patterns
    }
    /// Spring: `getPatternValues`.
    pub fn get_pattern_values(&self) -> Vec<String> {
        self.patterns
            .iter()
            .map(|p| p.get_pattern_string().to_string())
            .collect()
    }
    /// Spring: `isEmptyPathMapping`.
    pub fn is_empty_path_mapping(&self) -> bool {
        self.empty_mapping
    }
    /// Spring: `getDirectPaths` (patterns without syntax).
    pub fn get_direct_paths(&self) -> Vec<String> {
        if self.empty_mapping {
            return vec![String::new()];
        }
        self.patterns
            .iter()
            .filter(|p| !p.has_pattern_syntax())
            .map(|p| p.get_pattern_string().to_string())
            .collect()
    }
    /// Spring: `combine` (cartesian `PathPattern#combine`).
    pub fn combine(&self, other: &Self) -> Result<Self, String> {
        if other.empty_mapping {
            return Ok(self.clone());
        }
        if self.empty_mapping {
            return Ok(other.clone());
        }
        let mut out: Vec<PathPattern> = Vec::new();
        for a in &self.patterns {
            for b in &other.patterns {
                insert_sorted(&mut out, a.combine(b)?);
            }
        }
        Ok(PathPatternsRequestCondition {
            patterns: out,
            empty_mapping: false,
        })
    }
    /// Spring: `getMatchingCondition` (the patterns that match the lookup path).
    pub fn get_matching_condition(&self, path: &PathContainer) -> Option<Self> {
        let matching: Vec<PathPattern> = self
            .patterns
            .iter()
            .filter(|p| p.matches(path))
            .cloned()
            .collect();
        (!matching.is_empty()).then(|| PathPatternsRequestCondition {
            patterns: matching,
            empty_mapping: self.empty_mapping,
        })
    }
    /// Spring: `compareTo` (pattern by pattern, then more patterns win).
    pub fn compare_to(&self, other: &Self) -> Ordering {
        let mut a = self.patterns.iter();
        let mut b = other.patterns.iter();
        loop {
            match (a.next(), b.next()) {
                (Some(x), Some(y)) => {
                    let r = x.cmp(y);
                    if r != Ordering::Equal {
                        return r;
                    }
                }
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => return Ordering::Equal,
            }
        }
    }
}

/// Inserts into a list kept sorted by specificity, dropping a pattern that compares equal to
/// one already present (Spring keeps patterns in a `TreeSet`).
fn insert_sorted(list: &mut Vec<PathPattern>, p: PathPattern) {
    match list.binary_search_by(|x| x.cmp(&p)) {
        Ok(_) => {}
        Err(i) => list.insert(i, p),
    }
}

// -------------------------------------------------------------------------- RequestMappingInfo

/// All conditions of one mapping. Spring: `RequestMappingInfo`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestMappingInfo {
    /// Path patterns.
    pub patterns: PathPatternsRequestCondition,
    /// HTTP methods.
    pub methods: RequestMethodsRequestCondition,
    /// Query parameter expressions.
    pub params: ParamsRequestCondition,
    /// Header expressions.
    pub headers: HeadersRequestCondition,
    /// Consumable media types.
    pub consumes: ConsumesRequestCondition,
    /// Producible media types.
    pub produces: ProducesRequestCondition,
}

impl RequestMappingInfo {
    /// Spring: `RequestMappingInfo.paths(..)` builder.
    pub fn paths(paths: &[&str]) -> RequestMappingInfoBuilder {
        RequestMappingInfoBuilder {
            paths: paths.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }
    /// Spring: `combine` (type-level `self`, method-level `other`).
    pub fn combine(&self, other: &Self) -> Result<Self, String> {
        Ok(RequestMappingInfo {
            patterns: self.patterns.combine(&other.patterns)?,
            methods: self.methods.combine(&other.methods),
            params: self.params.combine(&other.params),
            headers: self.headers.combine(&other.headers),
            consumes: self.consumes.combine(&other.consumes),
            produces: self.produces.combine(&other.produces),
        })
    }
    /// Spring: `getMatchingCondition` (`path` is the parsed lookup path).
    pub fn get_matching_condition(&self, req: &Request, path: &PathContainer) -> Option<Self> {
        Some(RequestMappingInfo {
            methods: self.methods.get_matching_condition(req)?,
            params: self.params.get_matching_condition(req)?,
            headers: self.headers.get_matching_condition(req)?,
            consumes: self.consumes.get_matching_condition(req)?,
            produces: self.produces.get_matching_condition(req)?,
            patterns: self.patterns.get_matching_condition(path)?,
        })
    }
    /// Spring: `compareTo` (both infos already matched `req`).
    pub fn compare_to(&self, other: &Self, req: &Request) -> Ordering {
        if *req.method() == HttpMethod::HEAD {
            let r = self.methods.compare_to(&other.methods, req);
            if r != Ordering::Equal {
                return r;
            }
        }
        [
            self.patterns.compare_to(&other.patterns),
            self.params.compare_to(&other.params, req),
            self.headers.compare_to(&other.headers, req),
            self.consumes.compare_to(&other.consumes, req),
            self.produces.compare_to(&other.produces, req),
            self.methods.compare_to(&other.methods, req),
        ]
        .into_iter()
        .find(|o| *o != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
    }
}

impl std::fmt::Display for RequestMappingInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{{")?;
        let mut parts: Vec<String> = Vec::new();
        if !self.methods.is_empty() {
            let m: Vec<&str> = self
                .methods
                .get_methods()
                .iter()
                .map(HttpMethod::name)
                .collect();
            parts.push(if m.len() == 1 {
                m[0].to_string()
            } else {
                format!("[{}]", m.join(", "))
            });
        }
        let p = self.patterns.get_pattern_values();
        parts.push(if p.len() == 1 {
            p[0].clone()
        } else {
            format!("[{}]", p.join(", "))
        });
        let list = |v: Vec<String>| {
            if v.len() == 1 {
                v[0].clone()
            } else {
                format!("[{}]", v.join(", "))
            }
        };
        if !self.params.is_empty() {
            parts.push(format!(
                "params {}",
                list(
                    self.params
                        .get_expressions()
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                )
            ));
        }
        if !self.headers.is_empty() {
            parts.push(format!(
                "headers {}",
                list(
                    self.headers
                        .get_expressions()
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                )
            ));
        }
        if !self.consumes.is_empty() {
            parts.push(format!(
                "consumes {}",
                list(
                    self.consumes
                        .get_expressions()
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                )
            ));
        }
        if !self.produces.is_empty() {
            parts.push(format!(
                "produces {}",
                list(
                    self.produces
                        .get_expressions()
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                )
            ));
        }
        write!(f, "{}}}", parts.join(", "))
    }
}

/// Spring: `RequestMappingInfo.Builder`.
#[derive(Clone, Debug, Default)]
pub struct RequestMappingInfoBuilder {
    paths: Vec<String>,
    methods: Vec<HttpMethod>,
    params: Vec<String>,
    headers: Vec<String>,
    consumes: Vec<String>,
    produces: Vec<String>,
    body_required: Option<bool>,
}

impl RequestMappingInfoBuilder {
    /// Spring: `methods(..)`.
    pub fn methods(mut self, m: &[HttpMethod]) -> Self {
        self.methods = m.to_vec();
        self
    }
    /// Spring: `params(..)`.
    pub fn params(mut self, p: &[&str]) -> Self {
        self.params = p.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `headers(..)`.
    pub fn headers(mut self, h: &[&str]) -> Self {
        self.headers = h.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `consumes(..)`.
    pub fn consumes(mut self, c: &[&str]) -> Self {
        self.consumes = c.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Spring: `produces(..)`.
    pub fn produces(mut self, p: &[&str]) -> Self {
        self.produces = p.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Whether a body is required for the consumes condition (`@RequestBody(required)`).
    pub fn body_required(mut self, required: bool) -> Self {
        self.body_required = Some(required);
        self
    }
    /// Spring: `build()` with the default `PathPatternParser`.
    pub fn build(self) -> Result<RequestMappingInfo, String> {
        self.build_with(&PathPatternParser::new())
    }
    /// `build()` with a configured parser.
    pub fn build_with(self, parser: &PathPatternParser) -> Result<RequestMappingInfo, String> {
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        let headers = refs(&self.headers);
        let mut consumes = ConsumesRequestCondition::new(&refs(&self.consumes), &headers)?;
        if let Some(r) = self.body_required {
            consumes.set_body_required(r);
        }
        Ok(RequestMappingInfo {
            patterns: PathPatternsRequestCondition::new(parser, &refs(&self.paths))?,
            methods: RequestMethodsRequestCondition::new(&self.methods),
            params: ParamsRequestCondition::new(&refs(&self.params)),
            headers: HeadersRequestCondition::new(&headers),
            consumes,
            produces: ProducesRequestCondition::new(&refs(&self.produces), &headers)?,
        })
    }
}
