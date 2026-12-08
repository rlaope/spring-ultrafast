//! Port of Spring's `org.springframework.web.util.UriUtilsTests`. ultrafast exposes the
//! encoders as `uri::encode_uri_component(source, UriComponentType)` (UTF-8 only),
//! `uri::encode_strict` (`UriUtils.encode`) and `util::uri_decode` (`UriUtils.decode`).
#![allow(non_snake_case)]

use ultrafast_web::uri::{UriComponentType as T, encode_strict, encode_uri_component as enc};
use ultrafast_web::util::uri_decode;

#[test]
fn uri_utils_tests__encode_scheme() {
    assert_eq!(enc("foobar+-.", T::Scheme), "foobar+-.");
    assert_eq!(enc("foo bar", T::Scheme), "foo%20bar");
}

#[test]
fn uri_utils_tests__encode_user_info() {
    assert_eq!(enc("foobar:", T::UserInfo), "foobar:");
    assert_eq!(enc("foo bar", T::UserInfo), "foo%20bar");
}

#[test]
fn uri_utils_tests__encode_host() {
    assert_eq!(enc("foobar", T::HostIpv4), "foobar");
    assert_eq!(enc("foo bar", T::HostIpv4), "foo%20bar");
}

#[test]
fn uri_utils_tests__encode_port() {
    assert_eq!(enc("80", T::Port), "80");
}

#[test]
fn uri_utils_tests__encode_path() {
    assert_eq!(enc("/foo/bar", T::Path), "/foo/bar");
    assert_eq!(enc("/foo bar", T::Path), "/foo%20bar");
    assert_eq!(enc("/Z\u{00fc}rich", T::Path), "/Z%C3%BCrich");
}

#[test]
fn uri_utils_tests__encode_path_segment() {
    assert_eq!(enc("foobar", T::PathSegment), "foobar");
    assert_eq!(enc("/foo/bar", T::PathSegment), "%2Ffoo%2Fbar");
}

#[test]
fn uri_utils_tests__encode_query_param() {
    assert_eq!(enc("foobar", T::QueryParam), "foobar");
    assert_eq!(enc("foo bar", T::QueryParam), "foo%20bar");
    assert_eq!(enc("foo&bar", T::QueryParam), "foo%26bar");
}

#[test]
fn uri_utils_tests__encode_fragment() {
    assert_eq!(enc("foobar", T::Fragment), "foobar");
    assert_eq!(enc("foo bar", T::Fragment), "foo%20bar");
    assert_eq!(enc("foobar/", T::Fragment), "foobar/");
}

#[test]
fn uri_utils_tests__encode() {
    assert_eq!(encode_strict("foo"), "foo");
    assert_eq!(
        encode_strict("https://example.com/foo bar"),
        "https%3A%2F%2Fexample.com%2Ffoo%20bar"
    );
}

#[test]
fn uri_utils_tests__decode() {
    let cases = [
        ("", ""),
        ("foobar", "foobar"),
        ("foo%20bar", "foo bar"),
        ("foo%2bbar", "foo+bar"),
        ("T%C5%8Dky%C5%8D", "T\u{014d}ky\u{014d}"),
        ("/Z%C3%BCrich", "/Z\u{00fc}rich"),
        ("T\u{014d}ky\u{014d}", "T\u{014d}ky\u{014d}"),
        ("%20\u{2019}", " \u{2019}"),
        (
            "\u{015b}p\u{0159}\u{00ec}\u{0144}\u{0121}",
            "\u{015b}p\u{0159}\u{00ec}\u{0144}\u{0121}",
        ),
        (
            "%20\u{015b}p\u{0159}\u{00ec}\u{0144}\u{0121}",
            " \u{015b}p\u{0159}\u{00ec}\u{0144}\u{0121}",
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(uri_decode(input).unwrap(), expected, "input {input:?}");
    }
}

#[test]
fn uri_utils_tests__decode_invalid_sequence() {
    for input in ["foo%2", "foo%", "%", "%zz"] {
        assert!(uri_decode(input).is_err(), "input {input:?}");
    }
}
