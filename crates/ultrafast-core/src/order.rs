//! Ordering of beans and callbacks.

use std::cmp::Ordering;

/// Spring: `org.springframework.core.Ordered`. Lower values have higher priority.
pub trait Ordered {
    /// Spring: `Ordered#getOrder`.
    fn get_order(&self) -> i32;
}

/// Marker for objects that are always sorted before plain [`Ordered`] objects.
///
/// Spring: `org.springframework.core.PriorityOrdered`.
pub trait PriorityOrdered: Ordered {}

/// Spring: `Ordered.HIGHEST_PRECEDENCE`.
pub const HIGHEST_PRECEDENCE: i32 = i32::MIN;
/// Spring: `Ordered.LOWEST_PRECEDENCE`.
pub const LOWEST_PRECEDENCE: i32 = i32::MAX;

/// The order information of one object, as seen by [`OrderComparator`].
///
/// `Order::NONE` stands for an object without order information (Spring: a non-`Ordered`
/// object or `null`), which sorts last with [`LOWEST_PRECEDENCE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Order {
    value: Option<i32>,
    priority: bool,
}

impl Order {
    /// No order information.
    pub const NONE: Order = Order {
        value: None,
        priority: false,
    };

    /// Plain `Ordered` / `@Order(n)` value.
    pub const fn ordered(value: i32) -> Self {
        Order {
            value: Some(value),
            priority: false,
        }
    }

    /// `PriorityOrdered` value.
    pub const fn priority(value: i32) -> Self {
        Order {
            value: Some(value),
            priority: true,
        }
    }

    /// Order of an [`Ordered`] object.
    pub fn of(o: &dyn Ordered) -> Self {
        Order::ordered(o.get_order())
    }

    /// Order of a [`PriorityOrdered`] object.
    pub fn of_priority(o: &dyn PriorityOrdered) -> Self {
        Order::priority(o.get_order())
    }

    /// The explicit value, if any.
    pub fn value(&self) -> Option<i32> {
        self.value
    }

    /// Effective value (`LOWEST_PRECEDENCE` when absent).
    pub fn effective(&self) -> i32 {
        self.value.unwrap_or(LOWEST_PRECEDENCE)
    }

    /// Whether this is a `PriorityOrdered` value.
    pub fn is_priority(&self) -> bool {
        self.priority
    }
}

/// Spring: `org.springframework.core.OrderComparator`.
///
/// `PriorityOrdered` objects always come first, then ascending order value; objects without an
/// order sort last and compare equal to each other (stable sorts keep registration order).
#[derive(Clone, Copy, Debug, Default)]
pub struct OrderComparator;

impl OrderComparator {
    /// Shared instance. Spring: `OrderComparator.INSTANCE`.
    pub const INSTANCE: OrderComparator = OrderComparator;

    /// Compares two order descriptors.
    pub fn compare(&self, a: Order, b: Order) -> Ordering {
        match (a.priority, b.priority) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        a.effective().cmp(&b.effective())
    }

    /// Compares two objects with an order lookup; `None` objects count as unordered.
    pub fn compare_with<T: ?Sized>(
        &self,
        a: Option<&T>,
        b: Option<&T>,
        order_of: impl Fn(&T) -> Order,
    ) -> Ordering {
        let oa = a.map(&order_of).unwrap_or(Order::NONE);
        let ob = b.map(&order_of).unwrap_or(Order::NONE);
        self.compare(oa, ob)
    }

    /// Spring: `OrderComparator#withSourceProvider`. The provider may return replacement order
    /// sources for an object; the first source with an explicit order wins, otherwise the
    /// object's own order is used.
    pub fn with_source_provider<T, P, F>(
        &self,
        provider: P,
        order_of: F,
    ) -> impl Fn(&T, &T) -> Ordering
    where
        P: Fn(&T) -> Option<Vec<Order>>,
        F: Fn(&T) -> Order,
    {
        let this = *self;
        move |a: &T, b: &T| {
            let resolve = |x: &T| {
                if let Some(sources) = provider(x) {
                    if let Some(found) = sources.into_iter().find(|o| o.value.is_some()) {
                        return found;
                    }
                }
                order_of(x)
            };
            this.compare(resolve(a), resolve(b))
        }
    }

    /// Stable sort by order. Spring: `OrderComparator.sort(List)`.
    pub fn sort<T>(&self, items: &mut [T], order_of: impl Fn(&T) -> Order) {
        items.sort_by(|a, b| self.compare(order_of(a), order_of(b)));
    }
}
