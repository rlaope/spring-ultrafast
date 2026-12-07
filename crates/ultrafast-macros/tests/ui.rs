//! Compile-fail tests for the compile-time bean graph check (`#[application]`).
//!
//! The expected `.stderr` files live next to the sources. Regenerate them with
//! `TRYBUILD=overwrite cargo test -p ultrafast-macros --test ui` after an intended change.

#[rustversion::since(1.88)]
#[test]
fn ui() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/missing_bean.rs");
    t.compile_fail("tests/ui/ambiguous_bean.rs");
    t.compile_fail("tests/ui/cycle.rs");
    t.compile_fail("tests/ui/misplaced_bean.rs");
    t.compile_fail("tests/ui/misplaced_value.rs");
    t.compile_fail("tests/ui/bad_event_listener.rs");
    t.pass("tests/ui/ok_graph.rs");
    t.pass("tests/ui/ok_profiles.rs");
}
