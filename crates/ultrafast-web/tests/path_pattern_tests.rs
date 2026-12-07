//! Port of Spring's `PathPatternTests` (non-matching part) and `PathPatternParserTests`.
#![allow(non_snake_case)]

use std::cmp::Ordering;

use ultrafast_web::{PathContainer, PathOptions, PathPattern, PathPatternParser, PatternMessage};

fn parse(p: &str) -> PathPattern {
    PathPatternParser::new().parse(p).expect("pattern parses")
}

fn pc(p: &str) -> PathContainer {
    PathContainer::parse_path(p)
}

fn remaining(pattern: &str, path: &str) -> Option<String> {
    parse(pattern)
        .match_start_of_path(&pc(path))
        .map(|r| r.get_path_remaining().value().to_string())
}

fn extract(pattern: &str, path: &str) -> String {
    parse(pattern)
        .extract_path_within_pattern(&pc(path))
        .value()
        .to_string()
}

fn combine(a: &str, b: &str) -> Result<String, String> {
    parse(a)
        .combine(&parse(b))
        .map(|p| p.get_pattern_string().to_string())
}

fn cmp(a: &str, b: &str) -> Ordering {
    PathPattern::specificity_cmp(&parse(a), &parse(b))
}

fn elements_to_string(p: &str) -> String {
    pc(p)
        .elements()
        .iter()
        .map(|e| format!("[{}]", e.value()))
        .collect()
}

#[test]
fn path_pattern_tests__path_container() {
    assert_eq!(elements_to_string("/abc/def"), "[/][abc][/][def]");
    assert_eq!(elements_to_string("abc/def"), "[abc][/][def]");
    assert_eq!(elements_to_string("abc/def/"), "[abc][/][def][/]");
    assert_eq!(elements_to_string("abc//def//"), "[abc][/][/][def][/][/]");
    assert_eq!(elements_to_string("/"), "[/]");
    assert_eq!(elements_to_string("///"), "[/][/][/]");
}

#[test]
fn path_pattern_tests__has_pattern_syntax() {
    assert!(parse("/foo/*").has_pattern_syntax());
    assert!(parse("/foo/**").has_pattern_syntax());
    assert!(parse("/foo/{*elem}").has_pattern_syntax());
    assert!(parse("/f?o").has_pattern_syntax());
    assert!(parse("/f*").has_pattern_syntax());
    assert!(parse("/foo/{bar}/baz").has_pattern_syntax());
    assert!(!parse("/foo/bar").has_pattern_syntax());
}

#[test]
fn path_pattern_tests__path_remainder_basic_cases() {
    assert_eq!(remaining("/foo", "/foo/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/foo", "/foo/").as_deref(), Some("/"));
    assert_eq!(remaining("/foo*", "/foo/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/*", "/foo/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/{foo}", "/foo/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/foo", "/bar/baz"), None);
    assert_eq!(remaining("/**", "/foo/bar").as_deref(), Some(""));
    assert_eq!(remaining("/{*bar}", "/foo/bar").as_deref(), Some(""));
    assert_eq!(
        remaining("/a?b/d?e", "/aab/dde/bar").as_deref(),
        Some("/bar")
    );
    assert_eq!(
        remaining("/{abc}abc", "/xyzabc/bar").as_deref(),
        Some("/bar")
    );
    assert_eq!(remaining("/*y*", "/xyzxyz/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/", "/").as_deref(), Some(""));
    assert_eq!(remaining("/", "/a").as_deref(), Some("a"));
    assert_eq!(remaining("/", "/a/").as_deref(), Some("a/"));
    assert_eq!(remaining("/a{abc}", "/a/bar").as_deref(), Some("/bar"));
    assert_eq!(remaining("/foo//", "/foo///bar").as_deref(), Some("/bar"));
}

#[test]
fn path_pattern_tests__path_remaining_corner_cases() {
    assert_eq!(remaining("/foo", "/footastic/bar"), None);
    assert_eq!(remaining("/f?o", "/footastic/bar"), None);
    assert_eq!(remaining("/f*o*p", "/flooptastic/bar"), None);
    assert_eq!(remaining("/{abc}abc", "/xyzabcbar/bar"), None);
    assert_eq!(remaining("/resource/**", "/resourceX"), None);
    assert_eq!(remaining("/resource/**", "/resource").as_deref(), Some(""));
    assert_eq!(
        remaining("/**/resource", "/test/resource").as_deref(),
        Some("")
    );
    assert_eq!(
        remaining("/**/resource", "/test/resource/other").as_deref(),
        Some("/other")
    );
    assert_eq!(remaining("/resource/{*foo}", "/resourceX"), None);
    assert_eq!(
        remaining("/resource/{*foo}", "/resource").as_deref(),
        Some("")
    );

    let pri = parse("/aaa/{bbb}/c?d/e*f/*/g")
        .match_start_of_path(&pc("/aaa/b/ccd/ef/x/g/i"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "/i");
    assert_eq!(pri.get_uri_variables()["bbb"], "b");
    let pri = parse("/aaa/{bbb}/c?d/e*f/*/g/")
        .match_start_of_path(&pc("/aaa/b/ccd/ef/x/g/i"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "i");
    assert_eq!(pri.get_uri_variables()["bbb"], "b");
    let pri = parse("/{aaa}_{bbb}/e*f/{x}/g")
        .match_start_of_path(&pc("/aa_bb/ef/x/g/i"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "/i");
    assert_eq!(pri.get_uri_variables()["aaa"], "aa");
    assert_eq!(pri.get_uri_variables()["bbb"], "bb");
    assert_eq!(pri.get_uri_variables()["x"], "x");
    assert_eq!(remaining("/a/b", ""), None);
    assert_eq!(remaining("", "/a/b").as_deref(), Some("/a/b"));
    assert_eq!(remaining("", "").as_deref(), Some(""));
}

#[test]
fn path_pattern_tests__path_remaining_enhancements() {
    let pri = parse("/{this}/{one}/{here}")
        .match_start_of_path(&pc("/foo/bar/goo/boo"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "/boo");
    assert_eq!(pri.get_path_matched().value(), "/foo/bar/goo");
    assert_eq!(pri.get_uri_variables()["this"], "foo");
    assert_eq!(pri.get_uri_variables()["one"], "bar");
    assert_eq!(pri.get_uri_variables()["here"], "goo");
    let pri = parse("/aaa/{foo}")
        .match_start_of_path(&pc("/aaa/bbb"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "");
    assert_eq!(pri.get_path_matched().value(), "/aaa/bbb");
    assert_eq!(pri.get_uri_variables()["foo"], "bbb");
    let pri = parse("/aaa/bbb")
        .match_start_of_path(&pc("/aaa/bbb"))
        .unwrap();
    assert_eq!(pri.get_path_remaining().value(), "");
    assert_eq!(pri.get_path_matched().value(), "/aaa/bbb");
    assert!(pri.get_uri_variables().is_empty());
    let pp = parse("/*/{foo}/b*");
    assert!(pp.match_start_of_path(&pc("/foo")).is_none());
    let pri = pp.match_start_of_path(&pc("/abc/def/bhi")).unwrap();
    assert_eq!(pri.get_path_remaining().value(), "");
    assert_eq!(pri.get_uri_variables()["foo"], "def");
    let pri = pp.match_start_of_path(&pc("/abc/def/bhi/jkl")).unwrap();
    assert_eq!(pri.get_path_remaining().value(), "/jkl");
    assert_eq!(pri.get_uri_variables()["foo"], "def");
}

#[test]
fn path_pattern_tests__case_sensitivity() {
    let mut insensitive = PathPatternParser::new();
    insensitive.set_case_sensitive(false);
    let sensitive = PathPatternParser::new();
    let m = |p: &PathPatternParser, pat: &str, path: &str| p.parse(pat).unwrap().matches(&pc(path));
    assert!(m(&insensitive, "abc", "AbC"));
    assert!(!m(&insensitive, "abc", "def"));
    assert!(m(&insensitive, "fOo", "FoO"));
    assert!(m(&insensitive, "/fOo/bAr", "/FoO/BaR"));
    assert!(!m(&sensitive, "abc", "AbC"));
    assert!(!m(&sensitive, "fOo", "FoO"));
    assert!(!m(&sensitive, "/fOo/bAr", "/FoO/BaR"));
    assert!(m(&sensitive, "/fOO/bAr", "/fOO/bAr"));
    assert!(m(&insensitive, "{foo:[A-Z]*}", "abc"));
    assert!(m(&insensitive, "{foo:[A-Z]*}", "ABC"));
    assert!(!m(&sensitive, "{foo:[A-Z]*}", "abc"));
    assert!(m(&sensitive, "{foo:[A-Z]*}", "ABC"));
    assert!(m(&insensitive, "ab?", "AbC"));
    assert!(m(&insensitive, "fO?", "FoO"));
    assert!(m(&insensitive, "/fO?/bA?", "/FoO/BaR"));
    assert!(!m(&insensitive, "/fO?/bA?", "/bAr/fOo"));
    assert!(!m(&sensitive, "ab?", "AbC"));
    assert!(!m(&sensitive, "fO?", "FoO"));
    assert!(!m(&sensitive, "/fO?/bA?", "/FoO/BaR"));
    assert!(m(&sensitive, "/fO?/bA?", "/fOO/bAr"));
    assert!(m(&insensitive, "{abc:[A-Z]*}_{def:[A-Z]*}", "abc_abc"));
    assert!(m(&insensitive, "{abc:[A-Z]*}_{def:[A-Z]*}", "ABC_aBc"));
    assert!(!m(&sensitive, "{abc:[A-Z]*}_{def:[A-Z]*}", "abc_abc"));
    assert!(m(&sensitive, "{abc:[A-Z]*}_{def:[A-Z]*}", "ABC_ABC"));
    assert!(m(&insensitive, "*?a?*", "bab"));
    assert!(m(&insensitive, "*?a?*", "bAb"));
    assert!(!m(&sensitive, "*?A?*", "bab"));
    assert!(m(&sensitive, "*?A?*", "bAb"));
}

#[test]
fn path_pattern_tests__extract_path_within_pattern_wildards() {
    assert_eq!(extract("/**", "//"), "");
    assert_eq!(extract("/**", "/"), "");
    assert_eq!(extract("/**", ""), "");
    assert_eq!(extract("/**", "/foobar"), "foobar");
}

#[test]
fn path_pattern_tests__extract_path_within_pattern() {
    let cases = [
        ("/welcome*/", "/welcome/", "welcome"),
        ("/docs/commit.html", "/docs/commit.html", ""),
        ("/docs/*", "/docs/cvs/commit", "cvs/commit"),
        ("/docs/cvs/*.html", "/docs/cvs/commit.html", "commit.html"),
        ("/docs/**", "/docs/cvs/commit", "cvs/commit"),
        ("/doo/{*foobar}", "/doo/customer.html", "customer.html"),
        (
            "/doo/{*foobar}",
            "/doo/daa/customer.html",
            "daa/customer.html",
        ),
        ("/*.html", "/commit.html", "commit.html"),
        (
            "/docs/*/*/*/*",
            "/docs/cvs/other/commit.html",
            "cvs/other/commit.html",
        ),
        ("/d?cs/**", "/docs/cvs/commit", "docs/cvs/commit"),
        (
            "/docs/c?s/*.html",
            "/docs/cvs/commit.html",
            "cvs/commit.html",
        ),
        (
            "/d?cs/*/*.html",
            "/docs/cvs/commit.html",
            "docs/cvs/commit.html",
        ),
        ("/a/b/c*d*/*.html", "/a/b/cod/foo.html", "cod/foo.html"),
        ("a/{foo}/b/{bar}", "a/c/b/d", "c/b/d"),
        ("a/{foo}_{bar}/d/e", "a/b_c/d/e", "b_c/d/e"),
        ("aaa//*///ccc///ddd", "aaa//bbb///ccc///ddd", "bbb/ccc/ddd"),
        ("aaa//*///ccc///ddd", "aaa//bbb//ccc/ddd", "bbb/ccc/ddd"),
        ("aaa/c*/ddd/", "aaa/ccc///ddd///", "ccc/ddd"),
        ("", "", ""),
        ("/", "", ""),
        ("", "/", ""),
        ("//", "", ""),
        ("", "//", ""),
        ("//", "//", ""),
        ("//", "/", ""),
        ("/", "//", ""),
        ("/*/**", "/docs/cvs/commit///", "docs/cvs/commit"),
        ("/*/**", "/docs/cvs/commit/", "docs/cvs/commit"),
        ("/aaa/bbb/**", "/aaa///", ""),
        ("/aaa/bbb/**", "/aaa//", ""),
        ("/aaa/bbb/**", "/aaa/", ""),
        ("/docs/**", "/docs/cvs/commit///", "cvs/commit"),
        ("/docs/**", "/docs/cvs/commit/", "cvs/commit"),
    ];
    for (p, path, want) in cases {
        assert_eq!(extract(p, path), want, "{p} within {path}");
    }
}

#[test]
fn path_pattern_tests__extract_path_within_pattern_custom_separator() {
    let mut ppp = PathPatternParser::new();
    ppp.set_path_options(PathOptions::create('.', true));
    let pp = ppp.parse("test.**").unwrap();
    let container = PathContainer::parse_path_with(
        "test.projects..spring-framework",
        PathOptions::create('.', true),
    );
    let result = pp.extract_path_within_pattern(&container);
    assert_eq!(result.value(), "projects.spring-framework");
    assert_eq!(result.elements().len(), 3);
}

fn cap(t: &str, p: &str, k: &str) -> Option<String> {
    parse(t)
        .match_and_extract(&pc(p))
        .and_then(|i| i.get_uri_variables().get(k).cloned())
}

#[test]
fn path_pattern_tests__extract_uri_template_variables() {
    let m = |t: &str, p: &str| parse(t).matches(&pc(p));
    assert!(m("/{foo}", "/abc"));
    assert!(!m("/{foo}", "/"));
    assert!(!m("/{foo}", "//"));
    assert_eq!(cap("/{foo}", "/abc", "foo").as_deref(), Some("abc"));
    assert!(m("/{foo}/{bar}", "/abc/def"));
    assert!(!m("/{foo}/{bar}", "/def"));
    assert!(!m("/{foo}/{bar}", "/"));
    assert!(!m("/{foo}/{bar}", "//def"));
    assert!(!m("/{foo}/{bar}", "//"));
    assert!(m("/{foo}/boo", "/abc/boo"));
    assert!(m("/{foo}/boo", "/a/boo"));
    assert!(!m("/{foo}/boo", "/boo"));
    assert!(!m("/{foo}/boo", "//boo"));
    assert!(m("/{foo}*", "/abc"));
    assert!(!m("/{foo}*", "/"));
    assert_eq!(
        cap("/{word:[a-z]*}", "/abc", "word").as_deref(),
        Some("abc")
    );
    assert!(!m("/{word:[a-z]*}", "/1"));
    assert!(m("/{word:[a-z]*}", "/a"));
    assert!(!m("/{word:[a-z]*}", "/"));
    assert!(m("/{foo}{bar}", "/abcdef"));
    assert!(!m("/{foo}{bar}", "/"));
    assert!(!m("/{foo}{bar}", "//"));
    assert_eq!(
        cap("/{foo:[a-z][a-z]}{bar:[a-z]}", "/abc", "foo").as_deref(),
        Some("ab")
    );
    assert_eq!(
        cap("/{foo:[a-z][a-z]}{bar:[a-z]}", "/abc", "bar").as_deref(),
        Some("c")
    );
    assert!(m("/****", "/abcdef"));
    assert!(m("/****", "/"));
    assert!(m("/****", "//"));
    assert!(m("{hotel}", "1"));
    assert!(m("/hotels/{hotel}", "/hotels/1"));
    assert_eq!(
        cap("/hotels/{hotel}", "/hotels/1", "hotel").as_deref(),
        Some("1")
    );
    assert_eq!(
        cap("/h?tels/{hotel}", "/hotels/1", "hotel").as_deref(),
        Some("1")
    );
    assert_eq!(
        cap(
            "/hotels/{hotel}/bookings/{booking}",
            "/hotels/1/bookings/2",
            "booking"
        )
        .as_deref(),
        Some("2")
    );
    assert_eq!(
        cap("/*/hotels/*/{hotel}", "/foo/hotels/bar/1", "hotel").as_deref(),
        Some("1")
    );
    assert_eq!(
        cap("/{page}.html", "/42.html", "page").as_deref(),
        Some("42")
    );
    assert!(!m("/{var}", "/"));
    assert_eq!(cap("/{page}.*", "/42.html", "page").as_deref(), Some("42"));
    assert_eq!(cap("/A-{B}-C", "/A-b-C", "B").as_deref(), Some("b"));
    assert_eq!(
        cap("/{name}.{extension}", "/test.html", "extension").as_deref(),
        Some("html")
    );
    assert!(parse("/{one}/").match_and_extract(&pc("//")).is_none());
    assert!(parse("").match_and_extract(&pc("/abc")).is_none());
    assert!(
        parse("")
            .match_and_extract(&pc(""))
            .unwrap()
            .get_uri_variables()
            .is_empty()
    );
    assert_eq!(cap("{id}", "99", "id").as_deref(), Some("99"));
    assert_eq!(
        cap("/customer/{customerId}", "/customer/78", "customerId").as_deref(),
        Some("78")
    );
    assert_eq!(
        cap(
            "/customer/{customerId}/banana",
            "/customer/42/banana",
            "customerId"
        )
        .as_deref(),
        Some("42")
    );
    assert_eq!(cap("{id}/{id2}", "99/98", "id2").as_deref(), Some("98"));
    assert_eq!(
        cap("/foo/{bar}/boo/{baz}", "/foo/plum/boo/apple", "baz").as_deref(),
        Some("apple")
    );
    assert_eq!(
        cap("/{bla}.*", "/testing.html", "bla").as_deref(),
        Some("testing")
    );
    assert!(
        parse("/abc")
            .match_and_extract(&pc("/abc"))
            .unwrap()
            .get_uri_variables()
            .is_empty()
    );
    assert!(
        parse("/{bla}/foo")
            .match_and_extract(&pc("/a/foo"))
            .is_some()
    );
}

#[test]
fn path_pattern_tests__extract_uri_template_variables_regex() {
    let p = "{symbolicName:[\\w\\.]+}-{version:[\\w\\.]+}.jar";
    assert_eq!(
        cap(p, "com.example-1.0.0.jar", "symbolicName").as_deref(),
        Some("com.example")
    );
    assert_eq!(
        cap(p, "com.example-1.0.0.jar", "version").as_deref(),
        Some("1.0.0")
    );
    let p = "{symbolicName:[\\w\\.]+}-sources-{version:[\\w\\.]+}.jar";
    assert_eq!(
        cap(p, "com.example-sources-1.0.0.jar", "symbolicName").as_deref(),
        Some("com.example")
    );
    assert_eq!(
        cap(p, "com.example-sources-1.0.0.jar", "version").as_deref(),
        Some("1.0.0")
    );
}

#[test]
fn path_pattern_tests__extract_uri_template_vars_regex_qualifiers() {
    let p = "{symbolicName:[\\p{L}\\.]+}-sources-{version:[\\p{N}\\.]+}.jar";
    assert_eq!(
        cap(p, "com.example-sources-1.0.0.jar", "symbolicName").as_deref(),
        Some("com.example")
    );
    assert_eq!(
        cap(p, "com.example-sources-1.0.0.jar", "version").as_deref(),
        Some("1.0.0")
    );
    let p = "{symbolicName:[\\w\\.]+}-sources-{version:[\\d\\.]+}-{year:\\d{4}}{month:\\d{2}}{day:\\d{2}}.jar";
    let path = "com.example-sources-1.0.0-20100220.jar";
    assert_eq!(cap(p, path, "symbolicName").as_deref(), Some("com.example"));
    assert_eq!(cap(p, path, "version").as_deref(), Some("1.0.0"));
    assert_eq!(cap(p, path, "year").as_deref(), Some("2010"));
    assert_eq!(cap(p, path, "month").as_deref(), Some("02"));
    assert_eq!(cap(p, path, "day").as_deref(), Some("20"));
    let p = "{symbolicName:[\\p{L}\\.]+}-sources-{version:[\\p{N}\\.\\{\\}]+}.jar";
    assert_eq!(
        cap(p, "com.example-sources-1.0.0.{12}.jar", "version").as_deref(),
        Some("1.0.0.{12}")
    );
}

#[test]
fn path_pattern_tests__extract_uri_template_vars_regex_capturing_groups() {
    let pp = parse("/web/{id:foo(bar)?}_{goo}");
    let err = pp
        .try_match_and_extract(&pc("/web/foobar_goo"))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("The number of capturing groups in the pattern")
    );
}

#[test]
fn path_pattern_tests__combine_empty_patterns_should_return_empty() {
    assert_eq!(combine("", "").unwrap(), "");
}

#[test]
fn path_pattern_tests__combine_with_empty_pattern_should_return_pattern() {
    assert_eq!(combine("/hotels", "").unwrap(), "/hotels");
    assert_eq!(combine("", "/hotels").unwrap(), "/hotels");
}

#[test]
fn path_pattern_tests__combine_static_patterns_should_concatenate() {
    assert_eq!(combine("/hotels", "/booking").unwrap(), "/hotels/booking");
    assert_eq!(combine("/hotels", "booking").unwrap(), "/hotels/booking");
    assert_eq!(combine("/hotels/", "booking").unwrap(), "/hotels/booking");
    assert_eq!(combine("/1.0", "/foo/test").unwrap(), "/1.0/foo/test");
    assert_eq!(combine("/", "/hotel").unwrap(), "/hotel");
    assert_eq!(combine("/hotel/", "/booking").unwrap(), "/hotel/booking");
    assert_eq!(combine("", "/hotel").unwrap(), "/hotel");
    assert_eq!(combine("/hotel", "").unwrap(), "/hotel");
    assert_eq!(combine("/user", "/user").unwrap(), "/user/user");
}

#[test]
fn path_pattern_tests__combine_static_with_matching_should_concatenate() {
    assert_eq!(combine("/hotels", "*").unwrap(), "/hotels/*");
    assert_eq!(combine("/hotels", "{hotel}").unwrap(), "/hotels/{hotel}");
    assert_eq!(
        combine("/hotels", "{hotel}.*").unwrap(),
        "/hotels/{hotel}.*"
    );
}

#[test]
fn path_pattern_tests__combine_matching_with_static_should_merge_when_wildcard_match() {
    assert_eq!(combine("/hotels/*", "booking").unwrap(), "/hotels/booking");
    assert_eq!(combine("/hotels/*", "/booking").unwrap(), "/hotels/booking");
    assert_eq!(
        combine("/hotels/**", "/booking/rooms").unwrap(),
        "/hotels/booking/rooms"
    );
    assert_eq!(combine("/*.html", "/hotel.html").unwrap(), "/hotel.html");
    assert_eq!(combine("/*.html", "/hotel").unwrap(), "/hotel.html");
    assert_eq!(combine("/*", "/foo/bar").unwrap(), "/foo/bar");
    assert_eq!(combine("/*", "foo/bar").unwrap(), "/foo/bar");
}

#[test]
fn path_pattern_tests__combine_matching_with_static_should_concatenate_when_no_wildcard_match() {
    assert_eq!(
        combine("/{foo:.*[^0-9].*}", "/edit/").unwrap(),
        "/{foo:.*[^0-9].*}/edit/"
    );
    assert_eq!(combine("/{foo}", "/bar").unwrap(), "/{foo}/bar");
}

#[test]
fn path_pattern_tests__combine_matching_patterns_should_merge_when_match() {
    assert_eq!(
        combine("/hotels/*/booking", "{booking}").unwrap(),
        "/hotels/*/booking/{booking}"
    );
    assert_eq!(combine("/hotels/*", "{hotel}").unwrap(), "/hotels/{hotel}");
    assert_eq!(combine("/*.html", "/hotel.*").unwrap(), "/hotel.html");
    assert_eq!(combine("/**", "/*.html").unwrap(), "/*.html");
    assert_eq!(combine("/*", "/*.html").unwrap(), "/*.html");
    assert_eq!(combine("/*.*", "/*.html").unwrap(), "/*.html");
}

#[test]
fn path_pattern_tests__combine_matching_patterns_should_fail_when_no_match() {
    assert!(combine("/*.html", "/*.txt").is_err());
    assert!(combine("/a/b/c/*.html", "/d/e/f/hotel.*").is_err());
}

#[test]
fn path_pattern_tests__pattern_comparator() {
    use Ordering::*;
    assert_eq!(cmp("/hotels/new", "/hotels/new"), Equal);
    assert_eq!(cmp("/hotels/new", "/hotels/*"), Less);
    assert_eq!(cmp("/hotels/*", "/hotels/new"), Greater);
    assert_eq!(cmp("/hotels/*", "/hotels/*"), Equal);
    assert_eq!(cmp("/hotels/new", "/hotels/{hotel}"), Less);
    assert_eq!(cmp("/hotels/{hotel}", "/hotels/new"), Greater);
    assert_eq!(cmp("/hotels/{hotel}", "/hotels/{hotel}"), Equal);
    assert_eq!(
        cmp(
            "/hotels/{hotel}/booking",
            "/hotels/{hotel}/bookings/{booking}"
        ),
        Less
    );
    assert_eq!(
        cmp(
            "/hotels/{hotel}/bookings/{booking}",
            "/hotels/{hotel}/booking"
        ),
        Greater
    );
    assert_eq!(
        cmp(
            "/hotels/{hotel}/bookings/{booking}/customers/{customer}",
            "/**"
        ),
        Less
    );
    assert_eq!(
        cmp(
            "/**",
            "/hotels/{hotel}/bookings/{booking}/customers/{customer}"
        ),
        Greater
    );
    assert_eq!(cmp("/**", "/**"), Equal);
    assert_eq!(cmp("/hotels/{hotel}", "/hotels/*"), Less);
    assert_eq!(cmp("/hotels/*", "/hotels/{hotel}"), Greater);
    assert_eq!(cmp("/hotels/*", "/hotels/*/**"), Less);
    assert_eq!(cmp("/hotels/*/**", "/hotels/*"), Greater);
    assert_eq!(
        cmp(
            "/hotels/{hotel}/bookings/{booking}/customers/{customer}",
            "/hotels/**"
        ),
        Less
    );
    assert_eq!(
        cmp(
            "/hotels/**",
            "/hotels/{hotel}/bookings/{booking}/customers/{customer}"
        ),
        Greater
    );
    assert_eq!(cmp("/hotels/foo/bar/**", "/hotels/{hotel}"), Greater);
    assert_eq!(cmp("/hotels/{hotel}", "/hotels/foo/bar/**"), Less);
    assert_eq!(cmp("/**", "/hotels/{hotel}"), Greater);
    assert_eq!(cmp("/hotels", "/hotels2"), Greater);
    assert_eq!(cmp("*", "*/**"), Less);
    assert_eq!(cmp("*/**", "*"), Greater);
}

#[test]
fn path_pattern_tests__compare_spr15597() {
    let p1 = parse("/{foo}");
    let p2 = parse("/{foo}.*");
    let r1 = p1.match_and_extract(&pc("/file.txt")).unwrap();
    let r2 = p2.match_and_extract(&pc("/file.txt")).unwrap();
    assert_eq!(r1.get_uri_variables()["foo"], "file.txt");
    assert_eq!(r2.get_uri_variables()["foo"], "file");
    assert_eq!(p1.cmp(&p2), Ordering::Greater);
}

#[test]
fn path_pattern_tests__pattern_compare_with_null() {
    assert_eq!(
        PathPattern::specificity_cmp_opt(None, None),
        Ordering::Equal
    );
    assert_eq!(
        PathPattern::specificity_cmp_opt(Some(&parse("/abc")), None),
        Ordering::Less
    );
    assert_eq!(
        PathPattern::specificity_cmp_opt(None, Some(&parse("/abc"))),
        Ordering::Greater
    );
}

fn sorted(pats: &[&str]) -> Vec<String> {
    let mut v: Vec<PathPattern> = pats.iter().map(|p| parse(p)).collect();
    v.sort_by(PathPattern::specificity_cmp);
    v.iter()
        .map(|p| p.get_pattern_string().to_string())
        .collect()
}

#[test]
fn path_pattern_tests__pattern_comparator_sort() {
    let mut opt: Vec<Option<PathPattern>> = vec![None, Some(parse("/hotels/new"))];
    opt.sort_by(|a, b| PathPattern::specificity_cmp_opt(a.as_ref(), b.as_ref()));
    assert_eq!(opt[0].as_ref().unwrap().get_pattern_string(), "/hotels/new");
    assert!(opt[1].is_none());
    assert_eq!(
        sorted(&["/hotels/*", "/hotels/new"]),
        ["/hotels/new", "/hotels/*"]
    );
    assert_eq!(
        sorted(&["/hotels/new", "/hotels/*"]),
        ["/hotels/new", "/hotels/*"]
    );
    assert_eq!(
        sorted(&["/hotels/**", "/hotels/*"]),
        ["/hotels/*", "/hotels/**"]
    );
    assert_eq!(
        sorted(&["/hotels/*", "/hotels/**"]),
        ["/hotels/*", "/hotels/**"]
    );
    assert_eq!(
        sorted(&["/hotels/{hotel}", "/hotels/new"]),
        ["/hotels/new", "/hotels/{hotel}"]
    );
    assert_eq!(
        sorted(&["/hotels/new", "/hotels/{hotel}"]),
        ["/hotels/new", "/hotels/{hotel}"]
    );
    assert_eq!(
        sorted(&["/hotels/*", "/hotels/{hotel}", "/hotels/new"]),
        ["/hotels/new", "/hotels/{hotel}", "/hotels/*"]
    );
    assert_eq!(
        sorted(&["/hotels/n*", "/hotels/ne*"]),
        ["/hotels/ne*", "/hotels/n*"]
    );
    let mut v = [parse("/*/login.*"), parse("/*/endUser/action/login.*")];
    v.sort();
    assert_eq!(v[0].get_pattern_string(), "/*/endUser/action/login.*");
    assert_eq!(v[1].get_pattern_string(), "/*/login.*");
}

#[test]
fn path_pattern_tests__case_insensitive() {
    let mut pp = PathPatternParser::new();
    pp.set_case_sensitive(false);
    let p = pp.parse("/group/{groupName}/members").unwrap();
    assert!(p.matches(&pc("/group/sales/members")));
    assert!(p.matches(&pc("/Group/Sales/Members")));
    assert!(p.matches(&pc("/group/Sales/members")));
}

#[test]
fn path_pattern_tests__parameters() {
    let r = parse("/abc/{var}")
        .match_and_extract(&pc("/abc/one;two=three;four=five"))
        .unwrap();
    assert_eq!(r.get_uri_variables()["var"], "one");
    assert_eq!(
        r.get_matrix_variables()["var"].get_first("two"),
        Some("three")
    );
    assert_eq!(
        r.get_matrix_variables()["var"].get_first("four"),
        Some("five")
    );
    let r = parse("/abc/{var1}_{var2}")
        .match_and_extract(&pc("/abc/123_456;a=b;c=d"))
        .unwrap();
    assert_eq!(r.get_uri_variables()["var1"], "123");
    assert_eq!(r.get_uri_variables()["var2"], "456");
    assert!(!r.get_matrix_variables().contains_key("var1"));
    assert_eq!(r.get_matrix_variables()["var2"].get_first("a"), Some("b"));
    assert_eq!(r.get_matrix_variables()["var2"].get_first("c"), Some("d"));
    let r = parse("/{*var}")
        .match_and_extract(&pc("/abc/123_456;a=b;c=d"))
        .unwrap();
    assert_eq!(r.get_uri_variables()["var"], "/abc/123_456");
    assert_eq!(r.get_matrix_variables()["var"].get_first("a"), Some("b"));
    let r = parse("/{*var}")
        .match_and_extract(&pc("/abc/123_456;a=b;c=d/789;a=e;f=g"))
        .unwrap();
    assert_eq!(r.get_uri_variables()["var"], "/abc/123_456/789");
    assert_eq!(
        r.get_matrix_variables()["var"].get("a").unwrap(),
        &vec!["b".to_string(), "e".to_string()]
    );
    assert_eq!(r.get_matrix_variables()["var"].get_first("c"), Some("d"));
    assert_eq!(r.get_matrix_variables()["var"].get_first("f"), Some("g"));
    let r = parse("/abc/{var}")
        .match_and_extract(&pc("/abc/one"))
        .unwrap();
    assert_eq!(r.get_uri_variables()["var"], "one");
    assert!(!r.get_matrix_variables().contains_key("var"));
    assert!(parse("").match_and_extract(&pc("")).is_some());
    assert!(parse("").match_and_extract(&pc("/")).is_some());
}

#[test]
fn path_pattern_tests__regex_path_element_patterns() {
    assert!(parse("/{var:\\\\}").matches(&pc("/\\")));
    assert!(!parse("/{var:\\/}").matches(&pc("/aaa")));
    assert_eq!(cap("/{var:[^\\/]*}", "/foo", "var").as_deref(), Some("foo"));
    assert_eq!(cap("/{var:\\[*}", "/[[[", "var").as_deref(), Some("[[["));
    assert_eq!(cap("/{var:[\\{]*}", "/{{{", "var").as_deref(), Some("{{{"));
    assert_eq!(cap("/{var:[\\}]*}", "/}}}", "var").as_deref(), Some("}}}"));
}

// ---------------------------------------------------------------- PathPatternParserTests

fn check_structure(p: &str) -> PathPattern {
    let pp = parse(p);
    assert_eq!(pp.compute_pattern_string(), p);
    pp
}

fn assert_elements(p: &PathPattern, want: &[&str]) {
    let got = p.element_class_names();
    assert!(
        got.len() >= want.len(),
        "ran out of data: {}",
        p.to_chain_string()
    );
    assert_eq!(
        &got[..want.len()],
        want,
        "pattern is {}",
        p.to_chain_string()
    );
}

const SEP: &str = "SeparatorPathElement";
const LIT: &str = "LiteralPathElement";
const WS: &str = "WildcardSegmentsPathElement";
const RE: &str = "RegexPathElement";
const CV: &str = "CaptureVariablePathElement";
const CS: &str = "CaptureSegmentsPathElement";

#[test]
fn path_pattern_parser_tests__structure_tests__literal_patterns() {
    for p in ["/", "/foo", "foo", "foo/", "/foo/", ""] {
        check_structure(p);
    }
}

#[test]
fn path_pattern_parser_tests__structure_tests__single_char_wildcard_patterns() {
    let p = check_structure("?");
    assert_elements(&p, &["SingleCharWildcardedPathElement"]);
    check_structure("/?/");
    check_structure("/?abc?/");
}

#[test]
fn path_pattern_parser_tests__structure_tests__wildcard_segments_start_of_path_patterns() {
    assert_elements(&check_structure("/**/foo"), &[WS, SEP, LIT]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__wildcard_segment_end_of_path_patterns() {
    assert_elements(&check_structure("/**"), &[WS]);
    assert_elements(&check_structure("/foo/**"), &[SEP, LIT, WS]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__regexp_segment_is_not_wildcard_segment() {
    assert_elements(&check_structure("/**acb"), &[SEP, RE]);
    assert_elements(&check_structure("/a**bc"), &[SEP, RE]);
    assert_elements(&check_structure("/abc**"), &[SEP, RE]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__partial_capturing_patterns() {
    assert_elements(&check_structure("{foo}abc"), &[RE]);
    for p in [
        "abc{foo}",
        "/abc{foo}",
        "{foo}def/",
        "/abc{foo}def/",
        "{foo}abc{bar}",
        "{foo}abc{bar}/",
        "/{foo}abc{bar}/",
    ] {
        check_structure(p);
    }
}

#[test]
fn path_pattern_parser_tests__structure_tests__complete_capturing_patterns() {
    assert_elements(&check_structure("{foo}"), &[CV]);
    for p in [
        "/{foo}",
        "/{f}/",
        "/{foo}/{bar}/{wibble}",
        "/{mobile-number}",
    ] {
        check_structure(p);
    }
}

#[test]
fn path_pattern_parser_tests__structure_tests__complete_capture_with_constraints() {
    assert_elements(&check_structure("{foo:...}"), &[CV]);
    assert_elements(&check_structure("{foo:[0-9]*}"), &[CV]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__capture_segments_start_of_path_patterns() {
    assert_elements(&check_structure("/{*foobar}"), &[CS]);
    assert_elements(&check_structure("/{*foobar}/foo"), &[CS, SEP, LIT]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__capture_segments_end_of_path_patterns() {
    let p = parse("{*foobar}");
    assert_eq!(p.compute_pattern_string(), "/{*foobar}");
    assert_elements(&p, &[CS]);
    assert_elements(&check_structure("/{*foobar}"), &[CS]);
    assert_elements(&check_structure("/foo/{*foobar}"), &[SEP, LIT, CS]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__multiple_separator_patterns() {
    assert_elements(&check_structure("///aaa"), &[SEP, SEP, SEP, LIT]);
    assert_elements(
        &check_structure("///aaa////aaa/b"),
        &[SEP, SEP, SEP, LIT, SEP, SEP, SEP, SEP, LIT, SEP, LIT],
    );
    assert_elements(&check_structure("/////**"), &[SEP, SEP, SEP, SEP, WS]);
}

#[test]
fn path_pattern_parser_tests__structure_tests__regex_path_element_patterns() {
    for p in [
        "/{var:\\\\}",
        "/{var:\\/}",
        "/{var:a{1,2}}",
        "/{var:[^\\/]*}",
        "/{var:\\[*}",
        "/{var:[\\{]*}",
        "/{var:[\\}]*}",
    ] {
        assert_elements(&check_structure(p), &[SEP, CV]);
    }
    assert_elements(&check_structure("*"), &["WildcardPathElement"]);
    for p in ["/*", "/*/", "*/"] {
        check_structure(p);
    }
    assert_elements(&check_structure("/*a*/"), &[SEP, RE, SEP]);
    assert_elements(&check_structure("*/"), &["WildcardPathElement", SEP]);
    assert_elements(
        &check_structure("{symbolicName:[\\p{L}\\.]+}-sources-{version:[\\p{N}\\.]+}.jar"),
        &[RE],
    );
}

fn check_error(p: &str, pos: Option<usize>, msg: PatternMessage, inserts: &[&str]) {
    let e = PathPatternParser::new().parse(p).expect_err(p);
    if let Some(pos) = pos {
        assert_eq!(e.get_position(), pos, "{}", e.to_detailed_string());
    }
    assert_eq!(e.get_message_type(), msg, "{}", e.to_detailed_string());
    if !inserts.is_empty() {
        assert_eq!(e.get_inserts(), inserts);
    }
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__capture_segments_illegal_syntax() {
    use PatternMessage::*;
    check_error(
        "/{*foobar}abc",
        Some(1),
        CaptureAllIsStandaloneConstruct,
        &[],
    );
    check_error(
        "/{*f%obar}",
        Some(4),
        IllegalCharacterInCaptureDescriptor,
        &[],
    );
    check_error(
        "/{f*oobar}",
        Some(3),
        IllegalCharacterInCaptureDescriptor,
        &[],
    );
    check_error(
        "/{*foobar:.*}/abc",
        Some(9),
        IllegalCharacterInCaptureDescriptor,
        &[],
    );
    check_error(
        "/{abc}{*foobar}",
        Some(1),
        CaptureAllIsStandaloneConstruct,
        &[],
    );
    check_error(
        "/{abc}{*foobar}{foo}",
        Some(1),
        CaptureAllIsStandaloneConstruct,
        &[],
    );
    check_error(
        "/{*foo}/foo/{*bar}",
        Some(18),
        CannotHaveManyMultisegmentPathelements,
        &[],
    );
    check_error("{foo:}", Some(5), MissingRegexConstraint, &[]);
    check_error("{foo}_{foo}", Some(0), IllegalDoubleCapture, &["foo"]);
    check_error("/{bar}/{bar}", Some(7), IllegalDoubleCapture, &["bar"]);
    check_error(
        "/{bar}/{bar}_{foo}",
        Some(7),
        IllegalDoubleCapture,
        &["bar"],
    );
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__regexp_segments_illegal_syntax() {
    use PatternMessage::*;
    check_error("/{var:[^/]*}", Some(8), MissingCloseCapture, &[]);
    check_error("/{var:abc", Some(8), MissingCloseCapture, &[]);
    check_error("/{var:a{{1,2}}}", None, RegexPatternSyntaxException, &[]);
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__illegal_capture_patterns() {
    use PatternMessage::*;
    check_error("{abc/", Some(4), MissingCloseCapture, &[]);
    check_error("{abc:}/", Some(5), MissingRegexConstraint, &[]);
    check_error("{", Some(1), MissingCloseCapture, &[]);
    check_error("{abc", Some(4), MissingCloseCapture, &[]);
    check_error("{/}", Some(1), MissingCloseCapture, &[]);
    check_error("/{", Some(2), MissingCloseCapture, &[]);
    check_error("}", Some(0), MissingOpenCapture, &[]);
    check_error("/}", Some(1), MissingOpenCapture, &[]);
    check_error("def}", Some(3), MissingOpenCapture, &[]);
    check_error("/{/}", Some(2), MissingCloseCapture, &[]);
    check_error("/{{/}", Some(2), IllegalNestedCapture, &[]);
    check_error("/{abc{/}", Some(5), IllegalNestedCapture, &[]);
    check_error(
        "/{0abc}/abc",
        Some(2),
        IllegalCharacterAtStartOfCaptureDescriptor,
        &[],
    );
    check_error(
        "/{a?bc}/abc",
        Some(3),
        IllegalCharacterInCaptureDescriptor,
        &[],
    );
    check_error("/{abc}_{abc}", Some(1), IllegalDoubleCapture, &[]);
    check_error("/foobar/{abc}_{abc}", Some(8), IllegalDoubleCapture, &[]);
    check_error(
        "/foobar/{abc:..}_{abc:..}",
        Some(8),
        IllegalDoubleCapture,
        &[],
    );
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__capture_group_in_regexp_not_allowed() {
    let pp = parse("/{abc:foo(bar)}");
    for path in ["/foo", "/foobar"] {
        let e = pp.try_match_and_extract(&pc(path)).unwrap_err();
        assert_eq!(
            e.to_string(),
            "No capture groups allowed in the constraint regex: foo(bar)"
        );
    }
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__bad_patterns() {
    use PatternMessage::*;
    check_error(
        "/{?}/",
        Some(2),
        IllegalCharacterAtStartOfCaptureDescriptor,
        &["?"],
    );
    check_error(
        "/{a?b}/",
        Some(3),
        IllegalCharacterInCaptureDescriptor,
        &["?"],
    );
    check_error(
        "/{%%$}",
        Some(2),
        IllegalCharacterAtStartOfCaptureDescriptor,
        &["%"],
    );
    check_error(
        "/{ }",
        Some(2),
        IllegalCharacterAtStartOfCaptureDescriptor,
        &[" "],
    );
    check_error(
        "/{%:[0-9]*}",
        Some(2),
        IllegalCharacterAtStartOfCaptureDescriptor,
        &["%"],
    );
}

#[test]
fn path_pattern_parser_tests__parsing_error_tests__capture_the_rest_within_pattern_not_supported() {
    let e = PathPatternParser::new()
        .parse("/resources/**/details")
        .unwrap_err();
    assert_eq!(
        e.get_message_type(),
        PatternMessage::InvalidLocationForMultisegmentPathelement
    );
}

#[test]
fn path_pattern_parser_tests__to_string_tests() {
    assert_eq!(
        parse("/{*foobar}").to_chain_string(),
        "CaptureSegments(/{*foobar})"
    );
    assert_eq!(
        parse("{foobar}").to_chain_string(),
        "CaptureVariable({foobar})"
    );
    assert_eq!(parse("abc").to_chain_string(), "Literal(abc)");
    assert_eq!(parse("{a}_*_{b}").to_chain_string(), "Regex({a}_*_{b})");
    assert_eq!(parse("/").to_chain_string(), "Separator(/)");
    assert_eq!(
        parse("?a?b?c").to_chain_string(),
        "SingleCharWildcarded(?a?b?c)"
    );
    assert_eq!(parse("*").to_chain_string(), "Wildcard(*)");
    assert_eq!(parse("/**").to_chain_string(), "WildcardSegments(/**)");
}

#[test]
fn path_pattern_parser_tests__equals_and_hashcode() {
    let mut caseless = PathPatternParser::new();
    caseless.set_case_sensitive(false);
    let p1 = caseless.parse("/abc").unwrap();
    let p2 = caseless.parse("/abc").unwrap();
    let p3 = caseless.parse("/def").unwrap();
    assert_eq!(p1, p2);
    assert_ne!(p1, p3);
    let p4 = PathPatternParser::new().parse("/abc").unwrap();
    assert_ne!(p1, p4);
}

fn compute_score(captures: i32, wildcards: i32) -> i32 {
    captures + wildcards * 100
}

#[test]
fn path_pattern_parser_tests__pattern_property_get_capture_count_tests() {
    let cases = [
        ("{foo}", 1),
        ("foo", 0),
        ("{*foobar}", 1),
        ("/{*foobar}", 1),
        ("/**", 0),
        ("{abc}asdf", 1),
        ("{abc}_*", 1),
        ("{abc}_{def}", 2),
        ("/", 0),
        ("a?b", 0),
        ("*", 0),
        ("/foo/bar", 0),
        ("/{foo}", 1),
        ("/{foo}/{bar}", 2),
        ("/{foo}/{bar}_{goo}_{wibble}/abc/bar", 4),
    ];
    for (p, n) in cases {
        assert_eq!(parse(p).get_captured_variable_count(), n, "{p}");
    }
}

#[test]
fn path_pattern_parser_tests__pattern_property_get_wildcard_count_tests() {
    let cases = [
        ("{foo}", compute_score(1, 0)),
        ("foo", 0),
        ("{*foobar}", 0),
        ("{abc}asdf", compute_score(1, 0)),
        ("{abc}_*", compute_score(1, 1)),
        ("{abc}_{def}", compute_score(2, 0)),
        ("/", 0),
        ("a?b", 0),
        ("*", compute_score(0, 1)),
        ("/foo/bar", 0),
        ("/{foo}", compute_score(1, 0)),
        ("/{foo}/{bar}", compute_score(2, 0)),
        ("/{foo}/{bar}_{goo}_{wibble}/abc/bar", compute_score(4, 0)),
        (
            "/{foo}/*/*_*/{bar}_{goo}_{wibble}/abc/bar",
            compute_score(4, 3),
        ),
    ];
    for (p, n) in cases {
        assert_eq!(parse(p).get_score(), n, "{p}");
    }
}

#[test]
fn path_pattern_parser_tests__normalized_length_when_multiple_separator() {
    assert_eq!(parse("///aaa").get_normalized_length(), 6);
    assert_eq!(parse("///aaa////aaa/b").get_normalized_length(), 15);
    assert_eq!(parse("/////**").get_normalized_length(), 5);
}

#[test]
fn path_pattern_parser_tests__normalized_length_when_variable() {
    let cases = [
        ("{foo}", 1),
        ("foo", 3),
        ("{*foobar}", 1),
        ("/{*foobar}", 1),
        ("**", 1),
        ("/**", 1),
        ("{abc}asdf", 5),
        ("{abc}_*", 3),
        ("{abc}_{def}", 3),
        ("/", 1),
        ("a?b", 3),
        ("*", 1),
        ("/foo/bar", 8),
        ("/{foo}", 2),
        ("/{foo}/{bar}", 4),
        ("/{foo}/{bar}_{goo}_{wibble}/abc/bar", 16),
    ];
    for (p, n) in cases {
        assert_eq!(parse(p).get_normalized_length(), n, "{p}");
    }
}

#[test]
fn path_pattern_parser_tests__separator_tests() {
    let mut parser = PathPatternParser::new();
    parser.set_path_options(PathOptions::create('.', false));
    let raw = "first.second.{last}";
    assert_eq!(parser.parse(raw).unwrap().compute_pattern_string(), raw);
}

#[test]
fn path_pattern_parser_tests__compare_tests() {
    let (p1, p2, p3) = (parse("{a}"), parse("{a}/{b}"), parse("{a}/{b}/{c}"));
    assert_eq!(p1.cmp(&p2), Ordering::Less);
    let mut v = [p2.clone(), p3.clone(), p1.clone()];
    v.sort();
    assert_eq!(v[0], p1);
    let (p1, p2, p3) = (
        parse("/a/b/c"),
        parse("/a/boo/c/doo"),
        parse("/asdjflaksjdfjasdf"),
    );
    assert_eq!(p1.cmp(&p2), Ordering::Greater);
    let mut v = [p2.clone(), p3.clone(), p1.clone()];
    v.sort();
    assert_eq!(v[0], p3);
    let (p1, p2, p3) = (parse("/*"), parse("/*/*"), parse("/*/*/*_*"));
    assert_eq!(p1.cmp(&p2), Ordering::Less);
    let mut v = [p2.clone(), p3.clone(), p1.clone()];
    v.sort();
    assert_eq!(v[0], p1);
    assert_ne!(parse("{*foobar}").cmp(&parse("{*goo}")), Ordering::Equal);
    let (p1, p2) = (parse("/{*foobar}"), parse("/abc/{*ww}"));
    assert_eq!(p1.cmp(&p2), Ordering::Greater);
    assert_eq!(p2.cmp(&p1), Ordering::Less);
    let p3 = parse("/this/that/theother");
    assert!(p1.is_catch_all());
    assert!(p2.is_catch_all());
    assert!(!p3.is_catch_all());
    let mut v = [p2.clone(), p3.clone(), p1.clone()];
    v.sort();
    assert_eq!(v[0], p3);
    assert_eq!(v[1], p2);
}

#[test]
fn path_pattern_parser_tests__no_encoding() {
    assert_eq!(
        parse("/{var:f o}").to_chain_string(),
        "Separator(/) CaptureVariable({var:f o})"
    );
    assert_eq!(
        parse("/{var:f o}_").to_chain_string(),
        "Separator(/) Regex({var:f o}_)"
    );
    assert_eq!(
        parse("{foo:f o}_ _{bar:b\\|o}").to_chain_string(),
        "Regex({foo:f o}_ _{bar:b\\|o})"
    );
}

/// Regression (found by `fuzz/web`): combining a leading-`/**` pattern that has non-ASCII text
/// must cut UTF-16 units like Java's `substring`, not bytes. Java: `"/**/\uFFFD\uFFFDx"` has 7
/// units, `substring(0, 4)` is `"/**/"`, and `concat("/**/", "/etc")` is `"/**/etc"`.
#[test]
fn combine_catch_all_with_non_ascii_pattern_does_not_panic() {
    let p = parse("/**/\u{fffd}\u{fffd}x");
    let other = parse("/etc");
    let combined = p.combine(&other).unwrap();
    assert_eq!(combined.get_pattern_string(), "/**/etc");
}
