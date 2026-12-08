//! Port of Spring's `org.springframework.http.server.DefaultPathContainerTests` and
//! `org.springframework.web.util.pattern.PathPatternRouteMatcherTests`. ultrafast has no
//! `PathPatternRouteMatcher` type; its behaviour is a `PathPatternParser` with
//! `PathOptions::MESSAGE_ROUTE` matching a route parsed with the same options, which is what the
//! route-matcher tests exercise here.
#![allow(non_snake_case)]

use ultrafast_web::{
    PathContainer, PathElement, PathOptions, PathPatternParser, util::MultiValueMap,
};

fn test_path_segment(raw_value: &str, value_to_match: &str, params: &MultiValueMap) {
    let container = PathContainer::parse_path(raw_value);
    if raw_value.is_empty() {
        assert!(container.elements().is_empty());
        return;
    }
    assert_eq!(container.elements().len(), 1, "raw {raw_value:?}");
    match &container.elements()[0] {
        PathElement::Segment {
            value,
            value_to_match: to_match,
            parameters,
        } => {
            assert_eq!(value, raw_value, "value: '{raw_value}'");
            assert_eq!(to_match, value_to_match, "valueToMatch: '{raw_value}'");
            assert_eq!(parameters, params, "params: '{raw_value}'");
        }
        other => panic!("expected a segment, got {other:?}"),
    }
}

#[test]
fn default_path_container_tests__path_segment() {
    let empty = MultiValueMap::new();
    // basic
    test_path_segment("cars", "cars", &empty);
    // empty
    test_path_segment("", "", &empty);
    // spaces
    test_path_segment("%20%20", "  ", &empty);
    test_path_segment("%20a%20", " a ", &empty);
}

#[test]
fn default_path_container_tests__path_segment_params() {
    // basic
    let mut params = MultiValueMap::new();
    params.add("colors", "red");
    params.add("colors", "blue");
    params.add("colors", "green");
    params.add("year", "2012");
    test_path_segment("cars;colors=red,blue,green;year=2012", "cars", &params);

    // trailing semicolon
    let mut params = MultiValueMap::new();
    params.add("p", "1");
    test_path_segment("path;p=1;", "path", &params);

    // params with spaces
    let mut params = MultiValueMap::new();
    params.add("param name", "param value");
    test_path_segment("path;param%20name=param%20value;%20", "path", &params);

    // empty params
    let mut params = MultiValueMap::new();
    params.add("p", "1");
    test_path_segment("path;;;%20;%20;p=1;%20", "path", &params);
}

fn path(input: &str, value: &str, expected_elements: &[&str]) {
    let path = PathContainer::parse_path_with(input, PathOptions::HTTP_PATH);
    assert_eq!(path.value(), value, "value: '{input}'");
    let elements: Vec<String> = path.elements().iter().map(PathElement::value).collect();
    assert_eq!(elements, expected_elements, "elements: {input}");
}

#[test]
fn default_path_container_tests__path() {
    // basic
    path("/a/b/c", "/a/b/c", &["/", "a", "/", "b", "/", "c"]);
    // root path
    path("/", "/", &["/"]);
    // empty path
    path("", "", &[]);
    path("%20%20", "%20%20", &["%20%20"]);
    // trailing slash
    path("/a/b/", "/a/b/", &["/", "a", "/", "b", "/"]);
    path("/a/b//", "/a/b//", &["/", "a", "/", "b", "/", "/"]);
    // extra slashes and spaces
    path("/%20", "/%20", &["/", "%20"]);
    path("//%20/%20", "//%20/%20", &["/", "/", "%20", "/", "%20"]);
}

#[test]
fn default_path_container_tests__sub_path() {
    // basic
    let path = PathContainer::parse_path("/a/b/c");
    assert_eq!(path.sub_path(0), path);
    assert_eq!(path.sub_path(2).value(), "/b/c");
    assert_eq!(path.sub_path(4).value(), "/c");
    // root path
    let path = PathContainer::parse_path("/");
    assert_eq!(path.sub_path(0).value(), "/");
    // trailing slash
    let path = PathContainer::parse_path("/a/b/");
    assert_eq!(path.sub_path(2).value(), "/b/");
}

#[test]
fn default_path_container_tests__path_with_custom_separator() {
    let path = PathContainer::parse_path_with("a.b%2Eb.c", PathOptions::MESSAGE_ROUTE);
    let decoded: Vec<&str> = path
        .elements()
        .iter()
        .filter_map(|e| match e {
            PathElement::Segment { value_to_match, .. } => Some(value_to_match.as_str()),
            PathElement::Separator(_) => None,
        })
        .collect();
    assert_eq!(decoded, ["a", "b.b", "c"]);
}

fn route_parser(options: PathOptions) -> PathPatternParser {
    let mut parser = PathPatternParser::new();
    parser.set_path_options(options);
    parser
}

#[test]
fn path_pattern_route_matcher_tests__match_route() {
    let parser = route_parser(PathOptions::MESSAGE_ROUTE);
    let route =
        PathContainer::parse_path_with("projects.spring-framework", PathOptions::MESSAGE_ROUTE);
    assert!(parser.parse("projects.{name}").unwrap().matches(&route));
}

#[test]
fn path_pattern_route_matcher_tests__match_route_with_custom_separator() {
    let options = PathOptions::create('/', false);
    let parser = route_parser(options);
    let route = PathContainer::parse_path_with("/projects/spring-framework", options);
    assert!(parser.parse("/projects/{name}").unwrap().matches(&route));
}

#[test]
fn path_pattern_route_matcher_tests__no_decoding_and_no_param_parsing() {
    let parser = route_parser(PathOptions::MESSAGE_ROUTE);
    let route = PathContainer::parse_path_with(
        "projects.spring%20framework;p=1",
        PathOptions::MESSAGE_ROUTE,
    );
    assert!(
        parser
            .parse("projects.spring%20framework;p=1")
            .unwrap()
            .matches(&route)
    );
}

#[test]
fn path_pattern_route_matcher_tests__separator_only_decoded() {
    let parser = route_parser(PathOptions::MESSAGE_ROUTE);
    let route =
        PathContainer::parse_path_with("projects.spring%2Eframework", PathOptions::MESSAGE_ROUTE);
    let info = parser
        .parse("projects.{project}")
        .unwrap()
        .match_and_extract(&route)
        .expect("route matches");
    assert_eq!(
        info.get_uri_variables().get("project").map(String::as_str),
        Some("spring.framework")
    );
}

fn assert_path_segment_params_are_immutable(
    path: &str,
    params: &MultiValueMap,
    options: PathOptions,
) {
    let container = PathContainer::parse_path_with(path, options);
    assert_eq!(container.elements().len(), 1);
    // `elements()` hands out `&PathElement`: the parameters can only be read, which is the
    // compile-time form of Spring's `UnsupportedOperationException` on `add`.
    match &container.elements()[0] {
        PathElement::Segment { parameters, .. } => assert_eq!(parameters, params),
        other => panic!("expected a segment, got {other:?}"),
    }
}

#[test]
fn default_path_container_tests__path_segment_params_are_immutable() {
    assert_path_segment_params_are_immutable("cars", &MultiValueMap::new(), PathOptions::HTTP_PATH);
    let mut params = MultiValueMap::new();
    params.add("colors", "red");
    params.add("colors", "blue");
    params.add("colors", "green");
    assert_path_segment_params_are_immutable(
        ";colors=red,blue,green",
        &params,
        PathOptions::HTTP_PATH,
    );
    assert_path_segment_params_are_immutable(
        ";colors=red,blue,green",
        &MultiValueMap::new(),
        PathOptions::MESSAGE_ROUTE,
    );
}
