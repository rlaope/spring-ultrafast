//! Ported from `org.springframework.util.ClassUtilsTests` (short type names, which
//! ultrafast-core derives through `TypeKey::short_name`).
#![allow(non_snake_case)]

use ultrafast_core::TypeKey;

struct ClassUtilsTests;

#[test]
fn class_utils_tests__get_short_name() {
    let class_name = TypeKey::of::<ClassUtilsTests>().short_name();
    assert_eq!(class_name, "ClassUtilsTests", "Class name did not match");
}
