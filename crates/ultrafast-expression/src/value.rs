//! The SpEL value model.
//!
//! Spring evaluates against arbitrary Java objects through reflection. Here every value is a
//! [`Value`]: Java-like scalars, shared mutable collections (`List`, `Map`, arrays), a `Class`
//! value for `T(...)`, registered functions and user objects implementing [`SpelObject`]
//! (explicit property / method tables instead of reflection).

use std::any::Any;
use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use parking_lot::RwLock;

use crate::decimal::BigDecimal;
use crate::error::{ExceptionKind, ExpressionException, SpelResult};

/// A Java class/type usable as a `Class` value (`T(java.lang.String)`).
///
/// Spring: `java.lang.Class` as returned by `TypeLocator#findType`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct JavaType {
    name: Arc<str>,
    kind: TypeKind,
}

/// How a [`JavaType`] prints (`class X`, `interface X`, primitive name).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TypeKind {
    /// `int`, `boolean`, ...
    Primitive,
    /// A concrete class.
    Class,
    /// An interface (`java.util.List`).
    Interface,
}

impl JavaType {
    /// A class type.
    pub fn class(name: &str) -> Self {
        JavaType {
            name: Arc::from(name),
            kind: TypeKind::Class,
        }
    }

    /// An interface type.
    pub fn interface(name: &str) -> Self {
        JavaType {
            name: Arc::from(name),
            kind: TypeKind::Interface,
        }
    }

    /// A primitive type (`int`, `long`, ...).
    pub fn primitive(name: &str) -> Self {
        JavaType {
            name: Arc::from(name),
            kind: TypeKind::Primitive,
        }
    }

    /// An array type of `component` (`int[]`, `java.lang.String[]`).
    pub fn array_of(component: &JavaType) -> Self {
        JavaType::class(&format!("{}[]", component.name))
    }

    /// Java `getName`-like (arrays as `int[]`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The kind.
    pub fn kind(&self) -> TypeKind {
        self.kind
    }

    /// True for `int[]` and friends.
    pub fn is_array(&self) -> bool {
        self.name.ends_with("[]")
    }

    /// Component type of an array type.
    pub fn component(&self) -> Option<JavaType> {
        let base = self.name.strip_suffix("[]")?;
        Some(match base {
            "int" | "long" | "short" | "byte" | "char" | "boolean" | "float" | "double" => {
                JavaType::primitive(base)
            }
            _ => JavaType::class(base),
        })
    }

    /// Java: `Class#getSimpleName`.
    pub fn simple_name(&self) -> &str {
        let n = &*self.name;
        let n = n.rsplit('.').next().unwrap_or(n);
        n.rsplit('$').next().unwrap_or(n)
    }

    /// Boxed counterpart of a primitive (`int` -> `java.lang.Integer`), else itself.
    pub fn boxed(&self) -> JavaType {
        let b = match &*self.name {
            "int" => "java.lang.Integer",
            "long" => "java.lang.Long",
            "short" => "java.lang.Short",
            "byte" => "java.lang.Byte",
            "char" => "java.lang.Character",
            "boolean" => "java.lang.Boolean",
            "float" => "java.lang.Float",
            "double" => "java.lang.Double",
            _ => return self.clone(),
        };
        JavaType::class(b)
    }
}

impl fmt::Display for JavaType {
    /// Java: `Class#toString`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            TypeKind::Primitive => f.write_str(&self.name),
            TypeKind::Class => write!(f, "class {}", self.name),
            TypeKind::Interface => write!(f, "interface {}", self.name),
        }
    }
}

/// A user object exposed to expressions without reflection.
///
/// Spring: what `ReflectivePropertyAccessor` / `ReflectiveMethodResolver` find on a POJO. The
/// implementor lists its properties and methods explicitly; interior mutability is its own
/// business (writes take `&self`).
pub trait SpelObject: Send + Sync + 'static {
    /// The Java-style class name used in messages (`org.example.Inventor`).
    fn type_name(&self) -> &str;

    /// Java `instanceof` against a type name; default: own name or `java.lang.Object`.
    fn is_instance_of(&self, type_name: &str) -> bool {
        type_name == self.type_name() || type_name == "java.lang.Object"
    }

    /// Reads a property (field or getter). `None` means "not readable".
    fn read_property(&self, _name: &str) -> Option<Value> {
        None
    }

    /// Reads a property whose getter can fail. An error must not be treated as
    /// a missing property or trigger a fallback getter.
    fn read_property_result(&self, name: &str) -> Option<SpelResult<Value>> {
        self.read_property(name).map(Ok)
    }

    /// A framework-specific conversion for this value at a form view boundary.
    fn format_value(&self) -> Option<SpelResult<String>> {
        None
    }

    /// Formats a property by its declared type, including a typed null value.
    fn format_property(&self, _name: &str) -> Option<SpelResult<String>> {
        None
    }

    /// Whether `name` can be written.
    fn can_write_property(&self, _name: &str) -> bool {
        false
    }

    /// Writes a property. Only called when [`SpelObject::can_write_property`] is true.
    fn write_property(&self, name: &str, _value: Value) -> SpelResult<()> {
        Err(ExpressionException::new(format!(
            "property '{name}' is not writable"
        )))
    }

    /// The declared type of a property (used for conversion on write and auto-grow).
    fn property_type(&self, _name: &str) -> Option<JavaType> {
        None
    }

    /// Invokes a method. `None` means "no such method"; argument conversion is up to the
    /// implementation (see [`crate::convert`]).
    fn invoke(&self, _name: &str, _args: &[Value]) -> Option<SpelResult<Value>> {
        None
    }

    /// Java `Comparable#compareTo`; `None` if not comparable with `other`.
    fn compare_to(&self, _other: &Value) -> Option<Ordering> {
        None
    }

    /// Java `Iterable`: the elements, if this object is iterable.
    fn iterate(&self) -> Option<Vec<Value>> {
        None
    }

    /// Java `CharSequence#toString`, if this object is a char sequence.
    fn as_char_sequence(&self) -> Option<String> {
        None
    }

    /// Java `toString`.
    fn to_java_string(&self) -> String {
        format!("{}@object", self.type_name())
    }

    /// Escape hatch for downcasting.
    fn as_any(&self) -> &dyn Any;
}

/// Kind of a [`List`] (decides the reported class and mutability).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// `java.util.ArrayList`.
    ArrayList,
    /// `Collections.unmodifiableList` (constant inline lists).
    Unmodifiable,
    /// `List.of(..)` (immutable).
    Immutable,
    /// `java.util.LinkedHashSet` (a set; adds are deduplicated).
    LinkedHashSet,
    /// `java.util.HashSet`.
    HashSet,
}

struct ListInner {
    kind: ListKind,
    items: RwLock<Vec<Value>>,
}

/// A shared, mutable Java `List`/`Set`.
#[derive(Clone)]
pub struct List(Arc<ListInner>);

impl List {
    /// New list of the given kind.
    pub fn new(kind: ListKind, items: Vec<Value>) -> Self {
        List(Arc::new(ListInner {
            kind,
            items: RwLock::new(items),
        }))
    }

    /// The kind.
    pub fn kind(&self) -> ListKind {
        self.0.kind
    }

    /// True for sets.
    pub fn is_set(&self) -> bool {
        matches!(self.0.kind, ListKind::LinkedHashSet | ListKind::HashSet)
    }

    /// True if modifications throw `UnsupportedOperationException`.
    pub fn is_read_only(&self) -> bool {
        matches!(self.0.kind, ListKind::Unmodifiable | ListKind::Immutable)
    }

    /// Snapshot of the elements.
    pub fn items(&self) -> Vec<Value> {
        self.0.items.read().clone()
    }

    /// Element count.
    pub fn len(&self) -> usize {
        self.0.items.read().len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Element at `i`.
    pub fn get(&self, i: usize) -> Option<Value> {
        self.0.items.read().get(i).cloned()
    }

    fn check_writable(&self) -> SpelResult<()> {
        if self.is_read_only() {
            return Err(unsupported());
        }
        Ok(())
    }

    /// Java `List#set`.
    pub fn set(&self, i: usize, v: Value) -> SpelResult<()> {
        self.check_writable()?;
        let mut items = self.0.items.write();
        match items.get_mut(i) {
            Some(slot) => {
                *slot = v;
                Ok(())
            }
            None => Err(ExpressionException::plain(
                ExceptionKind::IllegalState,
                None,
                0,
                "index out of bounds",
            )),
        }
    }

    /// Java `Collection#add`.
    pub fn add(&self, v: Value) -> SpelResult<bool> {
        self.check_writable()?;
        let mut items = self.0.items.write();
        if self.is_set() && items.iter().any(|x| x.java_equals(&v)) {
            return Ok(false);
        }
        items.push(v);
        Ok(true)
    }

    /// Identity.
    pub fn ptr_eq(&self, other: &List) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Java class name.
    pub fn class_name(&self) -> &'static str {
        match self.0.kind {
            ListKind::ArrayList => "java.util.ArrayList",
            ListKind::Unmodifiable => "java.util.Collections$UnmodifiableRandomAccessList",
            ListKind::Immutable => "java.util.ImmutableCollections$ListN",
            ListKind::LinkedHashSet => "java.util.LinkedHashSet",
            ListKind::HashSet => "java.util.HashSet",
        }
    }
}

struct ArrayInner {
    component: JavaType,
    items: RwLock<Vec<Value>>,
}

/// A Java array (`int[]`, `String[]`); fixed length, mutable elements.
#[derive(Clone)]
pub struct Array(Arc<ArrayInner>);

impl Array {
    /// New array with the component type.
    pub fn new(component: JavaType, items: Vec<Value>) -> Self {
        Array(Arc::new(ArrayInner {
            component,
            items: RwLock::new(items),
        }))
    }

    /// The component type.
    pub fn component(&self) -> &JavaType {
        &self.0.component
    }

    /// Snapshot of the elements.
    pub fn items(&self) -> Vec<Value> {
        self.0.items.read().clone()
    }

    /// Length.
    pub fn len(&self) -> usize {
        self.0.items.read().len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Element at `i`.
    pub fn get(&self, i: usize) -> Option<Value> {
        self.0.items.read().get(i).cloned()
    }

    /// Sets element `i` (caller checks bounds).
    pub fn set(&self, i: usize, v: Value) {
        if let Some(slot) = self.0.items.write().get_mut(i) {
            *slot = v;
        }
    }

    /// Java class name as `int[]`.
    pub fn class_name(&self) -> String {
        format!("{}[]", self.0.component.name())
    }
}

/// Kind of a [`Map`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    /// `java.util.LinkedHashMap`.
    LinkedHashMap,
    /// `java.util.HashMap` (kept in insertion order here).
    HashMap,
    /// `Collections.unmodifiableMap` (constant inline maps).
    Unmodifiable,
    /// `java.util.TreeMap` (sorted by key).
    TreeMap,
}

struct MapInner {
    kind: MapKind,
    entries: RwLock<Vec<(Value, Value)>>,
}

/// A shared, mutable Java `Map` (entries kept in order).
#[derive(Clone)]
pub struct Map(Arc<MapInner>);

impl Map {
    /// New map of the given kind; `TreeMap` entries are sorted.
    pub fn new(kind: MapKind, entries: Vec<(Value, Value)>) -> Self {
        let m = Map(Arc::new(MapInner {
            kind,
            entries: RwLock::new(Vec::new()),
        }));
        {
            let mut e = m.0.entries.write();
            for (k, v) in entries {
                put_entry(&mut e, k, v);
            }
            if kind == MapKind::TreeMap {
                e.sort_by(|a, b| {
                    crate::convert::compare_values(&a.0, &b.0).unwrap_or(Ordering::Equal)
                });
            }
        }
        m
    }

    /// The kind.
    pub fn kind(&self) -> MapKind {
        self.0.kind
    }

    /// Snapshot of the entries.
    pub fn entries(&self) -> Vec<(Value, Value)> {
        self.0.entries.read().clone()
    }

    /// Entry count.
    pub fn len(&self) -> usize {
        self.0.entries.read().len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Java `Map#get` (Java `equals` on keys).
    pub fn get(&self, key: &Value) -> Option<Value> {
        self.0
            .entries
            .read()
            .iter()
            .find(|(k, _)| k.java_equals(key))
            .map(|(_, v)| v.clone())
    }

    /// Java `Map#containsKey`.
    pub fn contains_key(&self, key: &Value) -> bool {
        self.0
            .entries
            .read()
            .iter()
            .any(|(k, _)| k.java_equals(key))
    }

    /// Java `Map#put`.
    pub fn put(&self, key: Value, value: Value) -> SpelResult<Option<Value>> {
        if self.0.kind == MapKind::Unmodifiable {
            return Err(unsupported());
        }
        let mut e = self.0.entries.write();
        let old = put_entry(&mut e, key, value);
        if self.0.kind == MapKind::TreeMap {
            e.sort_by(|a, b| crate::convert::compare_values(&a.0, &b.0).unwrap_or(Ordering::Equal));
        }
        Ok(old)
    }

    /// Identity.
    pub fn ptr_eq(&self, other: &Map) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Java class name.
    pub fn class_name(&self) -> &'static str {
        match self.0.kind {
            MapKind::LinkedHashMap => "java.util.LinkedHashMap",
            MapKind::HashMap => "java.util.HashMap",
            MapKind::Unmodifiable => "java.util.Collections$UnmodifiableMap",
            MapKind::TreeMap => "java.util.TreeMap",
        }
    }
}

fn put_entry(e: &mut Vec<(Value, Value)>, k: Value, v: Value) -> Option<Value> {
    if let Some(slot) = e.iter_mut().find(|(ek, _)| ek.java_equals(&k)) {
        return Some(std::mem::replace(&mut slot.1, v));
    }
    e.push((k, v));
    None
}

pub(crate) fn unsupported() -> ExpressionException {
    ExpressionException::plain(
        ExceptionKind::UnsupportedOperation,
        None,
        0,
        "UnsupportedOperationException",
    )
}

/// A value an expression produces or consumes.
///
/// Spring: the `Object` inside `TypedValue`.
#[derive(Clone, Default)]
pub enum Value {
    /// Java `null`.
    #[default]
    Null,
    /// `java.lang.Boolean`.
    Bool(bool),
    /// `java.lang.Byte`.
    Byte(i8),
    /// `java.lang.Short`.
    Short(i16),
    /// `java.lang.Integer`.
    Int(i32),
    /// `java.lang.Long`.
    Long(i64),
    /// `java.lang.Float`.
    Float(f32),
    /// `java.lang.Double`.
    Double(f64),
    /// `java.lang.Character`.
    Char(char),
    /// `java.math.BigInteger`.
    BigInteger(Arc<BigInt>),
    /// `java.math.BigDecimal`.
    BigDecimal(Arc<BigDecimal>),
    /// `java.lang.String`.
    Str(Arc<str>),
    /// `java.util.List` / `Set`.
    List(List),
    /// A Java array.
    Array(Array),
    /// `java.util.Map`.
    Map(Map),
    /// `java.lang.Class`.
    Type(JavaType),
    /// A user object.
    Object(Arc<dyn SpelObject>),
    /// A registered function (Spring: a `Method`/`MethodHandle` variable).
    Function(Arc<crate::context::Function>),
}

impl Value {
    /// A string value.
    pub fn str(s: impl AsRef<str>) -> Value {
        Value::Str(Arc::from(s.as_ref()))
    }

    /// A user object value.
    pub fn object<T: SpelObject>(obj: Arc<T>) -> Value {
        Value::Object(obj)
    }

    /// `java.math.BigDecimal` from a string (`new BigDecimal("5")`).
    pub fn big_decimal(s: &str) -> Value {
        Value::BigDecimal(Arc::new(
            BigDecimal::parse(s).expect("valid BigDecimal literal"),
        ))
    }

    /// `java.math.BigInteger` from an integer.
    pub fn big_integer(v: impl Into<BigInt>) -> Value {
        Value::BigInteger(Arc::new(v.into()))
    }

    /// A mutable `ArrayList`.
    pub fn list(items: Vec<Value>) -> Value {
        Value::List(List::new(ListKind::ArrayList, items))
    }

    /// A mutable `LinkedHashMap`.
    pub fn map(entries: Vec<(Value, Value)>) -> Value {
        Value::Map(Map::new(MapKind::LinkedHashMap, entries))
    }

    /// A typed array.
    pub fn array(component: JavaType, items: Vec<Value>) -> Value {
        Value::Array(Array::new(component, items))
    }

    /// True for `null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// True for `java.lang.Number` values.
    pub fn is_number(&self) -> bool {
        matches!(
            self,
            Value::Byte(_)
                | Value::Short(_)
                | Value::Int(_)
                | Value::Long(_)
                | Value::Float(_)
                | Value::Double(_)
                | Value::BigInteger(_)
                | Value::BigDecimal(_)
        )
    }

    /// The string, if this is a `String`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Java `CharSequence` text (`String` or a char-sequence object).
    pub fn as_char_sequence(&self) -> Option<String> {
        match self {
            Value::Str(s) => Some(s.to_string()),
            Value::Object(o) => o.as_char_sequence(),
            _ => None,
        }
    }

    /// The Java class of this value (`null` has none).
    pub fn java_class(&self) -> Option<JavaType> {
        match self {
            Value::Null => None,
            other => Some(JavaType::class(&other.class_name())),
        }
    }

    /// Java `getClass().getName()` (arrays as `int[]`).
    pub fn class_name(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(_) => "java.lang.Boolean".into(),
            Value::Byte(_) => "java.lang.Byte".into(),
            Value::Short(_) => "java.lang.Short".into(),
            Value::Int(_) => "java.lang.Integer".into(),
            Value::Long(_) => "java.lang.Long".into(),
            Value::Float(_) => "java.lang.Float".into(),
            Value::Double(_) => "java.lang.Double".into(),
            Value::Char(_) => "java.lang.Character".into(),
            Value::BigInteger(_) => "java.math.BigInteger".into(),
            Value::BigDecimal(_) => "java.math.BigDecimal".into(),
            Value::Str(_) => "java.lang.String".into(),
            Value::List(l) => l.class_name().into(),
            Value::Array(a) => a.class_name(),
            Value::Map(m) => m.class_name().into(),
            Value::Type(_) => "java.lang.Class".into(),
            Value::Object(o) => o.type_name().into(),
            Value::Function(f) => f.kind_class_name().into(),
        }
    }

    /// Java `instanceof`.
    pub fn is_instance_of(&self, ty: &JavaType) -> bool {
        if ty.kind() == TypeKind::Primitive {
            return false;
        }
        let name = ty.name();
        if name == "java.lang.Object" {
            return !self.is_null();
        }
        let own = self.class_name();
        if own == name {
            return true;
        }
        let supers: &[&str] = match self {
            Value::Null => return false,
            Value::Byte(_)
            | Value::Short(_)
            | Value::Int(_)
            | Value::Long(_)
            | Value::Float(_)
            | Value::Double(_)
            | Value::BigInteger(_)
            | Value::BigDecimal(_) => &[
                "java.lang.Number",
                "java.lang.Comparable",
                "java.io.Serializable",
            ],
            Value::Bool(_) | Value::Char(_) => &["java.lang.Comparable", "java.io.Serializable"],
            Value::Str(_) => &[
                "java.lang.CharSequence",
                "java.lang.Comparable",
                "java.io.Serializable",
            ],
            Value::List(l) if l.is_set() => &[
                "java.util.Set",
                "java.util.Collection",
                "java.lang.Iterable",
            ],
            Value::List(_) => &[
                "java.util.List",
                "java.util.Collection",
                "java.lang.Iterable",
            ],
            Value::Map(_) => &["java.util.Map"],
            Value::Object(o) => return o.is_instance_of(name),
            _ => &[],
        };
        supers.contains(&name)
    }

    /// Java `Object#equals` (`ObjectUtils.nullSafeEquals`).
    pub fn java_equals(&self, other: &Value) -> bool {
        use Value::*;
        match (self, other) {
            (Null, Null) => true,
            (Bool(a), Bool(b)) => a == b,
            (Byte(a), Byte(b)) => a == b,
            (Short(a), Short(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Long(a), Long(b)) => a == b,
            (Float(a), Float(b)) => a.to_bits() == b.to_bits() || (a == b && *a != 0.0),
            (Double(a), Double(b)) => a.to_bits() == b.to_bits() || (a == b && *a != 0.0),
            (Char(a), Char(b)) => a == b,
            (BigInteger(a), BigInteger(b)) => a == b,
            (BigDecimal(a), BigDecimal(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (List(a), List(b)) => {
                a.ptr_eq(b) || {
                    let (x, y) = (a.items(), b.items());
                    x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p.java_equals(q))
                }
            }
            (Array(a), Array(b)) => Arc::ptr_eq(&a.0, &b.0),
            (Map(a), Map(b)) => {
                a.ptr_eq(b) || {
                    let (x, y) = (a.entries(), b.entries());
                    x.len() == y.len()
                        && x.iter()
                            .all(|(k, v)| b.get(k).is_some_and(|w| w.java_equals(v)))
                }
            }
            (Type(a), Type(b)) => a == b,
            (Object(a), Object(b)) => std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b)),
            (Function(a), Function(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Java `String.valueOf(value)` / `toString`.
    pub fn to_java_string(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Byte(v) => v.to_string(),
            Value::Short(v) => v.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Long(v) => v.to_string(),
            Value::Float(v) => java_float(*v),
            Value::Double(v) => java_double(*v),
            Value::Char(c) => c.to_string(),
            Value::BigInteger(v) => v.to_string(),
            Value::BigDecimal(v) => v.to_string(),
            Value::Str(s) => s.to_string(),
            Value::List(l) => {
                let parts: Vec<String> = l.items().iter().map(|v| v.to_java_string()).collect();
                format!("[{}]", parts.join(", "))
            }
            Value::Array(a) => format!("[{}@array", a.class_name()),
            Value::Map(m) => {
                let parts: Vec<String> = m
                    .entries()
                    .iter()
                    .map(|(k, v)| format!("{}={}", k.to_java_string(), v.to_java_string()))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
            Value::Type(t) => t.to_string(),
            Value::Object(o) => o.to_java_string(),
            Value::Function(f) => f.to_string(),
        }
    }

    /// The `int` value of an integral number that fits.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Byte(v) => Some(i64::from(*v)),
            Value::Short(v) => Some(i64::from(*v)),
            Value::Int(v) => Some(i64::from(*v)),
            Value::Long(v) => Some(*v),
            Value::BigInteger(v) => v.to_i64(),
            _ => None,
        }
    }

    /// Java `Number#doubleValue`.
    pub fn as_f64(&self) -> Option<f64> {
        Some(match self {
            Value::Byte(v) => f64::from(*v),
            Value::Short(v) => f64::from(*v),
            Value::Int(v) => f64::from(*v),
            Value::Long(v) => *v as f64,
            Value::Float(v) => f64::from(*v),
            Value::Double(v) => *v,
            Value::BigInteger(v) => v.to_f64().unwrap_or(f64::NAN),
            Value::BigDecimal(v) => v.to_f64(),
            _ => return None,
        })
    }

    /// Java `Number#longValue` (wrapping/truncating like Java).
    pub fn long_value(&self) -> Option<i64> {
        Some(match self {
            Value::Byte(v) => i64::from(*v),
            Value::Short(v) => i64::from(*v),
            Value::Int(v) => i64::from(*v),
            Value::Long(v) => *v,
            Value::Float(v) => java_f2l(f64::from(*v)),
            Value::Double(v) => java_f2l(*v),
            Value::BigInteger(v) => bigint_low_i64(v),
            Value::BigDecimal(v) => v.to_i64_wrapping(),
            _ => return None,
        })
    }

    /// Java `Number#intValue`.
    pub fn int_value(&self) -> Option<i32> {
        Some(match self {
            Value::Float(v) => java_f2i(f64::from(*v)),
            Value::Double(v) => java_f2i(*v),
            other => other.long_value()? as i32,
        })
    }

    /// Java `Number#floatValue`.
    pub fn float_value(&self) -> Option<f32> {
        Some(match self {
            Value::Float(v) => *v,
            Value::Long(v) => *v as f32,
            other => other.as_f64()? as f32,
        })
    }

    /// `BigDecimal` view of a number (Spring: `NumberUtils.convertNumberToTargetClass`).
    pub fn to_big_decimal(&self) -> Option<BigDecimal> {
        match self {
            Value::BigDecimal(v) => Some((**v).clone()),
            Value::BigInteger(v) => Some(BigDecimal::from_bigint((**v).clone())),
            Value::Float(v) => BigDecimal::parse(&java_float(*v)),
            Value::Double(v) => BigDecimal::from_f64(*v),
            other => other.as_i64().map(BigDecimal::from_i64),
        }
    }

    /// `BigInteger` view of a number.
    pub fn to_big_integer(&self) -> Option<BigInt> {
        match self {
            Value::BigInteger(v) => Some((**v).clone()),
            Value::BigDecimal(v) => Some(v.to_bigint()),
            Value::Float(_) | Value::Double(_) => Some(BigInt::from(self.long_value()?)),
            other => other.as_i64().map(BigInt::from),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_java_string())
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Str(s) => write!(f, "{s:?}"),
            other => write!(f, "{}({})", other.class_name(), other.to_java_string()),
        }
    }
}

impl PartialEq for Value {
    /// Java `equals`, except that arrays compare by content (handy in tests).
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Array(a), Value::Array(b)) => {
                a.component() == b.component() && {
                    let (x, y) = (a.items(), b.items());
                    x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p == q)
                }
            }
            _ => self.java_equals(other),
        }
    }
}

macro_rules! from_scalar {
    ($($t:ty => $v:ident),*) => {
        $(impl From<$t> for Value {
            fn from(x: $t) -> Self { Value::$v(x) }
        })*
    };
}
from_scalar!(bool => Bool, i8 => Byte, i16 => Short, i32 => Int, i64 => Long, f32 => Float, f64 => Double, char => Char);

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::str(s)
    }
}
impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(Arc::from(s))
    }
}
impl From<BigInt> for Value {
    fn from(v: BigInt) -> Self {
        Value::BigInteger(Arc::new(v))
    }
}
impl From<BigDecimal> for Value {
    fn from(v: BigDecimal) -> Self {
        Value::BigDecimal(Arc::new(v))
    }
}
impl From<JavaType> for Value {
    fn from(t: JavaType) -> Self {
        Value::Type(t)
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        v.map_or(Value::Null, Into::into)
    }
}
impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Value::list(v.into_iter().map(Into::into).collect())
    }
}

#[cfg(feature = "json")]
impl From<serde_json::Value> for Value {
    /// JSON objects become `LinkedHashMap`s, arrays `ArrayList`s, integral numbers
    /// `Integer`/`Long`, other numbers `Double`.
    fn from(v: serde_json::Value) -> Self {
        match v {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(b),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    i32::try_from(i).map_or(Value::Long(i), Value::Int)
                } else {
                    Value::Double(n.as_f64().unwrap_or(f64::NAN))
                }
            }
            serde_json::Value::String(s) => Value::from(s),
            serde_json::Value::Array(a) => Value::list(a.into_iter().map(Value::from).collect()),
            serde_json::Value::Object(o) => Value::map(
                o.into_iter()
                    .map(|(k, v)| (Value::from(k), Value::from(v)))
                    .collect(),
            ),
        }
    }
}

#[cfg(feature = "json")]
impl Value {
    /// Converts back to JSON (objects/functions/types become strings).
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            Value::Null => J::Null,
            Value::Bool(b) => J::Bool(*b),
            Value::Byte(_) | Value::Short(_) | Value::Int(_) | Value::Long(_) => {
                J::from(self.as_i64().unwrap_or_default())
            }
            Value::Float(_) | Value::Double(_) => {
                serde_json::Number::from_f64(self.as_f64().unwrap_or_default())
                    .map_or(J::Null, J::Number)
            }
            Value::List(l) => J::Array(l.items().iter().map(Value::to_json).collect()),
            Value::Array(a) => J::Array(a.items().iter().map(Value::to_json).collect()),
            Value::Map(m) => J::Object(
                m.entries()
                    .iter()
                    .map(|(k, v)| (k.to_java_string(), v.to_json()))
                    .collect(),
            ),
            other => J::String(other.to_java_string()),
        }
    }
}

/// Java `(long) d` narrowing.
pub(crate) fn java_f2l(d: f64) -> i64 {
    if d.is_nan() { 0 } else { d as i64 }
}

/// Java `(int) d` narrowing.
pub(crate) fn java_f2i(d: f64) -> i32 {
    if d.is_nan() { 0 } else { d as i32 }
}

/// Java `BigInteger#longValue` (low 64 bits).
pub(crate) fn bigint_low_i64(v: &BigInt) -> i64 {
    let (sign, digits) = v.to_u64_digits();
    let low = digits.first().copied().unwrap_or(0);
    let low = if sign == num_bigint::Sign::Minus {
        low.wrapping_neg()
    } else {
        low
    };
    low as i64
}

/// Java `BigInteger#bitLength`.
pub(crate) fn bit_length(v: &BigInt) -> u64 {
    if v.is_negative() {
        let m: BigInt = -v - 1u8;
        m.bits()
    } else if v.is_zero() {
        0
    } else {
        v.bits()
    }
}

/// Java `Double.toString(d)`.
pub fn java_double(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if d == 0.0 {
        return if d.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    java_fp(&format!("{d:e}"), d.abs() >= 1e-3 && d.abs() < 1e7)
}

/// Java `Float.toString(f)`.
pub fn java_float(f: f32) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    java_fp(&format!("{f:e}"), f.abs() >= 1e-3 && f.abs() < 1e7)
}

fn java_fp(sci: &str, plain: bool) -> String {
    let (neg, sci) = match sci.strip_prefix('-') {
        Some(s) => (true, s),
        None => (false, sci),
    };
    let (mant, exp) = sci.split_once('e').unwrap_or((sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let sign = if neg { "-" } else { "" };
    if plain {
        let point = exp + 1;
        let s = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point as usize >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point as usize - digits.len()))
        } else {
            let (a, b) = digits.split_at(point as usize);
            format!("{a}.{b}")
        };
        format!("{sign}{s}")
    } else {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        format!("{sign}{first}.{rest}E{exp}")
    }
}
