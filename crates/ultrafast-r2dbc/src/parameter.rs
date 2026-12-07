//! Spring: `org.springframework.r2dbc.core.Parameter` / `Parameters`.

use ultrafast_jdbc::SqlValue;

/// The value carried by a [`Parameter`].
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    /// A typed `NULL`.
    Null,
    /// A single value.
    Value(SqlValue),
    /// A collection, expanded to one bind marker per element (`IN (:ids)`).
    Collection(Vec<ParamValue>),
    /// A tuple (Spring: `Object[]` inside a collection), expanded to `(?, ?)`.
    Array(Vec<SqlValue>),
}

/// A bind value, optionally typed (Spring: `Parameters.in(value)` / `Parameters.in(Class)`).
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    /// The value.
    pub value: ParamValue,
    /// The Rust type name of a `NULL` value (Spring: the `Class` of `Parameters.in(Class)`).
    pub type_name: Option<String>,
}

impl Parameter {
    /// Spring: `Parameters.in(value)`. A `SqlValue::Null` becomes an untyped null.
    pub fn of(value: impl Into<SqlValue>) -> Self {
        match value.into() {
            SqlValue::Null => Parameter {
                value: ParamValue::Null,
                type_name: None,
            },
            v => Parameter {
                value: ParamValue::Value(v),
                type_name: None,
            },
        }
    }

    /// Spring: `Parameters.in(Class)`: a typed `NULL`.
    pub fn null<T: ?Sized>() -> Self {
        Parameter {
            value: ParamValue::Null,
            type_name: Some(std::any::type_name::<T>().to_string()),
        }
    }

    /// A collection parameter.
    pub fn list<T: Into<SqlValue>>(items: impl IntoIterator<Item = T>) -> Self {
        Parameter {
            value: ParamValue::Collection(
                items
                    .into_iter()
                    .map(|i| ParamValue::Value(i.into()))
                    .collect(),
            ),
            type_name: None,
        }
    }

    /// A collection of tuples (Spring: a `List<Object[]>`).
    pub fn tuples(rows: Vec<Vec<SqlValue>>) -> Self {
        Parameter {
            value: ParamValue::Collection(rows.into_iter().map(ParamValue::Array).collect()),
            type_name: None,
        }
    }

    /// Whether the value is `NULL`.
    pub fn is_null(&self) -> bool {
        matches!(self.value, ParamValue::Null)
    }
}
