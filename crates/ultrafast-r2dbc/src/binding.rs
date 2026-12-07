//! Spring: `org.springframework.r2dbc.core.binding` (`BindMarker(s)`, `BindMarkersFactory`,
//! `BindMarkersFactoryResolver`, `Bindings`, `MutableBindings`, `BindTarget`).

use ultrafast_jdbc::SqlValue;
use ultrafast_tx::DataAccessError;

use crate::parameter::Parameter;
use crate::spi::ConnectionFactory;

/// Spring: `BindTarget`. Null values arrive as a null [`Parameter`].
pub trait BindTarget {
    /// Binds by 0-based index.
    fn bind_index(&mut self, index: usize, value: Parameter);
    /// Binds by name.
    fn bind_name(&mut self, name: &str, value: Parameter);
}

/// How a marker is bound: by index or by name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Identifier {
    /// 0-based index.
    Index(usize),
    /// Name.
    Name(String),
}

/// Spring: `BindMarker`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BindMarker {
    placeholder: String,
    identifier: Identifier,
}

impl BindMarker {
    /// The placeholder in the SQL text (`$1`, `?`, `@P0`).
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// The identifier used to bind.
    pub fn identifier(&self) -> &Identifier {
        &self.identifier
    }

    /// Spring: `bind(target, value)`.
    pub fn bind(&self, target: &mut dyn BindTarget, value: Parameter) {
        match &self.identifier {
            Identifier::Index(i) => target.bind_index(*i, value),
            Identifier::Name(n) => target.bind_name(n, value),
        }
    }

    /// Spring: `bind(target, value)` with a plain value.
    pub fn bind_value(&self, target: &mut dyn BindTarget, value: impl Into<SqlValue>) {
        self.bind(target, Parameter::of(value));
    }

    /// Spring: `bindNull(target, Class)`.
    pub fn bind_null<T: ?Sized>(&self, target: &mut dyn BindTarget) {
        self.bind(target, Parameter::null::<T>());
    }
}

/// Spring: `BindMarkersFactory`.
#[derive(Clone, Debug)]
pub enum BindMarkersFactory {
    /// `prefix` + (`begin_with` + n), bound by index.
    Indexed {
        /// Placeholder prefix.
        prefix: String,
        /// First number.
        begin_with: usize,
    },
    /// A fixed placeholder, bound by index.
    Anonymous {
        /// The placeholder.
        placeholder: String,
    },
    /// `prefix` + name, bound by name.
    Named {
        /// Placeholder prefix.
        prefix: String,
        /// Name prefix.
        name_prefix: String,
        /// Maximum name length.
        max_length: usize,
        /// Filter applied to name hints.
        hint_filter: fn(&str) -> String,
    },
}

fn identity(s: &str) -> String {
    s.to_string()
}

impl BindMarkersFactory {
    /// Spring: `indexed(prefix, beginWith)`.
    pub fn indexed(prefix: &str, begin_with: usize) -> Self {
        BindMarkersFactory::Indexed {
            prefix: prefix.to_string(),
            begin_with,
        }
    }

    /// Spring: `anonymous(placeholder)`; panics on an empty placeholder
    /// (`Assert.hasText`).
    pub fn anonymous(placeholder: &str) -> Self {
        assert!(
            !placeholder.trim().is_empty(),
            "Placeholder must not be empty"
        );
        BindMarkersFactory::Anonymous {
            placeholder: placeholder.to_string(),
        }
    }

    /// Spring: `named(prefix, namePrefix, maxLength)`.
    pub fn named(prefix: &str, name_prefix: &str, max_length: usize) -> Self {
        Self::named_with_filter(prefix, name_prefix, max_length, identity)
    }

    /// Spring: `named(prefix, namePrefix, maxLength, hintFilterFunction)`.
    pub fn named_with_filter(
        prefix: &str,
        name_prefix: &str,
        max_length: usize,
        hint_filter: fn(&str) -> String,
    ) -> Self {
        BindMarkersFactory::Named {
            prefix: prefix.to_string(),
            name_prefix: name_prefix.to_string(),
            max_length,
            hint_filter,
        }
    }

    /// Spring: `create()`. Each call restarts the counter.
    pub fn create(&self) -> BindMarkers {
        BindMarkers {
            factory: self.clone(),
            counter: 0,
        }
    }

    /// Spring: `identifiablePlaceholders()`: `false` for anonymous markers.
    pub fn identifiable_placeholders(&self) -> bool {
        !matches!(self, BindMarkersFactory::Anonymous { .. })
    }
}

/// Spring: `BindMarkers`.
#[derive(Clone, Debug)]
pub struct BindMarkers {
    factory: BindMarkersFactory,
    counter: usize,
}

impl BindMarkers {
    /// Spring: `next()`.
    #[allow(clippy::should_implement_trait)] // mirrors Spring `BindMarkers.next()`
    pub fn next(&mut self) -> BindMarker {
        let index = self.counter;
        self.counter += 1;
        match &self.factory {
            BindMarkersFactory::Indexed { prefix, begin_with } => BindMarker {
                placeholder: format!("{prefix}{}", begin_with + index),
                identifier: Identifier::Index(index),
            },
            BindMarkersFactory::Anonymous { placeholder } => BindMarker {
                placeholder: placeholder.clone(),
                identifier: Identifier::Index(index),
            },
            BindMarkersFactory::Named {
                prefix,
                name_prefix,
                ..
            } => {
                let name = format!("{name_prefix}{index}");
                BindMarker {
                    placeholder: format!("{prefix}{name}"),
                    identifier: Identifier::Name(name),
                }
            }
        }
    }

    /// Spring: `next(hint)`.
    pub fn next_hint(&mut self, hint: &str) -> BindMarker {
        match self.factory.clone() {
            BindMarkersFactory::Named {
                prefix,
                name_prefix,
                max_length,
                hint_filter,
            } => {
                let index = self.counter;
                self.counter += 1;
                let mut name = format!("{name_prefix}{index}{}", hint_filter(hint));
                if name.chars().count() > max_length {
                    name = name.chars().take(max_length).collect();
                }
                BindMarker {
                    placeholder: format!("{prefix}{name}"),
                    identifier: Identifier::Name(name),
                }
            }
            _ => self.next(),
        }
    }
}

/// Spring: `BindMarkersFactoryResolver.BuiltInBindMarkersFactoryProvider#filterBindMarker`.
fn filter_bind_marker(input: &str) -> String {
    let filtered: String = input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if filtered.is_empty() {
        String::new()
    } else {
        format!("_{filtered}")
    }
}

/// Spring: `BindMarkersFactoryResolver`.
pub struct BindMarkersFactoryResolver;

impl BindMarkersFactoryResolver {
    /// Spring: `resolve(connectionFactory)` using the factory's driver name.
    pub fn resolve(cf: &dyn ConnectionFactory) -> Result<BindMarkersFactory, DataAccessError> {
        let name = cf.name();
        Self::resolve_by_name(name).ok_or_else(|| {
            // Spring: NoBindMarkersFactoryException (a NonTransientDataAccessException).
            DataAccessError::InvalidDataAccessResourceUsage(format!(
                "Cannot determine a BindMarkersFactory for {name}"
            ))
        })
    }

    /// The built-in provider: exact (case-insensitive) match first, then "name contains".
    pub fn resolve_by_name(name: &str) -> Option<BindMarkersFactory> {
        let builtin: [(&str, BindMarkersFactory); 6] = [
            ("H2", BindMarkersFactory::indexed("$", 1)),
            ("MariaDB", BindMarkersFactory::anonymous("?")),
            (
                "Microsoft SQL Server",
                BindMarkersFactory::named_with_filter("@", "P", 32, filter_bind_marker),
            ),
            ("MySQL", BindMarkersFactory::anonymous("?")),
            (
                "Oracle",
                BindMarkersFactory::named_with_filter(":", "P", 32, filter_bind_marker),
            ),
            ("PostgreSQL", BindMarkersFactory::indexed("$", 1)),
        ];
        let lower = name.to_lowercase();
        if let Some((_, f)) = builtin.iter().find(|(k, _)| k.to_lowercase() == lower) {
            return Some(f.clone());
        }
        builtin
            .iter()
            .find(|(k, _)| name.contains(k))
            .map(|(_, f)| f.clone())
    }
}

/// Spring: `Bindings.Binding` (`ValueBinding` / `NullBinding`).
#[derive(Clone, Debug, PartialEq)]
pub enum Binding {
    /// A value bound to a marker.
    Value(BindMarker, SqlValue),
    /// A typed `NULL` bound to a marker.
    Null(BindMarker, String),
}

impl Binding {
    /// Spring: `getBindMarker()`.
    pub fn bind_marker(&self) -> &BindMarker {
        match self {
            Binding::Value(m, _) | Binding::Null(m, _) => m,
        }
    }

    /// Spring: `hasValue()`.
    pub fn has_value(&self) -> bool {
        matches!(self, Binding::Value(..))
    }

    /// Spring: `isNull()`.
    pub fn is_null(&self) -> bool {
        !self.has_value()
    }

    /// Spring: `getValue()`.
    pub fn value(&self) -> Option<&SqlValue> {
        match self {
            Binding::Value(_, v) => Some(v),
            Binding::Null(..) => None,
        }
    }

    /// Spring: `NullBinding#getValueType` (the Rust type name).
    pub fn value_type(&self) -> Option<&str> {
        match self {
            Binding::Null(_, t) => Some(t),
            Binding::Value(..) => None,
        }
    }

    /// Spring: `apply(bindTarget)`.
    pub fn apply(&self, target: &mut dyn BindTarget) {
        match self {
            Binding::Value(m, v) => m.bind_value(target, v.clone()),
            Binding::Null(m, t) => m.bind(
                target,
                Parameter {
                    value: crate::parameter::ParamValue::Null,
                    type_name: Some(t.clone()),
                },
            ),
        }
    }
}

/// Spring: `Bindings`. A later binding for the same marker replaces the earlier one in place
/// (`LinkedHashMap#put`).
#[derive(Clone, Debug, Default)]
pub struct Bindings {
    entries: Vec<Binding>,
}

impl Bindings {
    /// Spring: `new Bindings(Collection<Binding>)`.
    pub fn new(bindings: Vec<Binding>) -> Self {
        let mut b = Bindings::default();
        for binding in bindings {
            b.put(binding);
        }
        b
    }

    /// Spring: `Bindings.empty()`.
    pub fn empty() -> Self {
        Bindings::default()
    }

    fn put(&mut self, binding: Binding) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.bind_marker() == binding.bind_marker())
        {
            Some(slot) => *slot = binding,
            None => self.entries.push(binding),
        }
    }

    /// Number of bindings.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no bindings.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates the bindings.
    pub fn iter(&self) -> std::slice::Iter<'_, Binding> {
        self.entries.iter()
    }

    /// Spring: `apply(bindTarget)`.
    pub fn apply(&self, target: &mut dyn BindTarget) {
        for b in &self.entries {
            b.apply(target);
        }
    }

    /// Spring: `and(other)`.
    pub fn and(&self, other: &Bindings) -> Bindings {
        Bindings::merge(self, other)
    }

    /// Spring: `Bindings.merge(left, right)`.
    pub fn merge(left: &Bindings, right: &Bindings) -> Bindings {
        let mut all = left.entries.clone();
        all.extend(right.entries.iter().cloned());
        Bindings::new(all)
    }
}

/// Spring: `MutableBindings`.
#[derive(Clone, Debug)]
pub struct MutableBindings {
    markers: BindMarkers,
    bindings: Bindings,
}

impl MutableBindings {
    /// Spring: `new MutableBindings(markers)`.
    pub fn new(markers: BindMarkers) -> Self {
        MutableBindings {
            markers,
            bindings: Bindings::empty(),
        }
    }

    /// Spring: `nextMarker()`.
    pub fn next_marker(&mut self) -> BindMarker {
        self.markers.next()
    }

    /// Spring: `nextMarker(hint)`.
    pub fn next_marker_hint(&mut self, hint: &str) -> BindMarker {
        self.markers.next_hint(hint)
    }

    /// Spring: `bind(marker, value)`.
    pub fn bind(&mut self, marker: BindMarker, value: impl Into<SqlValue>) -> &mut Self {
        self.bindings.put(Binding::Value(marker, value.into()));
        self
    }

    /// Spring: `bind(value)`: binds to the next marker and returns it.
    pub fn bind_next(&mut self, value: impl Into<SqlValue>) -> BindMarker {
        let marker = self.next_marker();
        self.bindings
            .put(Binding::Value(marker.clone(), value.into()));
        marker
    }

    /// Spring: `bindNull(marker, Class)`.
    pub fn bind_null<T: ?Sized>(&mut self, marker: BindMarker) -> &mut Self {
        self.bindings.put(Binding::Null(
            marker,
            std::any::type_name::<T>().to_string(),
        ));
        self
    }

    /// Spring: `bindNull(Class)`: binds to the next marker and returns it.
    pub fn bind_null_next<T: ?Sized>(&mut self) -> BindMarker {
        let marker = self.next_marker();
        self.bindings.put(Binding::Null(
            marker.clone(),
            std::any::type_name::<T>().to_string(),
        ));
        marker
    }

    /// The bindings so far.
    pub fn bindings(&self) -> &Bindings {
        &self.bindings
    }

    /// Number of bindings.
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Whether there are no bindings.
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Spring: `apply(bindTarget)`.
    pub fn apply(&self, target: &mut dyn BindTarget) {
        self.bindings.apply(target);
    }
}
