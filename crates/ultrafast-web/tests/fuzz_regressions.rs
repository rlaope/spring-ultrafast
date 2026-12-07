//! Inputs found by `fuzz/web` that once panicked. Each must now return normally.

use ultrafast_web::{PathContainer, PathPatternParser};

/// Fuzz crash 591c0a76: `/***/***` matched as a start-of-path against a 3-element path. The
/// trailing regex segment also matches the empty text past the last element, so the remaining
/// index came out as 4 and `subPath(0, 4)` sliced out of range (Java's `subList` would throw).
#[test]
fn match_start_of_path_with_double_wildcard_segments_does_not_panic() {
    let pattern = PathPatternParser::new().parse("/***/***").unwrap();
    let path = PathContainer::parse_path(
        "/as\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}sss\u{FFFD}\u{FFFD}\u{FFFD}/",
    );
    assert_eq!(path.elements().len(), 3);
    assert!(pattern.match_start_of_path(&path).is_some());
    assert_eq!(path.sub_path_range(0, 4).value(), path.value());
    assert_eq!(path.sub_path(4).value(), "");
    let _ = pattern.matches(&path);
    let _ = pattern.extract_path_within_pattern(&path);
}
