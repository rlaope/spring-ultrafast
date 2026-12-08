//! Ported from `org.springframework.core.annotation.OrderSourceProviderTests` and
//! `AnnotationAwareOrderComparatorTests`.
//!
//! `@Order(n)` / `Ordered` / `@Priority(n)` become [`Order`] values returned by a lookup
//! function (there is no runtime annotation introspection); Spring's identity assertions
//! (`isSameAs`) compare item ids.
#![allow(non_snake_case)]

use ultrafast_core::{Order, OrderComparator, Ordered};

#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// `@Order(1) class A`
    A(u32),
    /// `@Order(2) class B`
    B(u32),
    /// `class C implements Ordered`
    C(u32, i32),
}

impl Item {
    fn id(&self) -> u32 {
        match self {
            Item::A(id) | Item::B(id) | Item::C(id, _) => *id,
        }
    }
}

struct COrdered(i32);

impl Ordered for COrdered {
    fn get_order(&self) -> i32 {
        self.0
    }
}

fn order_of(i: &Item) -> Order {
    match i {
        Item::A(_) => Order::ordered(1),
        Item::B(_) => Order::ordered(2),
        Item::C(_, o) => Order::of(&COrdered(*o)),
    }
}

fn ids(items: &[Item]) -> Vec<u32> {
    items.iter().map(Item::id).collect()
}

fn sort_with(items: &mut [Item], provider: impl Fn(&Item) -> Option<Vec<Order>>) {
    let cmp = OrderComparator::INSTANCE.with_source_provider(provider, order_of);
    items.sort_by(cmp);
}

// ------------------------------------------------------------ OrderSourceProviderTests

#[test]
fn order_source_provider_tests__plain_comparator() {
    let c = Item::C(1, 5);
    let c2 = Item::C(2, -5);
    let mut items = vec![c.clone(), c2.clone()];
    OrderComparator::INSTANCE.sort(&mut items, order_of);
    assert_eq!(ids(&items), vec![c2.id(), c.id()]);
}

#[test]
fn order_source_provider_tests__list_no_factory_method() {
    let (a, c, b) = (Item::A(1), Item::C(2, -50), Item::B(3));
    let mut items = vec![a.clone(), c.clone(), b.clone()];
    sort_with(&mut items, |_| None);
    assert_eq!(ids(&items), vec![c.id(), a.id(), b.id()]);
}

#[test]
fn order_source_provider_tests__list_factory_method() {
    let (a, c, b) = (Item::A(1), Item::C(2, 3), Item::B(3));
    let mut items = vec![a.clone(), c.clone(), b.clone()];
    sort_with(&mut items, |o| match o.id() {
        1 => Some(vec![Order::ordered(4)]),
        3 => Some(vec![Order::ordered(2)]),
        _ => None,
    });
    assert_eq!(ids(&items), vec![b.id(), c.id(), a.id()]);
}

#[test]
fn order_source_provider_tests__list_factory_method_overrides_static_order() {
    let (a, c, c2) = (Item::A(1), Item::C(2, 5), Item::C(3, -5));
    let mut items = vec![a.clone(), c.clone(), c2.clone()];
    sort_with(&mut items, |o| match o.id() {
        1 => Some(vec![Order::ordered(4)]),
        3 => Some(vec![Order::ordered(2)]),
        _ => None,
    });
    assert_eq!(ids(&items), vec![c2.id(), a.id(), c.id()]);
}

#[test]
fn order_source_provider_tests__array_no_factory_method() {
    let (a, c, b) = (Item::A(1), Item::C(2, -50), Item::B(3));
    let mut items = [a.clone(), c.clone(), b.clone()];
    sort_with(&mut items, |_| None);
    assert_eq!(ids(&items), vec![c.id(), a.id(), b.id()]);
}

#[test]
fn order_source_provider_tests__array_factory_method() {
    let (a, c, b) = (Item::A(1), Item::C(2, 3), Item::B(3));
    let mut items = [a.clone(), c.clone(), b.clone()];
    sort_with(&mut items, |o| match o.id() {
        1 => Some(vec![Order::ordered(4)]),
        3 => Some(vec![Order::ordered(2)]),
        _ => None,
    });
    assert_eq!(ids(&items), vec![b.id(), c.id(), a.id()]);
}

#[test]
fn order_source_provider_tests__array_factory_method_overrides_static_order() {
    let (a, c, c2) = (Item::A(1), Item::C(2, 5), Item::C(3, -5));
    let mut items = [a.clone(), c.clone(), c2.clone()];
    sort_with(&mut items, |o| match o.id() {
        1 => Some(vec![Order::ordered(4)]),
        3 => Some(vec![Order::ordered(2)]),
        _ => None,
    });
    assert_eq!(ids(&items), vec![c2.id(), a.id(), c.id()]);
}

// ------------------------------------------------------- AnnotationAwareOrderComparatorTests

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ann {
    /// `@Order(1)`
    A,
    /// `@Order(2)`
    B,
    /// `class C extends A` (inherits `@Order(1)`)
    C,
    /// `@Priority(1)`
    A2,
    /// `@Priority(2)`
    B2,
}

fn ann_order(a: &Ann) -> Order {
    match a {
        Ann::A | Ann::C => Order::ordered(1),
        Ann::B => Order::ordered(2),
        // `@Priority` values are plain order values in AnnotationAwareOrderComparator.
        Ann::A2 => Order::ordered(1),
        Ann::B2 => Order::ordered(2),
    }
}

#[test]
fn annotation_aware_order_comparator_tests__sort_instances() {
    let mut list = vec![Ann::B, Ann::A];
    OrderComparator::INSTANCE.sort(&mut list, ann_order);
    assert_eq!(list, vec![Ann::A, Ann::B]);
}

#[test]
fn annotation_aware_order_comparator_tests__sort_instances_with_priority() {
    let mut list = vec![Ann::B2, Ann::A2];
    OrderComparator::INSTANCE.sort(&mut list, ann_order);
    assert_eq!(list, vec![Ann::A2, Ann::B2]);
}

#[test]
fn annotation_aware_order_comparator_tests__sort_instances_with_order_and_priority() {
    let mut list = vec![Ann::B, Ann::A2];
    OrderComparator::INSTANCE.sort(&mut list, ann_order);
    assert_eq!(list, vec![Ann::A2, Ann::B]);
}

#[test]
fn annotation_aware_order_comparator_tests__sort_instances_with_subclass() {
    let mut list = vec![Ann::B, Ann::C];
    OrderComparator::INSTANCE.sort(&mut list, ann_order);
    assert_eq!(list, vec![Ann::C, Ann::B]);
}

#[test]
fn annotation_aware_order_comparator_tests__sort_with_nulls() {
    let mut list: Vec<Option<Ann>> = vec![None, Some(Ann::B), None, Some(Ann::A)];
    list.sort_by(|a, b| OrderComparator::INSTANCE.compare_with(a.as_ref(), b.as_ref(), ann_order));
    assert_eq!(list, vec![Some(Ann::A), Some(Ann::B), None, None]);
}
