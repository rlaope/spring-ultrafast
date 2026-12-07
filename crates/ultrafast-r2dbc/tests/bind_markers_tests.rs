#![allow(non_snake_case)]
//! Ports of `NamedBindMarkersTests`, `IndexedBindMarkersTests`, `AnonymousBindMarkersTests`,
//! `BindingsTests` and `BindMarkersFactoryResolverTests` (Spring v7.0.11).

use ultrafast_r2dbc::binding::Identifier;
use ultrafast_r2dbc::{
    BindMarkersFactory, BindMarkersFactoryResolver, BindTarget, Binding, Bindings, MutableBindings,
    Parameter,
};

#[derive(Default)]
struct Rec {
    index: Vec<(usize, Parameter)>,
    name: Vec<(String, Parameter)>,
}

impl BindTarget for Rec {
    fn bind_index(&mut self, i: usize, v: Parameter) {
        self.index.push((i, v));
    }
    fn bind_name(&mut self, n: &str, v: Parameter) {
        self.name.push((n.to_string(), v));
    }
}

fn alpha(s: &str) -> String {
    s.chars().filter(|c| c.is_alphabetic()).collect()
}

// ---- NamedBindMarkersTests

#[test]
fn named_bind_markers_tests__should_create_new_bind_markers() {
    let f = BindMarkersFactory::named("@", "p", 32);
    let mut m = f.create();
    assert_eq!(m.next().placeholder(), "@p0");
    assert_eq!(m.next().placeholder(), "@p1");
    let mut m2 = f.create();
    assert_eq!(m2.next().placeholder(), "@p0");
}

#[test]
fn named_bind_markers_tests__next_should_consider_name_hint() {
    let mut m = BindMarkersFactory::named("@", "x", 32).create();
    assert_eq!(m.next_hint("foo1bar").placeholder(), "@x0foo1bar");
    assert_eq!(m.next().placeholder(), "@x1");
}

#[test]
fn named_bind_markers_tests__next_should_consider_filtered_name_hint() {
    let mut m = BindMarkersFactory::named_with_filter("@", "p", 32, alpha).create();
    assert_eq!(m.next_hint("foo1.bar?").placeholder(), "@p0foobar");
}

#[test]
fn named_bind_markers_tests__next_should_consider_name_limit() {
    let mut m = BindMarkersFactory::named("@", "p", 10).create();
    assert_eq!(m.next_hint("123456789").placeholder(), "@p012345678");
}

#[test]
fn named_bind_markers_tests__bind_value_should_bind_by_name() {
    let mut m = BindMarkersFactory::named("@", "p", 32).create();
    let mut t = Rec::default();
    m.next().bind_value(&mut t, "foo");
    assert_eq!(t.name, vec![("p0".to_string(), Parameter::of("foo"))]);
    assert!(t.index.is_empty());
}

#[test]
fn named_bind_markers_tests__bind_null_should_bind_by_name() {
    let mut m = BindMarkersFactory::named("@", "p", 32).create();
    let mut t = Rec::default();
    m.next();
    m.next().bind_null::<i32>(&mut t);
    assert_eq!(t.name, vec![("p1".to_string(), Parameter::null::<i32>())]);
}

#[test]
fn named_bind_markers_tests__named_markers_are_identified_by_name() {
    let mut m = BindMarkersFactory::named("@", "p", 32).create();
    assert_eq!(*m.next().identifier(), Identifier::Name("p0".into()));
}

// ---- IndexedBindMarkersTests

#[test]
fn indexed_bind_markers_tests__should_create_new_bind_markers() {
    let f = BindMarkersFactory::indexed("$", 0);
    let mut m = f.create();
    assert_eq!(m.next().placeholder(), "$0");
    assert_eq!(m.next().placeholder(), "$1");
    assert_eq!(f.create().next().placeholder(), "$0");
}

#[test]
fn indexed_bind_markers_tests__should_create_new_bind_markers_with_offset() {
    let mut m = BindMarkersFactory::indexed("$", 1).create();
    assert_eq!(m.next().placeholder(), "$1");
    assert_eq!(m.next().placeholder(), "$2");
}

#[test]
fn indexed_bind_markers_tests__next_should_increment_bind_marker() {
    for prefix in ["$", "?"] {
        let mut m = BindMarkersFactory::indexed(prefix, 0).create();
        assert_eq!(m.next().placeholder(), format!("{prefix}0"));
        assert_eq!(m.next().placeholder(), format!("{prefix}1"));
    }
}

#[test]
fn indexed_bind_markers_tests__bind_value_should_bind_by_index() {
    let mut m = BindMarkersFactory::indexed("$", 1).create();
    let mut t = Rec::default();
    m.next().bind_value(&mut t, "foo");
    m.next().bind_value(&mut t, "bar");
    assert_eq!(
        t.index,
        vec![(0, Parameter::of("foo")), (1, Parameter::of("bar"))]
    );
}

#[test]
fn indexed_bind_markers_tests__bind_null_should_bind_by_index() {
    let mut m = BindMarkersFactory::indexed("$", 1).create();
    let mut t = Rec::default();
    m.next();
    m.next().bind_null::<i32>(&mut t);
    assert_eq!(t.index, vec![(1, Parameter::null::<i32>())]);
}

// ---- AnonymousBindMarkersTests

#[test]
fn anonymous_bind_markers_tests__should_create_new_bind_markers() {
    let f = BindMarkersFactory::anonymous("?");
    let mut m = f.create();
    assert_eq!(m.next().placeholder(), "?");
    assert_eq!(m.next().placeholder(), "?");
    assert!(!f.identifiable_placeholders());
    assert!(BindMarkersFactory::indexed("$", 1).identifiable_placeholders());
}

#[test]
fn anonymous_bind_markers_tests__should_bind_by_index() {
    let mut m = BindMarkersFactory::anonymous("?").create();
    let mut t = Rec::default();
    m.next().bind_value(&mut t, "foo");
    m.next().bind_value(&mut t, "bar");
    assert_eq!(
        t.index,
        vec![(0, Parameter::of("foo")), (1, Parameter::of("bar"))]
    );
}

#[test]
#[should_panic(expected = "Placeholder must not be empty")]
fn anonymous_bind_markers_tests__rejects_empty_placeholder() {
    BindMarkersFactory::anonymous("");
}

// ---- BindingsTests

fn markers() -> ultrafast_r2dbc::BindMarkers {
    BindMarkersFactory::indexed("$", 1).create()
}

#[test]
fn bindings_tests__should_create_empty_bindings() {
    assert!(Bindings::empty().is_empty());
    assert_eq!(MutableBindings::new(markers()).len(), 0);
}

#[test]
fn bindings_tests__should_create_bindings_with_values() {
    let mut b = MutableBindings::new(markers());
    b.bind_next("foo");
    b.bind_null_next::<String>();
    let all: Vec<&Binding> = b.bindings().iter().collect();
    assert_eq!(all.len(), 2);
    assert!(all[0].has_value());
    assert_eq!(all[0].bind_marker().placeholder(), "$1");
    assert_eq!(all[0].value().unwrap(), &"foo".into());
    assert!(all[1].is_null());
    assert_eq!(all[1].bind_marker().placeholder(), "$2");
    assert_eq!(
        all[1].value_type().unwrap(),
        std::any::type_name::<String>()
    );
}

#[test]
fn bindings_tests__should_apply_bindings() {
    let mut b = MutableBindings::new(markers());
    b.bind_next("foo");
    b.bind_null_next::<String>();
    let mut t = Rec::default();
    b.apply(&mut t);
    assert_eq!(
        t.index,
        vec![(0, Parameter::of("foo")), (1, Parameter::null::<String>())]
    );
}

#[test]
fn bindings_tests__should_merge_bindings() {
    let mut m = markers();
    let (m0, m1, m2) = (m.next(), m.next(), m.next());
    let mut left = MutableBindings::new(markers());
    left.bind(m0.clone(), "left").bind(m1, "left");
    let mut right = MutableBindings::new(markers());
    right.bind(m0, "override").bind(m2, "right");
    let merged = Bindings::merge(left.bindings(), right.bindings());
    assert_eq!(merged.len(), 3);
    let mut t = Rec::default();
    merged.apply(&mut t);
    t.index.sort_by_key(|(i, _)| *i);
    assert_eq!(t.index[0], (0, Parameter::of("override")));
    assert_eq!(t.index[1], (1, Parameter::of("left")));
    assert_eq!(t.index[2], (2, Parameter::of("right")));
}

#[test]
fn bindings_tests__and_concatenates() {
    let mut a = MutableBindings::new(markers());
    a.bind_next("a");
    let mut b = MutableBindings::new(BindMarkersFactory::indexed("$", 5).create());
    b.bind_next("b");
    assert_eq!(a.bindings().and(b.bindings()).len(), 2);
}

#[test]
fn bindings_tests__empty_bindings_apply_nothing() {
    let mut t = Rec::default();
    Bindings::empty().apply(&mut t);
    assert!(t.index.is_empty() && t.name.is_empty());
}

#[test]
fn bindings_tests__binding_exposes_its_marker_identifier() {
    let mut b = MutableBindings::new(markers());
    b.bind_next("x");
    let first = b.bindings().iter().next().unwrap();
    assert_eq!(*first.bind_marker().identifier(), Identifier::Index(0));
}

// ---- BindMarkersFactoryResolverTests

fn resolved(name: &str) -> BindMarkersFactory {
    BindMarkersFactoryResolver::resolve_by_name(name).expect(name)
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_h2() {
    assert_eq!(resolved("H2").create().next().placeholder(), "$1");
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_maria_db() {
    assert_eq!(resolved("MariaDB").create().next().placeholder(), "?");
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_microsoft_sql_server()
 {
    let mut m = resolved("Microsoft SQL Server").create();
    assert_eq!(m.next_hint("foo").placeholder(), "@P0_foo");
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_my_sql() {
    assert_eq!(resolved("MySQL").create().next().placeholder(), "?");
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_oracle() {
    let mut m = resolved("Oracle").create();
    assert_eq!(m.next_hint("foo").placeholder(), ":P0_foo");
}

#[test]
fn bind_markers_factory_resolver_tests__should_return_bind_markers_factory_for_postgre_sql() {
    assert_eq!(resolved("PostgreSQL").create().next().placeholder(), "$1");
    assert_eq!(resolved("postgresql").create().next().placeholder(), "$1");
}

#[test]
fn bind_markers_factory_resolver_tests__unknown_driver_has_no_factory() {
    assert!(BindMarkersFactoryResolver::resolve_by_name("NoSuchDb").is_none());
}
