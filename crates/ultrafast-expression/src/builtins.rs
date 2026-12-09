//! Built-in members of standard values and the standard type table.
//!
//! Spring reaches these through reflection on `java.lang.String`, `java.util.List`, ... Here
//! the commonly used members are implemented directly (no reflection).

use std::any::Any;
use std::sync::Arc;

use num_bigint::BigInt;

use crate::context::{EvaluationContext, TypeEntry, TypeRegistry};
use crate::convert::{self, types};
use crate::decimal::BigDecimal;
use crate::error::{ExpressionException, SpelResult};
use crate::value::{JavaType, List, ListKind, Map, MapKind, SpelObject, TypeKind, Value};

/// `java.util.Map.Entry` exposed to selection/projection (`key`, `value`).
pub struct MapEntry {
    key: Value,
    value: Value,
}

impl SpelObject for MapEntry {
    fn type_name(&self) -> &str {
        "java.util.LinkedHashMap$Entry"
    }
    fn is_instance_of(&self, t: &str) -> bool {
        t == "java.util.Map$Entry" || t == "java.lang.Object"
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        match name {
            "key" => Some(self.key.clone()),
            "value" => Some(self.value.clone()),
            _ => None,
        }
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
        match (name, args.len()) {
            ("getKey", 0) => Some(Ok(self.key.clone())),
            ("getValue", 0) => Some(Ok(self.value.clone())),
            _ => None,
        }
    }
    fn to_java_string(&self) -> String {
        format!(
            "{}={}",
            self.key.to_java_string(),
            self.value.to_java_string()
        )
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) fn map_entry(key: Value, value: Value) -> Value {
    Value::Object(Arc::new(MapEntry { key, value }))
}

/// `java.lang.StringBuilder` (a mutable `CharSequence`).
pub struct StringBuilder(parking_lot::Mutex<String>);

impl SpelObject for StringBuilder {
    fn type_name(&self) -> &str {
        "java.lang.StringBuilder"
    }
    fn is_instance_of(&self, t: &str) -> bool {
        matches!(
            t,
            "java.lang.StringBuilder" | "java.lang.CharSequence" | "java.lang.Object"
        )
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
        match (name, args) {
            ("append", [v]) => {
                self.0.lock().push_str(&v.to_java_string());
                Some(Ok(Value::Null))
            }
            ("length", []) => Some(Ok(Value::Int(self.0.lock().encode_utf16().count() as i32))),
            ("toString", []) => Some(Ok(Value::str(self.0.lock().as_str()))),
            _ => None,
        }
    }
    fn compare_to(&self, other: &Value) -> Option<std::cmp::Ordering> {
        let o = other.as_char_sequence()?;
        Some(convert::java_string_cmp(&self.0.lock(), &o))
    }
    fn as_char_sequence(&self) -> Option<String> {
        Some(self.0.lock().clone())
    }
    fn to_java_string(&self) -> String {
        self.0.lock().clone()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn arg_int(v: &Value) -> Option<i32> {
    convert::convert(v, &types::integer())
        .ok()
        .and_then(|v| match v {
            Value::Int(i) => Some(i),
            _ => None,
        })
}

fn arg_str(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        other => Some(
            other
                .as_char_sequence()
                .unwrap_or_else(|| other.to_java_string()),
        ),
    }
}

fn ok(v: impl Into<Value>) -> Option<SpelResult<Value>> {
    Some(Ok(v.into()))
}

fn capitalize(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Property read on a built-in or user value. `None` = not readable.
pub(crate) fn read_property(
    ctx: &EvaluationContext,
    target: &Value,
    name: &str,
) -> Option<SpelResult<Value>> {
    match target {
        Value::Null => return None,
        Value::Object(o) => {
            if let Some(result) = o.read_property_result(name) {
                return Some(result);
            }
        }
        Value::Array(a) if name == "length" => return ok(Value::Int(a.len() as i32)),
        Value::Type(t) => {
            if let Some(entry) = ctx.type_entry(t)
                && let Some(v) = entry.static_field.as_ref().and_then(|f| f(name))
            {
                return Some(Ok(v));
            }
        }
        _ => {}
    }
    if name == "class" {
        return target.java_class().map(|c| Ok(Value::Type(c)));
    }
    // JavaBeans getter, `is` getter, then record-style accessor (Spring 6.x).
    for candidate in [
        format!("get{}", capitalize(name)),
        format!("is{}", capitalize(name)),
        name.to_string(),
    ] {
        if let Some(r) = invoke_method(ctx, target, &candidate, &[]) {
            if candidate.starts_with("is") && !matches!(r, Ok(Value::Bool(_)) | Err(_)) {
                continue;
            }
            return Some(r);
        }
    }
    None
}

/// Method call on a built-in or user value. `None` = no such method.
pub(crate) fn invoke_method(
    ctx: &EvaluationContext,
    target: &Value,
    name: &str,
    args: &[Value],
) -> Option<SpelResult<Value>> {
    if !ctx.method_invocation_enabled() {
        return None;
    }
    let r = match target {
        Value::Object(o) => o.invoke(name, args),
        Value::Str(s) => string_method(s, name, args),
        Value::List(l) => list_method(l, name, args),
        Value::Map(m) => map_method(m, name, args),
        Value::Array(_) => None,
        Value::Type(t) => {
            let entry = ctx.type_entry(t);
            if let Some(r) =
                entry.and_then(|e| e.static_method.as_ref().and_then(|f| f(name, args)))
            {
                return Some(r);
            }
            class_method(t, name, args)
        }
        v if v.is_number() => number_method(v, name, args),
        Value::Bool(b) => match (name, args.len()) {
            ("booleanValue", 0) => ok(*b),
            _ => None,
        },
        Value::Char(c) => match (name, args.len()) {
            ("charValue", 0) => ok(*c),
            _ => None,
        },
        _ => None,
    };
    r.or_else(|| object_method(target, name, args))
}

fn object_method(target: &Value, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    match (name, args) {
        ("toString", []) => ok(target.to_java_string()),
        ("equals", [o]) => ok(target.java_equals(o)),
        ("getClass", []) => target.java_class().map(|c| Ok(Value::Type(c))),
        ("compareTo", [o]) => {
            Some(convert::compare_values(target, o).map(|ord| Value::Int(ord as i32)))
        }
        _ => None,
    }
}

fn class_method(t: &JavaType, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    match (name, args.len()) {
        ("getName", 0) => ok(t.name()),
        ("getSimpleName", 0) => ok(t.simple_name()),
        ("isArray", 0) => ok(t.is_array()),
        ("isPrimitive", 0) => ok(t.kind() == TypeKind::Primitive),
        ("isInterface", 0) => ok(t.kind() == TypeKind::Interface),
        _ => None,
    }
}

fn string_method(s: &str, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let from_units = |u: &[u16]| Value::str(String::from_utf16_lossy(u));
    let oob = || ExpressionException::new("StringIndexOutOfBoundsException");
    match (name, args) {
        ("length", []) => ok(Value::Int(units.len() as i32)),
        ("isEmpty", []) => ok(s.is_empty()),
        ("isBlank", []) => ok(s.trim().is_empty()),
        ("toUpperCase", []) => ok(s.to_uppercase()),
        ("toLowerCase", []) => ok(s.to_lowercase()),
        ("trim", []) | ("strip", []) => ok(s.trim()),
        ("toString", []) | ("intern", []) => ok(s),
        ("hashCode", []) => {
            let h = units
                .iter()
                .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)));
            ok(Value::Int(h))
        }
        ("charAt", [i]) => {
            let i = arg_int(i)?;
            Some(
                usize::try_from(i)
                    .ok()
                    .and_then(|i| units.get(i))
                    .map(|c| Value::Char(char::from_u32(u32::from(*c)).unwrap_or('\u{FFFD}')))
                    .ok_or_else(oob),
            )
        }
        ("substring", [b]) => {
            let b = arg_int(b)?;
            Some(match usize::try_from(b) {
                Ok(b) if b <= units.len() => Ok(from_units(&units[b..])),
                _ => Err(oob()),
            })
        }
        ("substring", [b, e]) => {
            let (b, e) = (arg_int(b)?, arg_int(e)?);
            Some(match (usize::try_from(b), usize::try_from(e)) {
                (Ok(b), Ok(e)) if b <= e && e <= units.len() => Ok(from_units(&units[b..e])),
                _ => Err(oob()),
            })
        }
        ("startsWith", [p]) => ok(s.starts_with(arg_str(p)?.as_str())),
        ("endsWith", [p]) => ok(s.ends_with(arg_str(p)?.as_str())),
        ("contains", [p]) => ok(s.contains(arg_str(p)?.as_str())),
        ("indexOf", [p]) => {
            let p = arg_str(p)?;
            ok(Value::Int(
                s.find(&p)
                    .map_or(-1, |i| s[..i].encode_utf16().count() as i32),
            ))
        }
        ("lastIndexOf", [p]) => {
            let p = arg_str(p)?;
            ok(Value::Int(
                s.rfind(&p)
                    .map_or(-1, |i| s[..i].encode_utf16().count() as i32),
            ))
        }
        ("concat", [p]) => ok(format!("{s}{}", arg_str(p)?)),
        ("replace", [a, b]) => ok(s.replace(arg_str(a)?.as_str(), arg_str(b)?.as_str())),
        ("repeat", [n]) => {
            let n = arg_int(n)?;
            Some(
                usize::try_from(n)
                    .map(|n| Value::str(s.repeat(n)))
                    .map_err(|_| oob()),
            )
        }
        ("equals", [o]) => ok(matches!(o, Value::Str(x) if &**x == s)),
        ("equalsIgnoreCase", [o]) => ok(o
            .as_str()
            .is_some_and(|x| x.to_lowercase() == s.to_lowercase())),
        ("compareTo", [o]) => {
            let o = arg_str(o)?;
            let diff = units
                .iter()
                .zip(o.encode_utf16())
                .find(|(a, b)| **a != *b)
                .map(|(a, b)| i32::from(*a) - i32::from(b))
                .unwrap_or(units.len() as i32 - o.encode_utf16().count() as i32);
            ok(Value::Int(diff))
        }
        ("split", [sep]) => {
            let sep = arg_str(sep)?;
            let parts: Vec<Value> = s.split(sep.as_str()).map(Value::str).collect();
            ok(Value::array(types::string(), parts))
        }
        ("toCharArray", []) => ok(Value::array(
            JavaType::primitive("char"),
            s.chars().map(Value::Char).collect(),
        )),
        ("getBytes", []) => ok(Value::array(
            JavaType::primitive("byte"),
            s.bytes().map(|b| Value::Byte(b as i8)).collect(),
        )),
        _ => None,
    }
}

fn list_method(l: &List, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    let items = || l.items();
    match (name, args) {
        ("size", []) => ok(Value::Int(l.len() as i32)),
        ("isEmpty", []) => ok(l.is_empty()),
        ("contains", [v]) => ok(items().iter().any(|x| x.java_equals(v))),
        ("indexOf", [v]) if !l.is_set() => ok(Value::Int(
            items()
                .iter()
                .position(|x| x.java_equals(v))
                .map_or(-1, |i| i as i32),
        )),
        ("get", [i]) if !l.is_set() => {
            let i = arg_int(i)?;
            Some(
                usize::try_from(i)
                    .ok()
                    .and_then(|i| l.get(i))
                    .ok_or_else(|| ExpressionException::new("IndexOutOfBoundsException")),
            )
        }
        ("add", [v]) => Some(l.add(v.clone()).map(Value::Bool)),
        ("addAll", [other]) => {
            let more = match other {
                Value::List(o) => o.items(),
                Value::Array(a) => a.items(),
                _ => return None,
            };
            let mut changed = false;
            for v in more {
                match l.add(v) {
                    Ok(c) => changed |= c,
                    Err(e) => return Some(Err(e)),
                }
            }
            ok(changed)
        }
        ("stream", []) | ("toList", []) => ok(Value::list(items())),
        _ => None,
    }
}

fn map_method(m: &Map, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    match (name, args) {
        ("size", []) => ok(Value::Int(m.len() as i32)),
        ("isEmpty", []) => ok(m.is_empty()),
        ("get", [k]) => ok(m.get(k).unwrap_or_default()),
        ("containsKey", [k]) => ok(m.contains_key(k)),
        ("containsValue", [v]) => ok(m.entries().iter().any(|(_, x)| x.java_equals(v))),
        ("keySet", []) => ok(Value::List(List::new(
            ListKind::LinkedHashSet,
            m.entries().into_iter().map(|(k, _)| k).collect(),
        ))),
        ("values", []) => ok(Value::list(
            m.entries().into_iter().map(|(_, v)| v).collect(),
        )),
        ("entrySet", []) => ok(Value::List(List::new(
            ListKind::LinkedHashSet,
            m.entries()
                .into_iter()
                .map(|(k, v)| map_entry(k, v))
                .collect(),
        ))),
        ("put", [k, v]) => Some(m.put(k.clone(), v.clone()).map(Value::from)),
        ("putAll", [Value::Map(o)]) => {
            for (k, v) in o.entries() {
                if let Err(e) = m.put(k, v) {
                    return Some(Err(e));
                }
            }
            ok(Value::Null)
        }
        _ => None,
    }
}

fn number_method(v: &Value, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
    if !args.is_empty() {
        return None;
    }
    match name {
        "intValue" => ok(Value::Int(v.int_value()?)),
        "longValue" => ok(Value::Long(v.long_value()?)),
        "shortValue" => ok(Value::Short(v.long_value()? as i16)),
        "byteValue" => ok(Value::Byte(v.long_value()? as i8)),
        "doubleValue" => ok(Value::Double(v.as_f64()?)),
        "floatValue" => ok(Value::Float(v.float_value()?)),
        "hashCode" => ok(Value::Int(v.int_value()?)),
        _ => None,
    }
}

fn number_ctor(
    target: &'static str,
) -> impl Fn(&[Value]) -> Option<SpelResult<Value>> + Send + Sync {
    move |args: &[Value]| match args {
        [v] => Some(convert::convert(v, &JavaType::class(target))),
        _ => None,
    }
}

fn value_of(
    target: &'static str,
) -> impl Fn(&str, &[Value]) -> Option<SpelResult<Value>> + Send + Sync {
    move |name: &str, args: &[Value]| match (name, args) {
        ("valueOf", [v]) | ("parse", [v]) => Some(convert::convert(v, &JavaType::class(target))),
        (n, [v]) if n.starts_with("parse") => Some(convert::convert(v, &JavaType::class(target))),
        ("toString", [v]) => ok(v.to_java_string()),
        _ => None,
    }
}

/// Registers `java.lang`, `java.util` and `java.math` types used by expressions.
pub(crate) fn register_standard_types(r: &mut TypeRegistry) {
    r.register(
        TypeEntry::new(types::string())
            .constructor(|args| match args {
                [] => ok(""),
                [Value::Array(a)] if a.component().name() == "char" => ok(a
                    .items()
                    .iter()
                    .map(Value::to_java_string)
                    .collect::<String>()),
                [v @ (Value::Str(_) | Value::Object(_))] => ok(arg_str(v)?),
                _ => Some(Err(ExpressionException::new(
                    "no matching String constructor",
                ))),
            })
            .static_methods(|name, args| match (name, args) {
                ("valueOf", [v]) => ok(v.to_java_string()),
                ("join", [sep, rest @ ..]) => {
                    let sep = arg_str(sep)?;
                    let parts: Vec<String> = match rest {
                        [Value::List(l)] => l.items().iter().map(Value::to_java_string).collect(),
                        other => other.iter().map(Value::to_java_string).collect(),
                    };
                    ok(parts.join(&sep))
                }
                _ => None,
            }),
    );
    let int_fields = |name: &str| match name {
        "MAX_VALUE" => Some(Value::Int(i32::MAX)),
        "MIN_VALUE" => Some(Value::Int(i32::MIN)),
        _ => None,
    };
    r.register(
        TypeEntry::new(types::integer())
            .constructor(number_ctor("java.lang.Integer"))
            .static_methods(value_of("java.lang.Integer"))
            .static_fields(int_fields),
    );
    r.register(
        TypeEntry::new(types::long())
            .constructor(number_ctor("java.lang.Long"))
            .static_methods(value_of("java.lang.Long"))
            .static_fields(|name| match name {
                "MAX_VALUE" => Some(Value::Long(i64::MAX)),
                "MIN_VALUE" => Some(Value::Long(i64::MIN)),
                _ => None,
            }),
    );
    for (ty, name) in [
        (types::short(), "java.lang.Short"),
        (types::byte(), "java.lang.Byte"),
        (types::float(), "java.lang.Float"),
        (types::double(), "java.lang.Double"),
    ] {
        r.register(
            TypeEntry::new(ty)
                .constructor(number_ctor(name))
                .static_methods(value_of(name)),
        );
    }
    r.register(TypeEntry::new(types::boolean()).static_methods(value_of("java.lang.Boolean")));
    r.register(
        TypeEntry::new(types::character()).static_methods(|name, args| {
            let c = match args {
                [Value::Char(c)] => *c,
                _ => return None,
            };
            match name {
                "isUpperCase" => ok(c.is_uppercase()),
                "isLowerCase" => ok(c.is_lowercase()),
                "isDigit" => ok(c.is_ascii_digit()),
                "isLetter" => ok(c.is_alphabetic()),
                "toUpperCase" => ok(c.to_uppercase().next().unwrap_or(c)),
                "toLowerCase" => ok(c.to_lowercase().next().unwrap_or(c)),
                "valueOf" => ok(c),
                _ => None,
            }
        }),
    );
    r.register(
        TypeEntry::new(JavaType::class("java.lang.Object")).constructor(|args| {
            args.is_empty().then(|| {
                Err(ExpressionException::new(
                    "java.lang.Object has no SpEL value",
                ))
            })
        }),
    );
    r.register(TypeEntry::new(JavaType::class("java.lang.Number")));
    r.register(TypeEntry::new(JavaType::interface(
        "java.lang.CharSequence",
    )));
    r.register(TypeEntry::new(JavaType::interface("java.lang.Comparable")));
    r.register(
        TypeEntry::new(JavaType::class("java.lang.Math")).static_methods(|name, args| {
            let num = |i: usize| args.get(i).and_then(Value::as_f64);
            match (name, args.len()) {
                ("random", 0) => {
                    let nanos = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(1, |d| d.subsec_nanos());
                    ok(f64::from(nanos % 1_000_000 + 1) / 1_000_001.0)
                }
                ("abs", 1) => Some(Ok(match &args[0] {
                    Value::Int(i) => Value::Int(i.wrapping_abs()),
                    Value::Long(l) => Value::Long(l.wrapping_abs()),
                    other => Value::Double(other.as_f64().unwrap_or(f64::NAN).abs()),
                })),
                ("sqrt", 1) => ok(num(0)?.sqrt()),
                ("pow", 2) => ok(num(0)?.powf(num(1)?)),
                ("max", 2) | ("min", 2) => {
                    let pick_max = name == "max";
                    Some(Ok(match (&args[0], &args[1]) {
                        (Value::Int(a), Value::Int(b)) => {
                            Value::Int(if pick_max { *a.max(b) } else { *a.min(b) })
                        }
                        (Value::Long(_) | Value::Int(_), Value::Long(_) | Value::Int(_)) => {
                            let (a, b) = (args[0].long_value()?, args[1].long_value()?);
                            Value::Long(if pick_max { a.max(b) } else { a.min(b) })
                        }
                        _ => {
                            let (a, b) = (num(0)?, num(1)?);
                            Value::Double(if pick_max { a.max(b) } else { a.min(b) })
                        }
                    }))
                }
                _ => None,
            }
        }),
    );
    r.register(
        TypeEntry::new(types::big_decimal())
            .constructor(|args| match args {
                [v] => Some(match v {
                    Value::Str(s) => BigDecimal::parse(s)
                        .map(Value::from)
                        .ok_or_else(|| ExpressionException::new("NumberFormatException")),
                    other => convert::convert(other, &types::big_decimal()),
                }),
                _ => None,
            })
            .static_methods(|name, args| match (name, args) {
                ("valueOf", [v]) => Some(convert::convert(v, &types::big_decimal())),
                _ => None,
            })
            .static_fields(|n| match n {
                "ONE" => Some(Value::from(BigDecimal::from_i64(1))),
                "ZERO" => Some(Value::from(BigDecimal::from_i64(0))),
                "TEN" => Some(Value::from(BigDecimal::from_i64(10))),
                _ => None,
            }),
    );
    r.register(
        TypeEntry::new(types::big_integer())
            .constructor(|args| match args {
                [Value::Str(s)] => Some(
                    s.parse::<BigInt>()
                        .map(Value::from)
                        .map_err(|_| ExpressionException::new("NumberFormatException")),
                ),
                _ => None,
            })
            .static_methods(|name, args| match (name, args) {
                ("valueOf", [v]) => Some(convert::convert(v, &types::big_integer())),
                _ => None,
            }),
    );
    let list_statics = |name: &str, args: &[Value]| match name {
        "of" => ok(Value::List(List::new(ListKind::Immutable, args.to_vec()))),
        _ => None,
    };
    r.register(TypeEntry::new(types::list()).static_methods(list_statics));
    r.register(TypeEntry::new(JavaType::interface("java.util.Collection")));
    r.register(TypeEntry::new(JavaType::interface("java.util.Set")));
    r.register(TypeEntry::new(JavaType::interface("java.util.Map")));
    r.register(
        TypeEntry::new(JavaType::class("java.util.ArrayList")).constructor(|args| match args {
            [] => ok(Value::list(Vec::new())),
            [Value::List(l)] => ok(Value::list(l.items())),
            [n] if n.is_number() => {
                let n = n.int_value()?;
                if !(0..=1 << 24).contains(&n) {
                    return Some(Err(ExpressionException::new("OutOfMemoryError")));
                }
                ok(Value::list(Vec::with_capacity(n as usize)))
            }
            _ => None,
        }),
    );
    for (name, kind) in [
        ("java.util.HashSet", ListKind::HashSet),
        ("java.util.LinkedHashSet", ListKind::LinkedHashSet),
    ] {
        r.register(
            TypeEntry::new(JavaType::class(name)).constructor(move |args| match args {
                [] => ok(Value::List(List::new(kind, Vec::new()))),
                _ => None,
            }),
        );
    }
    for (name, kind) in [
        ("java.util.HashMap", MapKind::HashMap),
        ("java.util.LinkedHashMap", MapKind::LinkedHashMap),
        ("java.util.TreeMap", MapKind::TreeMap),
    ] {
        r.register(
            TypeEntry::new(JavaType::class(name)).constructor(move |args| match args {
                [] => ok(Value::Map(Map::new(kind, Vec::new()))),
                _ => None,
            }),
        );
    }
    r.register(
        TypeEntry::new(JavaType::class("java.lang.StringBuilder")).constructor(|args| {
            let init = match args {
                [] => String::new(),
                [v] => arg_str(v)?,
                _ => return None,
            };
            ok(Value::Object(Arc::new(StringBuilder(
                parking_lot::Mutex::new(init),
            ))))
        }),
    );
}
