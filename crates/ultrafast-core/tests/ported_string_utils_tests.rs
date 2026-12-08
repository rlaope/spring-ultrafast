//! Ported from `org.springframework.util.StringUtilsTests` (the path helpers ultrafast-core
//! exposes in `ultrafast_core::io`).
#![allow(non_snake_case)]

use ultrafast_core::io::apply_relative_path;

#[test]
fn string_utils_tests__apply_relative_path() {
    // Basic combination
    assert_eq!(
        apply_relative_path("mypath/myfile", "otherfile"),
        "mypath/otherfile"
    );
    // Relative path starts with slash
    assert_eq!(
        apply_relative_path("mypath/myfile", "/otherfile"),
        "mypath/otherfile"
    );
    // Includes root path
    assert_eq!(
        apply_relative_path("/mypath/myfile", "otherfile"),
        "/mypath/otherfile"
    );
    assert_eq!(
        apply_relative_path("/mypath/myfile", "/otherfile"),
        "/mypath/otherfile"
    );
    // When base path has no slash
    assert_eq!(apply_relative_path("myfile", "otherfile"), "otherfile");
    // Keep parent directory token as-is
    assert_eq!(
        apply_relative_path("mypath/myfile", "../otherfile"),
        "mypath/../otherfile"
    );
    // Base path ends with slash
    assert_eq!(
        apply_relative_path("mypath/", "otherfile"),
        "mypath/otherfile"
    );
    // Empty relative path
    assert_eq!(apply_relative_path("mypath/myfile", ""), "mypath/");
}
