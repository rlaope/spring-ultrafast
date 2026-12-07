//! Ported from `org.springframework.core.OrderComparatorTests`.
#![allow(non_snake_case)]

use std::cmp::Ordering;

use ultrafast_core::{Order, OrderComparator};

fn stub_ordered(n: i32) -> Option<Order> {
    Some(Order::ordered(n))
}

fn stub_priority(n: i32) -> Option<Order> {
    Some(Order::priority(n))
}

fn cmp(a: Option<Order>, b: Option<Order>) -> Ordering {
    OrderComparator::INSTANCE.compare_with(a.as_ref(), b.as_ref(), |o| *o)
}

#[test]
fn order_comparator_tests__compare_ordered_instances_before() {
    assert_eq!(cmp(stub_ordered(100), stub_ordered(2000)), Ordering::Less);
}

#[test]
fn order_comparator_tests__compare_ordered_instances_same() {
    assert_eq!(cmp(stub_ordered(100), stub_ordered(100)), Ordering::Equal);
}

#[test]
fn order_comparator_tests__compare_ordered_instances_after() {
    assert_eq!(
        cmp(stub_ordered(982300), stub_ordered(100)),
        Ordering::Greater
    );
}

#[test]
fn order_comparator_tests__compare_ordered_instances_null_first() {
    assert_eq!(cmp(None, stub_ordered(100)), Ordering::Greater);
}

#[test]
fn order_comparator_tests__compare_ordered_instances_null_last() {
    assert_eq!(cmp(stub_ordered(100), None), Ordering::Less);
}

#[test]
fn order_comparator_tests__compare_ordered_instances_double_null() {
    assert_eq!(cmp(None, None), Ordering::Equal);
}

#[test]
fn order_comparator_tests__compare_two_non_ordered_instances_ends_up_as_same() {
    assert_eq!(cmp(Some(Order::NONE), Some(Order::NONE)), Ordering::Equal);
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instances_before() {
    assert_eq!(cmp(stub_priority(100), stub_priority(2000)), Ordering::Less);
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instances_same() {
    assert_eq!(cmp(stub_priority(100), stub_priority(100)), Ordering::Equal);
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instances_after() {
    assert_eq!(
        cmp(stub_priority(982300), stub_priority(100)),
        Ordering::Greater
    );
}

fn assert_priority_ordered_always_wins(priority: Option<Order>, standard: Option<Order>) {
    assert_eq!(cmp(priority, standard), Ordering::Less);
    assert_eq!(cmp(standard, priority), Ordering::Greater);
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instance_to_standard_ordered_instance_with_higher_priority()
 {
    assert_priority_ordered_always_wins(stub_priority(200), stub_ordered(100));
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instance_to_standard_ordered_instance_with_same_priority()
 {
    assert_priority_ordered_always_wins(stub_priority(100), stub_ordered(100));
}

#[test]
fn order_comparator_tests__compare_priority_ordered_instance_to_standard_ordered_instance_with_lower_priority()
 {
    assert_priority_ordered_always_wins(stub_priority(100), stub_ordered(200));
}

/// Test objects: either a long value (the provider's target) or an order descriptor.
#[derive(Clone, Copy, PartialEq)]
enum Obj {
    Long(i64),
    Ordered(Order),
}

fn own_order(o: &Obj) -> Order {
    match o {
        Obj::Ordered(o) => *o,
        Obj::Long(_) => Order::NONE,
    }
}

fn provider(target: Obj, sources: Vec<Order>) -> impl Fn(&Obj) -> Option<Vec<Order>> {
    move |o| (*o == target).then(|| sources.clone())
}

#[test]
fn order_comparator_tests__compare_with_simple_source_provider() {
    let c = OrderComparator::INSTANCE
        .with_source_provider(provider(Obj::Long(5), vec![Order::ordered(25)]), own_order);
    assert_eq!(
        c(&Obj::Ordered(Order::ordered(10)), &Obj::Long(5)),
        Ordering::Less
    );
}

#[test]
fn order_comparator_tests__compare_with_source_provider_array() {
    let c = OrderComparator::INSTANCE.with_source_provider(
        provider(Obj::Long(5), vec![Order::ordered(10), Order::ordered(-25)]),
        own_order,
    );
    assert_eq!(c(&Obj::Long(5), &Obj::Ordered(Order::NONE)), Ordering::Less);
}

#[test]
fn order_comparator_tests__compare_with_source_provider_array_no_match() {
    let c = OrderComparator::INSTANCE.with_source_provider(
        provider(Obj::Long(5), vec![Order::NONE, Order::NONE]),
        own_order,
    );
    assert_eq!(
        c(&Obj::Ordered(Order::NONE), &Obj::Long(5)),
        Ordering::Equal
    );
}

#[test]
fn order_comparator_tests__compare_with_source_provider_empty() {
    let c = OrderComparator::INSTANCE
        .with_source_provider(provider(Obj::Long(50), vec![Order::NONE]), own_order);
    assert_eq!(
        c(&Obj::Ordered(Order::NONE), &Obj::Long(5)),
        Ordering::Equal
    );
}
