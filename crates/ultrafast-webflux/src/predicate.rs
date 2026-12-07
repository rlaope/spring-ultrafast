//! Request predicates. Spring: `RequestPredicate` and the factory methods of
//! `RequestPredicates` (`GET`, `path`, `accept`, `contentType`, `queryParam`, ...), including
//! Spring's attribute handling: a path predicate records the URI variables and the matching
//! pattern only when the whole predicate matches.

use std::collections::HashMap;
use std::sync::Arc;

use ultrafast_web::{HttpHeaders, HttpMethod, MediaType, PathPattern, PathPatternParser};

use crate::exchange::{Attributes, is_pre_flight_request};
use crate::request::{
    Headers, MATCHING_PATTERN_ATTRIBUTE, ServerRequest, URI_TEMPLATE_VARIABLES_ATTRIBUTE,
};

/// Deferred attribute changes of a successful match. Spring: `RequestModifyingPredicate.Result`.
pub type Modifier = Arc<dyn Fn(&Attributes) + Send + Sync>;

/// The result of [`RequestPredicate::test_internal`].
#[derive(Clone)]
pub struct PredicateResult {
    /// Whether the predicate matched.
    pub value: bool,
    /// Attribute changes to apply when the overall match succeeds.
    pub modify: Option<Modifier>,
}

impl PredicateResult {
    /// Spring: `Result.of(value)`.
    pub fn of(value: bool) -> Self {
        PredicateResult {
            value,
            modify: None,
        }
    }
    /// Applies the attribute changes.
    pub fn modify_attributes(&self, attrs: &Attributes) {
        if let Some(m) = &self.modify {
            m(attrs);
        }
    }
}

/// Spring: `RequestPredicates.Visitor`.
pub trait Visitor {
    /// A method predicate.
    fn method(&mut self, _methods: &[HttpMethod]) {}
    /// A path predicate.
    fn path(&mut self, _pattern: &str) {}
    /// A path extension predicate.
    fn path_extension(&mut self, _extension: &str) {}
    /// A header predicate.
    fn header(&mut self, _name: &str, _value: &str) {}
    /// A query parameter predicate.
    fn query_param(&mut self, _name: &str, _value: &str) {}
    /// Start of an `and`.
    fn start_and(&mut self) {}
    /// Between the operands of an `and`.
    fn and(&mut self) {}
    /// End of an `and`.
    fn end_and(&mut self) {}
    /// Start of an `or`.
    fn start_or(&mut self) {}
    /// Between the operands of an `or`.
    fn or(&mut self) {}
    /// End of an `or`.
    fn end_or(&mut self) {}
    /// Start of a negation.
    fn start_negate(&mut self) {}
    /// End of a negation.
    fn end_negate(&mut self) {}
    /// Any other predicate.
    fn unknown(&mut self, _predicate: &dyn RequestPredicateFn) {}
}

/// The behaviour of a request predicate. Spring: `RequestPredicate`.
pub trait RequestPredicateFn: Send + Sync {
    /// Tests the request and reports deferred attribute changes. Spring:
    /// `RequestModifyingPredicate#testInternal` (plain predicates just return their value).
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult;
    /// Spring: `RequestPredicate#nest`: the request to route the nested functions with.
    fn nest(&self, request: &ServerRequest) -> Option<ServerRequest> {
        if self.test_internal(request).value {
            Some(request.clone())
        } else {
            None
        }
    }
    /// Spring: `RequestPredicate#accept(Visitor)`.
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.unknown(self.as_dyn());
    }
    /// Spring: `toString()`.
    fn describe(&self) -> String {
        "<predicate>".to_string()
    }
    #[doc(hidden)]
    fn as_dyn(&self) -> &dyn RequestPredicateFn;
}

/// A shareable request predicate. Spring: `RequestPredicate`.
#[derive(Clone)]
pub struct RequestPredicate(pub(crate) Arc<dyn RequestPredicateFn>);

impl std::fmt::Debug for RequestPredicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.describe())
    }
}

impl std::fmt::Display for RequestPredicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.describe())
    }
}

impl RequestPredicate {
    /// Wraps a predicate implementation.
    pub fn new(p: impl RequestPredicateFn + 'static) -> Self {
        RequestPredicate(Arc::new(p))
    }

    /// A predicate from a closure. Spring: a `RequestPredicate` lambda.
    pub fn of(f: impl Fn(&ServerRequest) -> bool + Send + Sync + 'static) -> Self {
        Self::new(FnPredicate(Box::new(f)))
    }

    /// Spring: `test(request)`: applies the attribute changes when it matches.
    pub fn test(&self, request: &ServerRequest) -> bool {
        let r = self.0.test_internal(request);
        if r.value {
            r.modify_attributes(request.attributes());
        }
        r.value
    }

    /// The raw result (no attribute changes applied).
    pub fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        self.0.test_internal(request)
    }

    /// Spring: `nest(request)`.
    pub fn nest(&self, request: &ServerRequest) -> Option<ServerRequest> {
        self.0.nest(request)
    }

    /// Spring: `accept(visitor)`.
    pub fn accept(&self, visitor: &mut dyn Visitor) {
        self.0.accept(visitor)
    }

    /// Spring: `and(other)`.
    pub fn and(&self, other: RequestPredicate) -> RequestPredicate {
        Self::new(AndPredicate(self.clone(), other))
    }

    /// Spring: `or(other)`.
    pub fn or(&self, other: RequestPredicate) -> RequestPredicate {
        Self::new(OrPredicate(self.clone(), other))
    }

    /// Spring: `negate()`.
    pub fn negate(&self) -> RequestPredicate {
        Self::new(NegatePredicate(self.clone()))
    }
}

macro_rules! as_dyn {
    () => {
        fn as_dyn(&self) -> &dyn RequestPredicateFn {
            self
        }
    };
}

type BoolFn = Box<dyn Fn(&ServerRequest) -> bool + Send + Sync>;

struct FnPredicate(BoolFn);

impl RequestPredicateFn for FnPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        PredicateResult::of((self.0)(request))
    }
    as_dyn!();
}

struct AllPredicate;

impl RequestPredicateFn for AllPredicate {
    fn test_internal(&self, _r: &ServerRequest) -> PredicateResult {
        PredicateResult::of(true)
    }
    fn describe(&self) -> String {
        "*".to_string()
    }
    as_dyn!();
}

/// The method to match: `Access-Control-Request-Method` for a CORS pre-flight request.
fn effective_method(request: &ServerRequest) -> HttpMethod {
    if is_pre_flight_request(request.exchange().request()) {
        if let Some(m) = request
            .headers()
            .first_header(HttpHeaders::ACCESS_CONTROL_REQUEST_METHOD)
        {
            return HttpMethod::value_of(m);
        }
    }
    request.method().clone()
}

struct MethodsPredicate(Vec<HttpMethod>);

impl RequestPredicateFn for MethodsPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        PredicateResult::of(self.0.contains(&effective_method(request)))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.method(&self.0);
    }
    fn describe(&self) -> String {
        if self.0.len() == 1 {
            self.0[0].to_string()
        } else {
            let names: Vec<String> = self.0.iter().map(|m| m.to_string()).collect();
            format!("[{}]", names.join(", "))
        }
    }
    as_dyn!();
}

fn merge_patterns(old: Option<Arc<PathPattern>>, new: &PathPattern) -> PathPattern {
    match old {
        Some(o) => o.combine(new).unwrap_or_else(|_| new.clone()),
        None => new.clone(),
    }
}

struct PathPatternPredicate(PathPattern);

impl RequestPredicateFn for PathPatternPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        let Some(info) = self.0.match_and_extract(&request.path_container()) else {
            return PredicateResult::of(false);
        };
        let vars = info.get_uri_variables().clone();
        let pattern = self.0.clone();
        let existing = request.path_variables();
        PredicateResult {
            value: true,
            modify: Some(Arc::new(move |attrs: &Attributes| {
                let mut merged: HashMap<String, String> = existing.clone();
                merged.extend(vars.clone());
                attrs.put(URI_TEMPLATE_VARIABLES_ATTRIBUTE, merged);
                let old = attrs.get::<PathPattern>(MATCHING_PATTERN_ATTRIBUTE);
                attrs.put(MATCHING_PATTERN_ATTRIBUTE, merge_patterns(old, &pattern));
            })),
        }
    }
    fn nest(&self, request: &ServerRequest) -> Option<ServerRequest> {
        let info = self.0.match_start_of_path(&request.path_container())?;
        let mut vars = request.path_variables();
        vars.extend(info.get_uri_variables().clone());
        let attrs = request.attributes().copy();
        attrs.put(URI_TEMPLATE_VARIABLES_ATTRIBUTE, vars);
        let old = request.matching_pattern();
        attrs.put(MATCHING_PATTERN_ATTRIBUTE, merge_patterns(old, &self.0));
        Some(request.nested(info.get_path_matched().value(), attrs))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.path(self.0.get_pattern_string());
    }
    fn describe(&self) -> String {
        self.0.get_pattern_string().to_string()
    }
    as_dyn!();
}

type HeadersFn = Box<dyn Fn(&Headers<'_>) -> bool + Send + Sync>;

struct HeadersPredicate {
    test: HeadersFn,
    name: Option<(&'static str, String)>,
}

impl RequestPredicateFn for HeadersPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        if is_pre_flight_request(request.exchange().request()) {
            return PredicateResult::of(true);
        }
        PredicateResult::of((self.test)(&request.headers()))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        match &self.name {
            Some((n, v)) => visitor.header(n, v),
            None => visitor.unknown(self),
        }
    }
    fn describe(&self) -> String {
        match &self.name {
            Some((n, v)) => format!("{n}: {v}"),
            None => "<headers>".to_string(),
        }
    }
    as_dyn!();
}

struct QueryParamPredicate {
    name: String,
    test: Box<dyn Fn(&str) -> bool + Send + Sync>,
    value: Option<String>,
}

impl RequestPredicateFn for QueryParamPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        PredicateResult::of(
            request
                .query_param(&self.name)
                .is_some_and(|v| (self.test)(&v)),
        )
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.query_param(&self.name, self.value.as_deref().unwrap_or("<predicate>"));
    }
    fn describe(&self) -> String {
        format!(
            "?{} {}",
            self.name,
            self.value.as_deref().unwrap_or("<predicate>")
        )
    }
    as_dyn!();
}

struct PathExtensionPredicate {
    test: Box<dyn Fn(&str) -> bool + Send + Sync>,
    extension: Option<String>,
}

/// Spring: `UriUtils.extractFileExtension`.
fn extract_file_extension(path: &str) -> Option<&str> {
    let end = path.find(['?', '#']).unwrap_or(path.len());
    let path = &path[..end];
    let begin = path.rfind('/').map_or(0, |i| i + 1);
    let seg_end = path[begin..].find(';').map_or(path.len(), |i| begin + i);
    let seg = &path[begin..seg_end];
    seg.rfind('.').map(|i| &seg[i + 1..])
}

impl RequestPredicateFn for PathExtensionPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        PredicateResult::of(extract_file_extension(request.path()).is_some_and(|e| (self.test)(e)))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.path_extension(self.extension.as_deref().unwrap_or("<predicate>"));
    }
    fn describe(&self) -> String {
        format!("*.{}", self.extension.as_deref().unwrap_or("<predicate>"))
    }
    as_dyn!();
}

struct AndPredicate(RequestPredicate, RequestPredicate);

impl RequestPredicateFn for AndPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        let left = self.0.test_internal(request);
        if !left.value {
            return left;
        }
        // Attributes (URI variables) set by the left side are visible to the right side.
        let right_request = if left.modify.is_some() {
            let extra = Attributes::new();
            left.modify_attributes(&extra);
            request.with_extended_attributes(&extra)
        } else {
            request.clone()
        };
        let right = self.1.test_internal(&right_request);
        if !right.value {
            return right;
        }
        PredicateResult {
            value: true,
            modify: Some(Arc::new(move |attrs: &Attributes| {
                left.modify_attributes(attrs);
                right.modify_attributes(attrs);
            })),
        }
    }
    fn nest(&self, request: &ServerRequest) -> Option<ServerRequest> {
        self.0.nest(request).and_then(|r| self.1.nest(&r))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.start_and();
        self.0.accept(visitor);
        visitor.and();
        self.1.accept(visitor);
        visitor.end_and();
    }
    fn describe(&self) -> String {
        format!("({} && {})", self.0, self.1)
    }
    as_dyn!();
}

struct OrPredicate(RequestPredicate, RequestPredicate);

impl RequestPredicateFn for OrPredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        let left = self.0.test_internal(request);
        if left.value {
            left
        } else {
            self.1.test_internal(request)
        }
    }
    fn nest(&self, request: &ServerRequest) -> Option<ServerRequest> {
        self.0.nest(request).or_else(|| self.1.nest(request))
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.start_or();
        self.0.accept(visitor);
        visitor.or();
        self.1.accept(visitor);
        visitor.end_or();
    }
    fn describe(&self) -> String {
        format!("({} || {})", self.0, self.1)
    }
    as_dyn!();
}

struct NegatePredicate(RequestPredicate);

impl RequestPredicateFn for NegatePredicate {
    fn test_internal(&self, request: &ServerRequest) -> PredicateResult {
        let r = self.0.test_internal(request);
        PredicateResult {
            value: !r.value,
            modify: r.modify,
        }
    }
    fn accept(&self, visitor: &mut dyn Visitor) {
        visitor.start_negate();
        self.0.accept(visitor);
        visitor.end_negate();
    }
    fn describe(&self) -> String {
        format!("!{}", self.0)
    }
    as_dyn!();
}

/// Spring: `RequestPredicates` (static factory methods).
pub struct RequestPredicates;

#[allow(non_snake_case)]
impl RequestPredicates {
    /// Spring: `all()`.
    pub fn all() -> RequestPredicate {
        RequestPredicate::new(AllPredicate)
    }
    /// Spring: `method(HttpMethod)`.
    pub fn method(method: HttpMethod) -> RequestPredicate {
        RequestPredicate::new(MethodsPredicate(vec![method]))
    }
    /// Spring: `methods(HttpMethod...)`.
    pub fn methods(methods: &[HttpMethod]) -> RequestPredicate {
        RequestPredicate::new(MethodsPredicate(methods.to_vec()))
    }
    /// Spring: `path(pattern)` (a missing leading `/` is added). Panics on an invalid pattern,
    /// like Spring's `PatternParseException` at configuration time.
    pub fn path(pattern: &str) -> RequestPredicate {
        let parser = PathPatternParser::new();
        let full = parser.init_full_path_pattern(pattern);
        Self::path_predicates(&parser)(&full)
    }
    /// Spring: `pathPredicates(PathPatternParser)`.
    pub fn path_predicates(
        parser: &PathPatternParser,
    ) -> impl Fn(&str) -> RequestPredicate + use<> {
        let parser = *parser;
        move |pattern: &str| {
            let p = parser
                .parse(pattern)
                .unwrap_or_else(|e| panic!("invalid path pattern {pattern:?}: {e}"));
            RequestPredicate::new(PathPatternPredicate(p))
        }
    }
    /// Spring: `headers(Predicate<ServerRequest.Headers>)` (always true for a CORS pre-flight).
    pub fn headers(f: impl Fn(&Headers<'_>) -> bool + Send + Sync + 'static) -> RequestPredicate {
        RequestPredicate::new(HeadersPredicate {
            test: Box::new(f),
            name: None,
        })
    }
    /// Spring: `contentType(MediaType...)` (no `Content-Type` counts as
    /// `application/octet-stream`).
    pub fn content_type(types: &[MediaType]) -> RequestPredicate {
        let types = types.to_vec();
        let label = media_label(&types);
        RequestPredicate::new(HeadersPredicate {
            test: Box::new(move |h: &Headers<'_>| {
                let ct = h
                    .content_type()
                    .unwrap_or_else(MediaType::application_octet_stream);
                types.iter().any(|t| t.includes(&ct))
            }),
            name: Some((HttpHeaders::CONTENT_TYPE, label)),
        })
    }
    /// Spring: `accept(MediaType...)` (no `Accept` counts as `*/*`).
    pub fn accept(types: &[MediaType]) -> RequestPredicate {
        let types = types.to_vec();
        let label = media_label(&types);
        RequestPredicate::new(HeadersPredicate {
            test: Box::new(move |h: &Headers<'_>| {
                let mut accepted = h.accept();
                if accepted.is_empty() {
                    accepted = vec![MediaType::all()];
                } else {
                    MediaType::sort_by_specificity(&mut accepted);
                }
                accepted
                    .iter()
                    .any(|a| types.iter().any(|t| a.is_compatible_with(t)))
            }),
            name: Some((HttpHeaders::ACCEPT, label)),
        })
    }
    /// Spring: `GET(pattern)`.
    pub fn GET(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::GET).and(Self::path(pattern))
    }
    /// Spring: `HEAD(pattern)`.
    pub fn HEAD(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::HEAD).and(Self::path(pattern))
    }
    /// Spring: `POST(pattern)`.
    pub fn POST(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::POST).and(Self::path(pattern))
    }
    /// Spring: `PUT(pattern)`.
    pub fn PUT(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::PUT).and(Self::path(pattern))
    }
    /// Spring: `PATCH(pattern)`.
    pub fn PATCH(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::PATCH).and(Self::path(pattern))
    }
    /// Spring: `DELETE(pattern)`.
    pub fn DELETE(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::DELETE).and(Self::path(pattern))
    }
    /// Spring: `OPTIONS(pattern)`.
    pub fn OPTIONS(pattern: &str) -> RequestPredicate {
        Self::method(HttpMethod::OPTIONS).and(Self::path(pattern))
    }
    /// Spring: `pathExtension(String)` (case-insensitive).
    pub fn path_extension(extension: &str) -> RequestPredicate {
        let ext = extension.to_string();
        let e2 = ext.clone();
        RequestPredicate::new(PathExtensionPredicate {
            test: Box::new(move |s: &str| s.eq_ignore_ascii_case(&e2)),
            extension: Some(ext),
        })
    }
    /// Spring: `pathExtension(Predicate<String>)`.
    pub fn path_extension_matching(
        f: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> RequestPredicate {
        RequestPredicate::new(PathExtensionPredicate {
            test: Box::new(f),
            extension: None,
        })
    }
    /// Spring: `queryParam(name, value)`.
    pub fn query_param(name: &str, value: &str) -> RequestPredicate {
        let v = value.to_string();
        let v2 = v.clone();
        RequestPredicate::new(QueryParamPredicate {
            name: name.to_string(),
            test: Box::new(move |s: &str| s == v2),
            value: Some(v),
        })
    }
    /// Spring: `queryParam(name, Predicate<String>)`.
    pub fn query_param_matching(
        name: &str,
        f: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> RequestPredicate {
        RequestPredicate::new(QueryParamPredicate {
            name: name.to_string(),
            test: Box::new(f),
            value: None,
        })
    }
}

fn media_label(types: &[MediaType]) -> String {
    if types.len() == 1 {
        types[0].to_string()
    } else {
        let v: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        format!("[{}]", v.join(", "))
    }
}
