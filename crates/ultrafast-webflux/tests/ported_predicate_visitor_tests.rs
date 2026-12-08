#![allow(non_snake_case)]
//! Ports of Spring's `RequestPredicateAttributesTests`, `ToStringVisitorTests` and
//! `HandlerStrategiesTests` (spring-webflux, `org.springframework.web.reactive.function.server`).

use std::sync::Arc;

use ultrafast_webflux::predicate::{PredicateResult, RequestPredicateFn, Visitor};
use ultrafast_webflux::router::RouteAttributes;
use ultrafast_webflux::web::{HttpMethod, MediaType};
use ultrafast_webflux::{
    Attributes, HandlerFunction, HandlerStrategies, RequestPredicate, RequestPredicates,
    RouterFunctions, RouterVisitor, ServerHttpRequest, ServerRequest, ServerResponse,
};

// ------------------------------------------------------- RequestPredicateAttributesTests

/// Spring: `createRequest()` (`@BeforeEach`): the exchange carries `exchange=bar`.
fn request() -> ServerRequest {
    let request =
        ServerRequest::from_mock(ServerHttpRequest::get("https://example.com/path").build());
    request
        .exchange()
        .attributes()
        .put("exchange", "bar".to_string());
    request
}

/// Spring: `AddAttributePredicate extends RequestModifyingPredicate`.
struct AddAttributePredicate {
    result: bool,
    key: String,
    value: String,
}

impl RequestPredicateFn for AddAttributePredicate {
    fn test_internal(&self, _request: &ServerRequest) -> PredicateResult {
        let key = self.key.clone();
        let value = self.value.clone();
        PredicateResult {
            value: self.result,
            modify: Some(Arc::new(move |attrs: &Attributes| {
                attrs.put(&key, value.clone());
            })),
        }
    }
    fn as_dyn(&self) -> &dyn RequestPredicateFn {
        self
    }
}

fn add(result: bool, key: &str, value: &str) -> RequestPredicate {
    RequestPredicate::new(AddAttributePredicate {
        result,
        key: key.to_string(),
        value: value.to_string(),
    })
}

fn attr(request: &ServerRequest, name: &str) -> Option<String> {
    request
        .attributes()
        .get::<String>(name)
        .map(|v| (*v).clone())
}

#[test]
fn request_predicate_attributes_tests__negate_succeed() {
    let request = request();
    let predicate = add(false, "predicate", "baz").negate();
    assert!(predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert_eq!(attr(&request, "predicate").as_deref(), Some("baz"));
}

#[test]
fn request_predicate_attributes_tests__negate_fail() {
    let request = request();
    let predicate = add(true, "predicate", "baz").negate();
    assert!(!predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("baz"));
    assert!(!request.attributes().contains("predicate"));
}

#[test]
fn request_predicate_attributes_tests__and_both_succeed() {
    let request = request();
    let predicate = add(true, "left", "baz").and(add(true, "right", "qux"));
    assert!(predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert_eq!(attr(&request, "left").as_deref(), Some("baz"));
    assert_eq!(attr(&request, "right").as_deref(), Some("qux"));
}

#[test]
fn request_predicate_attributes_tests__and_left_succeed() {
    let request = request();
    let predicate = add(true, "left", "bar").and(add(false, "right", "qux"));
    assert!(!predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("left"));
    assert!(!request.attributes().contains("right"));
}

#[test]
fn request_predicate_attributes_tests__and_right_succeed() {
    let request = request();
    let predicate = add(false, "left", "bar").and(add(true, "right", "qux"));
    assert!(!predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("left"));
    assert!(!request.attributes().contains("right"));
}

#[test]
fn request_predicate_attributes_tests__and_both_fail() {
    let request = request();
    let predicate = add(false, "left", "bar").and(add(false, "right", "qux"));
    assert!(!predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("left"));
    assert!(!request.attributes().contains("right"));
}

#[test]
fn request_predicate_attributes_tests__or_both_succeed() {
    let request = request();
    let predicate = add(true, "left", "baz").or(add(true, "right", "qux"));
    assert!(predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert_eq!(attr(&request, "left").as_deref(), Some("baz"));
    assert!(!request.attributes().contains("right"));
}

#[test]
fn request_predicate_attributes_tests__or_left_succeed() {
    let request = request();
    let predicate = add(true, "left", "baz").or(add(false, "right", "qux"));
    assert!(predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert_eq!(attr(&request, "left").as_deref(), Some("baz"));
    assert!(!request.attributes().contains("right"));
}

#[test]
fn request_predicate_attributes_tests__or_right_succeed() {
    let request = request();
    let predicate = add(false, "left", "baz").or(add(true, "right", "qux"));
    assert!(predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("left"));
    assert_eq!(attr(&request, "right").as_deref(), Some("qux"));
}

#[test]
fn request_predicate_attributes_tests__or_both_fail() {
    let request = request();
    let predicate = add(false, "left", "baz").or(add(false, "right", "qux"));
    assert!(!predicate.test(&request));
    assert_eq!(attr(&request, "exchange").as_deref(), Some("bar"));
    assert!(!request.attributes().contains("left"));
    assert!(!request.attributes().contains("right"));
}

// ------------------------------------------------------------------ ToStringVisitorTests

/// Spring's package-private `ToStringVisitor`, ported over the two visitor traits.
#[derive(Default)]
struct ToStringVisitor {
    builder: String,
    indent: usize,
}

impl ToStringVisitor {
    fn indent(&mut self) {
        self.builder.push_str(&" ".repeat(self.indent));
    }
    fn result(&self) -> String {
        self.builder
            .strip_suffix('\n')
            .unwrap_or(&self.builder)
            .to_string()
    }
}

impl RouterVisitor for ToStringVisitor {
    fn start_nested(&mut self, predicate: &RequestPredicate) {
        self.indent();
        predicate.accept(self);
        self.builder.push_str(" => {\n");
        self.indent += 1;
    }
    fn end_nested(&mut self, _predicate: &RequestPredicate) {
        self.indent -= 1;
        self.indent();
        self.builder.push_str("}\n");
    }
    fn route(&mut self, predicate: &RequestPredicate, _handler: &HandlerFunction) {
        self.indent();
        predicate.accept(self);
        self.builder.push_str(" -> ");
        // Spring's `SimpleHandlerFunction#toString` is the empty string.
        self.builder.push('\n');
    }
    fn resources(&mut self, description: &str) {
        self.indent();
        self.builder.push_str(description);
        self.builder.push('\n');
    }
    fn attributes(&mut self, _attributes: &RouteAttributes) {}
}

impl Visitor for ToStringVisitor {
    fn method(&mut self, methods: &[HttpMethod]) {
        if methods.len() == 1 {
            self.builder.push_str(methods[0].name());
        } else {
            let names: Vec<&str> = methods.iter().map(|m| m.name()).collect();
            self.builder.push_str(&format!("[{}]", names.join(", ")));
        }
    }
    fn path(&mut self, pattern: &str) {
        self.builder.push_str(pattern);
    }
    fn path_extension(&mut self, extension: &str) {
        self.builder.push_str(&format!("*.{extension}"));
    }
    fn header(&mut self, name: &str, value: &str) {
        self.builder.push_str(&format!("{name}: {value}"));
    }
    fn query_param(&mut self, name: &str, value: &str) {
        self.builder.push_str(&format!("?{name} == {value}"));
    }
    fn start_and(&mut self) {
        self.builder.push('(');
    }
    fn and(&mut self) {
        self.builder.push_str(" && ");
    }
    fn end_and(&mut self) {
        self.builder.push(')');
    }
    fn start_or(&mut self) {
        self.builder.push('(');
    }
    fn or(&mut self) {
        self.builder.push_str(" || ");
    }
    fn end_or(&mut self) {
        self.builder.push(')');
    }
    fn start_negate(&mut self) {
        self.builder.push_str("!(");
    }
    fn end_negate(&mut self) {
        self.builder.push(')');
    }
    fn unknown(&mut self, predicate: &dyn RequestPredicateFn) {
        self.builder.push_str(&predicate.describe());
    }
}

#[test]
fn to_string_visitor_tests__nested() {
    let handler = HandlerFunction::sync(|_| Ok(ServerResponse::ok().build()));
    let router = RouterFunctions::builder()
        .path("/foo", |builder| {
            builder.path_router(
                "/bar",
                RouterFunctions::builder().get("/baz", handler).build(),
            )
        })
        .build();
    let mut visitor = ToStringVisitor::default();
    router.accept(&mut visitor);
    let expected = "/foo => {\n /bar => {\n  (GET && /baz) -> \n }\n}";
    assert_eq!(visitor.result(), expected);
}

fn test_predicate(predicate: RequestPredicate, expected: &str) {
    let mut visitor = ToStringVisitor::default();
    predicate.accept(&mut visitor);
    assert_eq!(visitor.result(), expected);
}

#[test]
fn to_string_visitor_tests__predicates() {
    test_predicate(RequestPredicates::methods(&[HttpMethod::GET]), "GET");
    test_predicate(
        RequestPredicates::methods(&[HttpMethod::GET, HttpMethod::POST]),
        "[GET, POST]",
    );
    test_predicate(RequestPredicates::path("/foo"), "/foo");
    test_predicate(
        RequestPredicates::content_type(&[MediaType::application_json()]),
        "Content-Type: application/json",
    );

    let mut visitor = ToStringVisitor::default();
    RequestPredicates::content_type(&[MediaType::application_json(), MediaType::text_plain()])
        .accept(&mut visitor);
    let s = visitor.result();
    let inner = s
        .strip_prefix("Content-Type: [")
        .and_then(|r| r.strip_suffix(']'))
        .expect("Content-Type: [.+, .+]");
    assert_eq!(inner.split(", ").count(), 2);
    assert!(s.contains("application/json"));
    assert!(s.contains("text/plain"));

    test_predicate(
        RequestPredicates::accept(&[MediaType::application_json()]),
        "Accept: application/json",
    );
    test_predicate(RequestPredicates::query_param("foo", "bar"), "?foo == bar");
    test_predicate(
        RequestPredicates::method(HttpMethod::GET).and(RequestPredicates::path("/foo")),
        "(GET && /foo)",
    );
    test_predicate(
        RequestPredicates::method(HttpMethod::GET).or(RequestPredicates::path("/foo")),
        "(GET || /foo)",
    );
    test_predicate(
        RequestPredicates::method(HttpMethod::GET).negate(),
        "!(GET)",
    );
    test_predicate(
        RequestPredicates::GET("/foo")
            .or(RequestPredicates::content_type(&[MediaType::text_plain()]))
            .and(RequestPredicates::accept(&[MediaType::application_json()]).negate()),
        "(((GET && /foo) || Content-Type: text/plain) && !(Accept: application/json))",
    );
}

// ---------------------------------------------------------------- HandlerStrategiesTests
// Spring also asserts `viewResolvers()` is empty; this crate has no view resolution
// (DESIGN.md section 7), so only the readers/writers (codecs) are checked.

#[test]
fn handler_strategies_tests__empty() {
    let strategies = HandlerStrategies::empty().build();
    assert!(strategies.codecs().codecs().is_empty());
    assert!(strategies.web_filters().is_empty());
}

#[test]
fn handler_strategies_tests__with_defaults() {
    let strategies = HandlerStrategies::with_defaults();
    assert!(!strategies.codecs().codecs().is_empty());
}
