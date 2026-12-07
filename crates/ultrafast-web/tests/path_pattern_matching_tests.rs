//! Port of Spring's `org.springframework.web.util.pattern.PathPatternTests` (matching part).
#![allow(non_snake_case)]

use ultrafast_web::{PathContainer, PathMatchInfo, PathPattern, PathPatternParser};

fn parse(p: &str) -> PathPattern {
    PathPatternParser::new().parse(p).expect("pattern parses")
}

fn pc(p: &str) -> PathContainer {
    PathContainer::parse_path(p)
}

fn check_matches(t: &str, p: &str) {
    assert!(parse(t).matches(&pc(p)), "{t} should match {p}");
}

fn check_no_match(t: &str, p: &str) {
    assert!(!parse(t).matches(&pc(p)), "{t} should not match {p}");
}

fn check_capture(t: &str, p: &str, kv: &[&str]) -> Option<PathMatchInfo> {
    let r = parse(t).match_and_extract(&pc(p));
    for pair in kv.chunks(2) {
        let info = r.as_ref().unwrap_or_else(|| panic!("{t} should match {p}"));
        assert_eq!(
            info.get_uri_variables().get(pair[0]).map(String::as_str),
            Some(pair[1]),
            "value for {} ({t} vs {p})",
            pair[0]
        );
    }
    r
}

#[test]
fn path_pattern_tests__matching_tests__basic_matching() {
    check_matches("", "");
    check_no_match("/abc", "/");
    check_matches("/", "/");
    check_no_match("/", "/a");
    check_matches("foo/bar/", "foo/bar/");
    check_no_match("foo", "foobar");
    check_matches("/foo/bar", "/foo/bar");
    check_no_match("/foo/bar", "/foo/baz");
}

#[test]
fn path_pattern_tests__matching_tests__literal_path_elements() {
    check_matches("foo", "foo");
    check_no_match("foo", "bar");
    check_no_match("foo", "/foo");
    check_no_match("/foo", "foo");
    check_matches("/f", "/f");
    check_matches("/foo", "/foo");
    check_no_match("/foo", "/food");
    check_no_match("/food", "/foo");
    check_matches("/foo/", "/foo/");
    check_matches("/foo/bar/woo", "/foo/bar/woo");
    check_matches("foo/bar/woo", "foo/bar/woo");
}

#[test]
fn path_pattern_tests__matching_tests__question_marks() {
    check_no_match("a", "ab");
    check_matches("/f?o/bar", "/foo/bar");
    check_no_match("/foo/b2r", "/foo/bar");
    check_no_match("?", "te");
    check_matches("?", "a");
    check_matches("???", "abc");
    check_no_match("tes?", "te");
    check_no_match("tes?", "tes");
    check_no_match("tes?", "testt");
    check_no_match("tes?", "tsst");
    check_matches(".?.a", ".a.a");
    check_no_match(".?.a", ".aba");
    check_matches("/f?o/bar", "/f%20o/bar");
}

#[test]
fn path_pattern_tests__matching_tests__multiple_separators_in_pattern() {
    let pp = parse("a//b//c");
    assert_eq!(
        pp.to_chain_string(),
        "Literal(a) Separator(/) Separator(/) Literal(b) Separator(/) Separator(/) Literal(c)"
    );
    assert!(pp.matches(&pc("a//b//c")));
    assert_eq!(
        parse("a//**").to_chain_string(),
        "Literal(a) Separator(/) WildcardSegments(/**)"
    );
    check_matches("///abc", "///abc");
    check_no_match("///abc", "/abc");
    check_no_match("//", "/");
    check_matches("//", "//");
    check_no_match("///abc//d/e", "/abc/d/e");
    check_matches("///abc//d/e", "///abc//d/e");
    check_no_match("///abc//{def}//////xyz", "/abc/foo/xyz");
    check_matches("///abc//{def}//////xyz", "///abc//p//////xyz");
}

#[test]
fn path_pattern_tests__matching_tests__multiple_selectors_in_path() {
    check_no_match("/abc", "////abc");
    check_no_match("/", "//");
    check_no_match("/abc/def/ghi", "/abc//def///ghi");
    check_matches("////abc", "////abc");
    check_no_match("/abc//def", "/abc/def");
    check_no_match("/abc//def///ghi", "/abc/def/ghi");
    check_matches("/abc//def///ghi", "/abc//def///ghi");
}

#[test]
fn path_pattern_tests__matching_tests__multiple_separators_in_pattern_and_path() {
    check_no_match("///one///two///three", "//one/////two///////three");
    check_matches("//one/////two///////three", "//one/////two///////three");
    check_no_match("//one//two//three", "/one/////two/three");
    check_matches("/one/////two/three", "/one/////two/three");
    check_capture("///{foo}///bar", "///one///bar", &["foo", "one"]);
}

#[test]
fn path_pattern_tests__matching_tests__capture_segments_at_start() {
    check_matches("/{*foobar}/resource", "/resource");
    check_no_match("/{*foobar}/resource", "/resourceX");
    check_no_match("/{*foobar}/resource", "/foobar/resourceX");
    check_matches("/{*foobar}/resource", "/foobar/resource");
}

#[test]
fn path_pattern_tests__matching_tests__capture_segments_at_end() {
    check_matches("/resource/{*foobar}", "/resource");
    check_no_match("/resource/{*foobar}", "/resourceX");
    check_no_match("/resource/{*foobar}", "/resourceX/foobar");
    check_matches("/resource/{*foobar}", "/resource/foobar");
}

#[test]
fn path_pattern_tests__matching_tests__wildcards() {
    check_matches("/*/bar", "/foo/bar");
    check_no_match("/*/bar", "/foo/baz");
    check_no_match("/*/bar", "//bar");
    check_no_match("/*/bar", "/bar");
    check_matches("/f*/bar", "/foo/bar");
    check_matches("a/*", "a/");
    check_matches("/*", "/");
    check_matches("/a*b*c*d/bar", "/abcd/bar");
    check_matches("*a*", "testa");
    check_no_match("a/*", "a//");
    assert!(
        !PathPatternParser::new()
            .parse("a/*")
            .unwrap()
            .matches(&pc("a//"))
    );
    check_matches("a/*", "a/a");
}

#[test]
fn path_pattern_tests__matching_tests__wildcard_segments_start() {
    check_matches("/**/resource", "/resource");
    check_no_match("/**/resource", "/Xresource");
    check_no_match("/**/resource", "/foobar/resourceX");
    check_matches("/**/resource", "/foobar/resource");
    check_matches("/**/resource/test", "/foo/bar/resource/test");
    check_no_match("/**/resource/test", "/foo/bar/resource/t");
}

#[test]
fn path_pattern_tests__matching_tests__wildcard_segments_end() {
    check_matches("/resource/**", "/resource");
    check_no_match("/resource/**", "/resourceX");
    check_no_match("/resource/**", "/resourceX/foobar");
    check_matches("/resource/**", "/resource/foobar");
}

#[test]
fn path_pattern_tests__matching_tests__wildcard_segments_then_non_literal() {
    check_matches("/**/*.js", "/script.js");
    check_matches("/**/*.js", "/js/script.js");
    check_matches("/**/*.js", "/files/js/script.js");
    check_matches("/**/{type}/*.js", "/files/js/script.js");
    check_no_match("/**/*.js", "/files/style.css");
}

#[test]
fn path_pattern_tests__matching_tests__ant_path_matcher_tests() {
    check_matches("test", "test");
    check_matches("/test", "/test");
    check_matches("https://example.org", "https://example.org");
    check_no_match("/test.jpg", "test.jpg");
    check_no_match("test", "/test");
    check_no_match("/test", "test");
    check_matches("t?st", "test");
    check_matches("??st", "test");
    check_matches("tes?", "test");
    check_matches("te??", "test");
    check_matches("?es?", "test");
    check_no_match("tes?", "tes");
    check_no_match("tes?", "testt");
    check_no_match("tes?", "tsst");
    check_matches("*", "test");
    check_matches("test*", "test");
    check_matches("test*", "testTest");
    check_matches("test/*", "test/Test");
    check_matches("test/*", "test/t");
    check_matches("test/*", "test/");
    check_matches("*test*", "AnothertestTest");
    check_matches("*test", "Anothertest");
    check_matches("*.*", "test.");
    check_matches("*.*", "test.test");
    check_matches("*.*", "test.test.test");
    check_matches("test*aaa", "testblaaaa");
    check_no_match("test*", "tst");
    check_no_match("test*", "tsttest");
    check_no_match("test*", "test/t");
    check_no_match("test/*", "test");
    check_no_match("*test*", "tsttst");
    check_no_match("*test", "tsttst");
    check_no_match("*.*", "tsttst");
    check_no_match("test*aaa", "test");
    check_no_match("test*aaa", "testblaaab");
    check_matches("/?", "/a");
    check_matches("/?/a", "/a/a");
    check_matches("/a/?", "/a/b");
    check_matches("/??/a", "/aa/a");
    check_matches("/a/??", "/a/bb");
    check_matches("/**", "");
    check_matches("/books/**", "/books");
    check_matches("/**", "/testing/testing");
    check_matches("/*/**", "/testing/testing");
    check_matches("/bla*bla/test", "/blaXXXbla/test");
    check_matches("/*bla/test", "/XXXbla/test");
    check_no_match("/bla*bla/test", "/blaXXXbl/test");
    check_no_match("/*bla/test", "XXXblab/test");
    check_no_match("/*bla/test", "XXXbl/test");
    check_no_match("/????", "/bala/bla");
    check_matches("/foo/bar/**", "/foo/bar/");
    check_matches("/{bla}.html", "/testing.html");
    check_capture("/{bla}.*", "/testing.html", &["bla", "testing"]);
}

#[test]
fn path_pattern_tests__variable_capture_tests__constrained_matches() {
    check_capture("{foo:[0-9]*}", "123", &["foo", "123"]);
    check_no_match("{foo:[0-9]*}", "abc");
    check_no_match("/{foo:[0-9]*}", "abc");
    check_capture("/*/{foo:....}/**", "/foo/barg/foo", &["foo", "barg"]);
    check_capture(
        "/*/{foo:....}/**",
        "/foo/barg/abc/def/ghi",
        &["foo", "barg"],
    );
    check_no_match("{foo:....}", "99");
    check_matches("{foo:..}", "99");
    check_capture("/{abc:\\{\\}}", "/{}", &["abc", "{}"]);
    check_capture("/{abc:\\[\\]}", "/[]", &["abc", "[]"]);
    check_capture("/{abc:\\\\\\\\}", "/\\\\", &[]);
}

#[test]
fn path_pattern_tests__variable_capture_tests__capture_segments_at_start() {
    check_capture(
        "/{*foobar}/resource",
        "/foobar/resource",
        &["foobar", "/foobar"],
    );
    check_capture(
        "/{*something}/customer",
        "/99/customer",
        &["something", "/99"],
    );
    check_capture(
        "/{*something}/customer",
        "/aa/bb/cc/customer",
        &["something", "/aa/bb/cc"],
    );
    check_capture("/{*something}/customer", "/customer", &["something", ""]);
    check_capture(
        "/{*something}/customer",
        "//////99/customer",
        &["something", "//////99"],
    );
}

#[test]
fn path_pattern_tests__variable_capture_tests__capture_segments_at_end() {
    check_capture(
        "/resource/{*foobar}",
        "/resource/foobar",
        &["foobar", "/foobar"],
    );
    check_capture(
        "/customer/{*something}",
        "/customer/99",
        &["something", "/99"],
    );
    check_capture(
        "/customer/{*something}",
        "/customer/aa/bb/cc",
        &["something", "/aa/bb/cc"],
    );
    check_capture("/customer/{*something}", "/customer/", &["something", "/"]);
    check_capture(
        "/customer/////{*something}",
        "/customer/////",
        &["something", "/"],
    );
    check_capture(
        "/customer/////{*something}",
        "/customer//////",
        &["something", "//"],
    );
    check_capture(
        "/customer//////{*something}",
        "/customer//////99",
        &["something", "/99"],
    );
    check_capture("/customer/{*something}", "/customer", &["something", ""]);
    check_capture("/{*something}", "", &["something", ""]);
    check_capture(
        "/customer/{*something}",
        "/customer//////99",
        &["something", "//////99"],
    );
}

#[test]
fn path_pattern_tests__variable_capture_tests__encoding_and_bound_variables_capture_path_element() {
    check_capture("{var}", "f%20o", &["var", "f o"]);
    check_capture(
        "{var1}/{var2}",
        "f%20o/f%7Co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture(
        "{var1}/{var2}",
        "f%20o/f%7co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture("{var:foo}", "foo", &["var", "foo"]);
    check_capture("{var:f o}", "f%20o", &["var", "f o"]);
    check_capture("{var:f.o}", "f%20o", &["var", "f o"]);
    check_capture("{var:f\\|o}", "f%7co", &["var", "f|o"]);
    check_capture("{var:.*}", "x\ny", &["var", "x\ny"]);
}

#[test]
fn path_pattern_tests__variable_capture_tests__encoding_and_bound_variables_capture_the_rest_path_element()
 {
    check_capture("/{*var}", "/f%20o", &["var", "/f o"]);
    check_capture(
        "{var1}/{*var2}",
        "f%20o/f%7Co",
        &["var1", "f o", "var2", "/f|o"],
    );
    check_capture("/{*var}", "/foo", &["var", "/foo"]);
    check_capture("/{*var}", "/f%7co", &["var", "/f|o"]);
}

#[test]
fn path_pattern_tests__variable_capture_tests__encoding_and_bound_variables_regex_path_element() {
    check_capture(
        "/{var1:f o}_ _{var2}",
        "/f%20o_%20_f%7co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture(
        "/{var1}_{var2}",
        "/f%20o_foo",
        &["var1", "f o", "var2", "foo"],
    );
    check_capture(
        "/{var1}_ _{var2}",
        "/f%20o_%20_f%7co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture(
        "/{var1}_ _{var2:f\\|o}",
        "/f%20o_%20_f%7co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture(
        "/{var1:f o}_ _{var2:f\\|o}",
        "/f%20o_%20_f%7co",
        &["var1", "f o", "var2", "f|o"],
    );
    check_capture(
        "/{var1}_{var2}",
        "/f\noo_foo",
        &["var1", "f\noo", "var2", "foo"],
    );
}
