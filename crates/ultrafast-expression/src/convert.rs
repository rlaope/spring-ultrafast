//! Type conversion and comparison.
//!
//! Spring: `StandardTypeConverter` over `DefaultConversionService` (the scalar, string,
//! number, array and collection converters) and `StandardTypeComparator`.

use std::cmp::Ordering;
use std::sync::Arc;

use num_bigint::BigInt;
use num_traits::ToPrimitive;

use crate::decimal::BigDecimal;
use crate::error::{ExpressionException, Insert, SpelMessage, SpelResult, eval_err};
use crate::value::{Array, JavaType, List, ListKind, TypeKind, Value, java_f2i, java_f2l};

/// Well-known Java types used as conversion targets.
pub mod types {
    use crate::value::JavaType;

    /// `java.lang.Object`.
    pub fn object() -> JavaType {
        JavaType::class("java.lang.Object")
    }
    /// `java.lang.String`.
    pub fn string() -> JavaType {
        JavaType::class("java.lang.String")
    }
    /// `java.lang.Integer`.
    pub fn integer() -> JavaType {
        JavaType::class("java.lang.Integer")
    }
    /// `java.lang.Long`.
    pub fn long() -> JavaType {
        JavaType::class("java.lang.Long")
    }
    /// `java.lang.Short`.
    pub fn short() -> JavaType {
        JavaType::class("java.lang.Short")
    }
    /// `java.lang.Byte`.
    pub fn byte() -> JavaType {
        JavaType::class("java.lang.Byte")
    }
    /// `java.lang.Double`.
    pub fn double() -> JavaType {
        JavaType::class("java.lang.Double")
    }
    /// `java.lang.Float`.
    pub fn float() -> JavaType {
        JavaType::class("java.lang.Float")
    }
    /// `java.lang.Boolean`.
    pub fn boolean() -> JavaType {
        JavaType::class("java.lang.Boolean")
    }
    /// `java.lang.Character`.
    pub fn character() -> JavaType {
        JavaType::class("java.lang.Character")
    }
    /// `java.math.BigDecimal`.
    pub fn big_decimal() -> JavaType {
        JavaType::class("java.math.BigDecimal")
    }
    /// `java.math.BigInteger`.
    pub fn big_integer() -> JavaType {
        JavaType::class("java.math.BigInteger")
    }
    /// `java.util.List`.
    pub fn list() -> JavaType {
        JavaType::interface("java.util.List")
    }
    /// `java.lang.Class`.
    pub fn class() -> JavaType {
        JavaType::class("java.lang.Class")
    }
    /// A primitive (`int`, `boolean`, ...).
    pub fn primitive(name: &str) -> JavaType {
        JavaType::primitive(name)
    }
    /// `T[]`.
    pub fn array_of(component: &JavaType) -> JavaType {
        JavaType::array_of(component)
    }
}

/// Spring `TypeCode`: primitive type for a lowercase name.
pub(crate) fn primitive_type(name: &str) -> Option<JavaType> {
    matches!(
        name,
        "int" | "long" | "short" | "byte" | "char" | "boolean" | "float" | "double"
    )
    .then(|| JavaType::primitive(name))
}

fn conversion_error(value: &Value, target: &JavaType) -> ExpressionException {
    eval_err(
        0,
        SpelMessage::TYPE_CONVERSION_ERROR,
        vec![
            Insert::from(value.class_name()),
            Insert::from(target.name().to_string()),
        ],
    )
}

/// Default value of a primitive array slot.
pub(crate) fn default_for(component: &JavaType) -> Value {
    if component.kind() != TypeKind::Primitive {
        return Value::Null;
    }
    match component.name() {
        "int" => Value::Int(0),
        "long" => Value::Long(0),
        "short" => Value::Short(0),
        "byte" => Value::Byte(0),
        "char" => Value::Char('\0'),
        "boolean" => Value::Bool(false),
        "float" => Value::Float(0.0),
        "double" => Value::Double(0.0),
        _ => Value::Null,
    }
}

/// Spring `ClassUtils.isAssignableValue` (boxing-aware) plus array covariance.
pub fn is_assignable(value: &Value, target: &JavaType) -> bool {
    if value.is_null() {
        return target.kind() != TypeKind::Primitive;
    }
    let target = target.boxed();
    if let (Value::Array(a), true) = (value, target.is_array()) {
        let Some(tc) = target.component() else {
            return false;
        };
        let ac = a.component();
        if ac == &tc {
            return true;
        }
        if ac.kind() == TypeKind::Primitive || tc.kind() == TypeKind::Primitive {
            return false;
        }
        return tc.name() == "java.lang.Object"
            || (tc.name() == "java.lang.Number" && is_number_class(ac.name()));
    }
    value.is_instance_of(&target)
}

fn is_number_class(name: &str) -> bool {
    matches!(
        name,
        "java.lang.Integer"
            | "java.lang.Long"
            | "java.lang.Short"
            | "java.lang.Byte"
            | "java.lang.Float"
            | "java.lang.Double"
            | "java.math.BigInteger"
            | "java.math.BigDecimal"
            | "java.lang.Number"
    )
}

/// Spring: `DefaultConversionService#convert(source, TypeDescriptor.valueOf(target))`.
pub fn convert(value: &Value, target: &JavaType) -> SpelResult<Value> {
    if value.is_null() {
        if target.kind() == TypeKind::Primitive {
            return Err(conversion_error(value, target));
        }
        return Ok(Value::Null);
    }
    let boxed = target.boxed();
    let name = boxed.name();
    if target.is_array() {
        return convert_to_array(value, target);
    }
    match name {
        "java.lang.Object" => return Ok(value.clone()),
        "java.lang.String" => return Ok(Value::str(value.to_java_string())),
        _ => {}
    }
    if value.class_name() == name {
        return Ok(value.clone());
    }
    if matches!(value, Value::List(_) | Value::Array(_)) && !is_collection_type(name) {
        // CollectionToObjectConverter / ArrayToObjectConverter: first element if exactly one.
        let items = match value {
            Value::List(l) => l.items(),
            Value::Array(a) => a.items(),
            _ => Vec::new(),
        };
        return match items.as_slice() {
            [] => convert(&Value::Null, target),
            [single] => convert(single, target),
            _ => Err(conversion_error(value, target)),
        };
    }
    let converted = match name {
        "java.lang.Integer" => to_number(value, NumKind::Int),
        "java.lang.Long" => to_number(value, NumKind::Long),
        "java.lang.Short" => to_number(value, NumKind::Short),
        "java.lang.Byte" => to_number(value, NumKind::Byte),
        "java.lang.Float" => to_number(value, NumKind::Float),
        "java.lang.Double" => to_number(value, NumKind::Double),
        "java.math.BigInteger" => to_number(value, NumKind::BigInteger),
        "java.math.BigDecimal" => to_number(value, NumKind::BigDecimal),
        "java.lang.Number" if value.is_number() => Some(value.clone()),
        "java.lang.Number" => to_number(value, NumKind::Double),
        "java.lang.Boolean" => to_boolean(value),
        "java.lang.Character" => to_char(value),
        "java.util.List"
        | "java.util.Collection"
        | "java.lang.Iterable"
        | "java.util.ArrayList" => to_list(value, ListKind::ArrayList),
        "java.util.Set" | "java.util.LinkedHashSet" | "java.util.HashSet" => {
            to_list(value, ListKind::LinkedHashSet)
        }
        _ if is_assignable(value, target) => Some(value.clone()),
        _ => None,
    };
    converted.ok_or_else(|| conversion_error(value, target))
}

fn is_collection_type(name: &str) -> bool {
    matches!(
        name,
        "java.util.List"
            | "java.util.Collection"
            | "java.lang.Iterable"
            | "java.util.ArrayList"
            | "java.util.Set"
            | "java.util.LinkedHashSet"
            | "java.util.HashSet"
    )
}

fn to_list(value: &Value, kind: ListKind) -> Option<Value> {
    match value {
        Value::List(l) if l.kind() == kind || !l.is_set() => {
            if kind == ListKind::ArrayList || l.kind() == kind {
                Some(value.clone())
            } else {
                Some(Value::List(List::new(kind, l.items())))
            }
        }
        Value::List(l) => Some(Value::List(List::new(kind, l.items()))),
        Value::Array(a) => Some(Value::List(List::new(kind, a.items()))),
        Value::Str(s) => Some(Value::List(List::new(
            kind,
            split_comma(s).into_iter().map(Value::str).collect(),
        ))),
        other => Some(Value::List(List::new(kind, vec![other.clone()]))),
    }
}

fn split_comma(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    s.split(',').map(|p| p.trim().to_string()).collect()
}

fn convert_to_array(value: &Value, target: &JavaType) -> SpelResult<Value> {
    let Some(component) = target.component() else {
        return Err(conversion_error(value, target));
    };
    let items = match value {
        Value::Array(a) => {
            if a.component() == &component {
                return Ok(value.clone());
            }
            a.items()
        }
        Value::List(l) => l.items(),
        Value::Str(s) => split_comma(s).into_iter().map(Value::str).collect(),
        other => vec![other.clone()],
    };
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        out.push(convert(item, &component)?);
    }
    Ok(Value::Array(Array::new(component, out)))
}

#[derive(Clone, Copy, PartialEq)]
enum NumKind {
    Int,
    Long,
    Short,
    Byte,
    Float,
    Double,
    BigInteger,
    BigDecimal,
}

fn to_number(value: &Value, kind: NumKind) -> Option<Value> {
    match value {
        Value::Str(s) => parse_number(s.trim(), kind),
        Value::Char(c) => number_to(&Value::Int(*c as i32), kind),
        Value::Bool(_) => None,
        v if v.is_number() => number_to(v, kind),
        Value::Object(o) => o
            .as_char_sequence()
            .and_then(|s| parse_number(s.trim(), kind)),
        _ => None,
    }
}

/// Spring `NumberUtils.convertNumberToTargetClass` (with overflow checks).
fn number_to(v: &Value, kind: NumKind) -> Option<Value> {
    let checked_long = || -> Option<i64> {
        match v {
            Value::BigInteger(b) => b.to_i64(),
            Value::BigDecimal(d) => {
                let bi = d.to_bigint();
                bi.to_i64()
            }
            other => other.long_value(),
        }
    };
    Some(match kind {
        NumKind::Int => {
            let l = checked_long()?;
            if l < i64::from(i32::MIN) || l > i64::from(i32::MAX) {
                return None;
            }
            Value::Int(v.int_value()?)
        }
        NumKind::Long => Value::Long(checked_long()?),
        NumKind::Short => {
            let l = checked_long()?;
            if l < i64::from(i16::MIN) || l > i64::from(i16::MAX) {
                return None;
            }
            Value::Short(l as i16)
        }
        NumKind::Byte => {
            let l = checked_long()?;
            if l < i64::from(i8::MIN) || l > i64::from(i8::MAX) {
                return None;
            }
            Value::Byte(l as i8)
        }
        NumKind::Float => Value::Float(v.float_value()?),
        NumKind::Double => Value::Double(v.as_f64()?),
        NumKind::BigInteger => Value::BigInteger(Arc::new(v.to_big_integer()?)),
        NumKind::BigDecimal => Value::BigDecimal(Arc::new(v.to_big_decimal()?)),
    })
}

/// Spring `NumberUtils.parseNumber` (decimal, `0x`/`#` hex for integral types).
fn parse_number(s: &str, kind: NumKind) -> Option<Value> {
    let hex = |s: &str| -> Option<BigInt> {
        let (neg, body) = match s.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, s),
        };
        let digits = body
            .strip_prefix("0x")
            .or_else(|| body.strip_prefix("0X"))
            .or_else(|| body.strip_prefix('#'))?;
        let v = BigInt::parse_bytes(digits.as_bytes(), 16)?;
        Some(if neg { -v } else { v })
    };
    let java_int = |s: &str| -> Option<BigInt> {
        if let Some(h) = hex(s) {
            return Some(h);
        }
        let body = s.strip_prefix('+').unwrap_or(s);
        if body.is_empty()
            || !body
                .trim_start_matches('-')
                .bytes()
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        body.parse().ok()
    };
    Some(match kind {
        NumKind::Int => Value::Int(java_int(s)?.to_i32()?),
        NumKind::Long => Value::Long(java_int(s)?.to_i64()?),
        NumKind::Short => Value::Short(java_int(s)?.to_i16()?),
        NumKind::Byte => Value::Byte(java_int(s)?.to_i8()?),
        NumKind::BigInteger => Value::BigInteger(Arc::new(java_int(s)?)),
        NumKind::Float => Value::Float(parse_java_float(s)? as f32),
        NumKind::Double => Value::Double(parse_java_float(s)?),
        NumKind::BigDecimal => Value::BigDecimal(Arc::new(BigDecimal::parse(s)?)),
    })
}

fn parse_java_float(s: &str) -> Option<f64> {
    let t = s.strip_suffix(['d', 'D', 'f', 'F']).unwrap_or(s);
    if t.is_empty() || t.contains(['_', ' ']) {
        return None;
    }
    match t {
        "NaN" => Some(f64::NAN),
        "Infinity" | "+Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        _ if t
            .bytes()
            .any(|b| b.is_ascii_alphabetic() && b != b'e' && b != b'E') =>
        {
            None
        }
        _ => t.parse().ok(),
    }
}

fn to_boolean(value: &Value) -> Option<Value> {
    match value {
        Value::Bool(_) => Some(value.clone()),
        Value::Str(s) => {
            let t = s.trim().to_ascii_lowercase();
            match t.as_str() {
                "" => Some(Value::Null),
                "true" | "on" | "yes" | "1" => Some(Value::Bool(true)),
                "false" | "off" | "no" | "0" => Some(Value::Bool(false)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn to_char(value: &Value) -> Option<Value> {
    match value {
        Value::Char(_) => Some(value.clone()),
        Value::Str(s) => {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (None, _) => Some(Value::Null),
                (Some(c), None) => Some(Value::Char(c)),
                _ => None,
            }
        }
        v if v.is_number() => {
            let code = v.long_value()? as i16 as u16;
            char::from_u32(u32::from(code)).map(Value::Char)
        }
        _ => None,
    }
}

/// Spring `ExpressionUtils.toInt` via the standard conversion.
pub(crate) fn to_int(value: &Value) -> SpelResult<i32> {
    match convert(value, &types::integer())? {
        Value::Int(i) => Ok(i),
        _ => Err(conversion_error(value, &types::integer())),
    }
}

/// Numeric class used for binary promotion (Spring's `instanceof` cascade).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NumClass {
    BigDecimal,
    Double,
    Float,
    BigInteger,
    Long,
    Int,
    Short,
    Byte,
}

fn num_class(v: &Value) -> Option<NumClass> {
    Some(match v {
        Value::BigDecimal(_) => NumClass::BigDecimal,
        Value::Double(_) => NumClass::Double,
        Value::Float(_) => NumClass::Float,
        Value::BigInteger(_) => NumClass::BigInteger,
        Value::Long(_) => NumClass::Long,
        Value::Int(_) => NumClass::Int,
        Value::Short(_) => NumClass::Short,
        Value::Byte(_) => NumClass::Byte,
        _ => return None,
    })
}

/// Spring's promotion order: BigDecimal, Double, Float, BigInteger, Long, Integer, Short, Byte.
pub(crate) fn promote(a: &Value, b: &Value) -> Option<NumClass> {
    let (x, y) = (num_class(a)?, num_class(b)?);
    Some(if x == NumClass::BigDecimal || y == NumClass::BigDecimal {
        NumClass::BigDecimal
    } else if x == NumClass::Double || y == NumClass::Double {
        NumClass::Double
    } else if x == NumClass::Float || y == NumClass::Float {
        NumClass::Float
    } else if x == NumClass::BigInteger || y == NumClass::BigInteger {
        NumClass::BigInteger
    } else if x == NumClass::Long || y == NumClass::Long {
        NumClass::Long
    } else if x == NumClass::Int || y == NumClass::Int {
        NumClass::Int
    } else if x == NumClass::Short || y == NumClass::Short {
        NumClass::Short
    } else {
        NumClass::Byte
    })
}

/// Compares two numbers with Spring's promotion rules.
pub(crate) fn compare_numbers(a: &Value, b: &Value) -> Option<Ordering> {
    Some(match promote(a, b)? {
        NumClass::BigDecimal => a.to_big_decimal()?.compare(&b.to_big_decimal()?),
        NumClass::Double => a.as_f64()?.total_cmp_java(b.as_f64()?),
        NumClass::Float => f64::from(a.float_value()?).total_cmp_java(f64::from(b.float_value()?)),
        NumClass::BigInteger => a.to_big_integer()?.cmp(&b.to_big_integer()?),
        _ => a.long_value()?.cmp(&b.long_value()?),
    })
}

/// Numeric `==` with promotion (Spring `Operator.equalityCheck`).
pub(crate) fn numbers_equal(a: &Value, b: &Value) -> Option<bool> {
    Some(match promote(a, b)? {
        NumClass::BigDecimal => {
            a.to_big_decimal()?.compare(&b.to_big_decimal()?) == Ordering::Equal
        }
        NumClass::Double => a.as_f64()? == b.as_f64()?,
        NumClass::Float => a.float_value()? == b.float_value()?,
        NumClass::BigInteger => a.to_big_integer()? == b.to_big_integer()?,
        _ => a.long_value()? == b.long_value()?,
    })
}

trait JavaCompare {
    fn total_cmp_java(self, other: f64) -> Ordering;
}

impl JavaCompare for f64 {
    /// Java `Double.compare`.
    fn total_cmp_java(self, other: f64) -> Ordering {
        if self < other {
            Ordering::Less
        } else if self > other {
            Ordering::Greater
        } else {
            let (a, b) = (java_canonical_bits(self), java_canonical_bits(other));
            a.cmp(&b)
        }
    }
}

fn java_canonical_bits(d: f64) -> i64 {
    if d.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        d.to_bits() as i64
    }
}

/// Spring `StandardTypeComparator#canCompare`.
pub(crate) fn can_compare(a: &Value, b: &Value) -> bool {
    if a.is_null() || b.is_null() {
        return true;
    }
    if a.is_number() && b.is_number() {
        return true;
    }
    compare_values(a, b).is_ok()
}

/// Spring `StandardTypeComparator#compare` (errors with `NOT_COMPARABLE`).
pub fn compare_values(a: &Value, b: &Value) -> SpelResult<Ordering> {
    match (a, b) {
        (Value::Null, Value::Null) => return Ok(Ordering::Equal),
        (Value::Null, _) => return Ok(Ordering::Less),
        (_, Value::Null) => return Ok(Ordering::Greater),
        _ => {}
    }
    if let Some(o) = compare_numbers(a, b) {
        return Ok(o);
    }
    let ord = match (a, b) {
        (Value::Str(x), Value::Str(y)) => Some(java_string_cmp(x, y)),
        (Value::Bool(x), Value::Bool(y)) => Some(x.cmp(y)),
        (Value::Char(x), Value::Char(y)) => Some(x.cmp(y)),
        (Value::Object(o), other) => o.compare_to(other),
        _ => None,
    };
    ord.ok_or_else(|| {
        eval_err(
            0,
            SpelMessage::NOT_COMPARABLE,
            vec![
                Insert::from(format!("class {}", a.class_name())),
                Insert::from(format!("class {}", b.class_name())),
            ],
        )
    })
}

/// Java `String#compareTo` (UTF-16 code unit order).
pub(crate) fn java_string_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Java `(int) number` narrowing helpers re-exported for the evaluator.
pub(crate) fn narrow_i32(d: f64) -> i32 {
    java_f2i(d)
}

pub(crate) fn narrow_i64(d: f64) -> i64 {
    java_f2l(d)
}
