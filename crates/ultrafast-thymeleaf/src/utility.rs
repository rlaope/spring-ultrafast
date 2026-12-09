use crate::{Binding, MessageLookup, SpelObject, Value, text};
use chrono::{NaiveDate, NaiveDateTime};
use std::sync::Arc;
use ultrafast_expression::{ExpressionException, SpelResult};

#[derive(Clone)]
pub(crate) enum Utility {
    Dates,
    Temporals,
    Strings,
    Numbers,
    Lists,
    Fields(Binding, Arc<MessageLookup>, String),
    Messages(Arc<MessageLookup>, String),
}
pub(crate) fn supported_method(name: &str) -> bool {
    matches!(
        name,
        "format"
            | "formatISO"
            | "sequence"
            | "formatInteger"
            | "listJoin"
            | "arrayJoin"
            | "setJoin"
            | "concat"
            | "defaultString"
            | "toUpperCase"
            | "toLowerCase"
            | "trim"
            | "length"
            | "equals"
            | "equalsIgnoreCase"
            | "contains"
            | "startsWith"
            | "endsWith"
            | "size"
            | "isEmpty"
            | "sort"
            | "hasErrors"
            | "hasAnyErrors"
            | "hasGlobalErrors"
            | "errors"
            | "allErrors"
            | "globalErrors"
            | "msg"
            | "msgOrNull"
            | "toString"
    )
}
fn error(message: impl Into<String>) -> ExpressionException {
    ExpressionException::new(message)
}

pub(crate) fn items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(l) => Some(l.items()),
        Value::Array(a) => Some(a.items()),
        _ => None,
    }
}
fn collected(v: &Value) -> SpelResult<Vec<Value>> {
    items(v).ok_or_else(|| error("expected a collection"))
}

pub(crate) fn message(
    lookup: &MessageLookup,
    locale: &str,
    key: &str,
    args: &[String],
) -> Option<String> {
    lookup(key, locale, args)
}
pub(crate) fn absent_message(locale: &str, key: &str) -> String {
    if locale.is_empty() {
        format!("??{key}??")
    } else {
        format!("??{key}_{}??", locale.replace('-', "_"))
    }
}

impl SpelObject for Utility {
    fn type_name(&self) -> &str {
        "org.thymeleaf.expression.Utility"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
        Some(self.call(name, args))
    }
}
impl Utility {
    fn call(&self, name: &str, args: &[Value]) -> SpelResult<Value> {
        let output = match (self, name, args) {
            (Self::Numbers, "sequence", [from, to]) => return sequence(from, to, None),
            (Self::Numbers, "sequence", [from, to, step]) => return sequence(from, to, Some(step)),
            (Self::Numbers, "formatInteger", [n, digits]) => {
                let n = n
                    .as_i64()
                    .ok_or_else(|| error("formatInteger requires an integer"))?;
                let width = digits
                    .as_i64()
                    .filter(|v| (0..=256).contains(v))
                    .ok_or_else(|| error("invalid minimum integer digits"))?
                    as usize;
                format!(
                    "{}{number:0width$}",
                    if n < 0 { "-" } else { "" },
                    number = n.unsigned_abs()
                )
            }
            (Self::Dates | Self::Temporals, "format", [v, pattern]) => {
                return format_date(v, &text(pattern));
            }
            (Self::Dates | Self::Temporals, "formatISO", [v]) => {
                return format_date(v, "yyyy-MM-dd");
            }
            (Self::Strings, "listJoin" | "arrayJoin" | "setJoin", [v, sep]) => collected(v)?
                .iter()
                .map(Value::to_java_string)
                .collect::<Vec<_>>()
                .join(&text(sep)),
            (Self::Strings, "concat", _) => args.iter().map(text).collect::<String>(),
            (Self::Strings, "defaultString", [s, fallback]) => {
                return Ok(if s.is_null() || text(s).trim().is_empty() {
                    fallback.clone()
                } else {
                    s.clone()
                });
            }
            (Self::Strings, "toUpperCase", [s]) => text(s).to_uppercase(),
            (Self::Strings, "toLowerCase", [s]) => text(s).to_lowercase(),
            (Self::Strings, "trim", [s]) => text(s).trim().to_owned(),
            (Self::Strings, "length", [s]) => {
                return Ok(Value::Int(text(s).encode_utf16().count() as i32));
            }
            (Self::Strings, "equals", [a, b]) => return Ok(Value::Bool(a.java_equals(b))),
            (Self::Strings, "equalsIgnoreCase", [a, b]) => {
                return Ok(Value::Bool(
                    text(a).to_lowercase() == text(b).to_lowercase(),
                ));
            }
            (Self::Strings, "contains", [a, b]) => {
                return Ok(Value::Bool(text(a).contains(&text(b))));
            }
            (Self::Strings, "startsWith", [a, b]) => {
                return Ok(Value::Bool(text(a).starts_with(&text(b))));
            }
            (Self::Strings, "endsWith", [a, b]) => {
                return Ok(Value::Bool(text(a).ends_with(&text(b))));
            }
            (Self::Strings, "isEmpty", [a]) => {
                return Ok(Value::Bool(a.is_null() || text(a).trim().is_empty()));
            }
            (Self::Lists, "size", [v]) => return Ok(Value::Int(collected(v)?.len() as i32)),
            (Self::Lists, "isEmpty", [v]) => {
                return Ok(Value::Bool(v.is_null() || collected(v)?.is_empty()));
            }
            (Self::Lists, "contains", [v, elem]) => {
                return Ok(Value::Bool(
                    collected(v)?.iter().any(|item| item.java_equals(elem)),
                ));
            }
            (Self::Lists, "sort", [v]) => {
                let mut list = collected(v)?;
                if list.iter().all(Value::is_number) {
                    list.sort_by(|a, b| {
                        a.as_f64()
                            .unwrap_or_default()
                            .total_cmp(&b.as_f64().unwrap_or_default())
                    });
                } else if list.iter().all(|v| v.as_str().is_some()) {
                    list.sort_by(|a, b| text(a).encode_utf16().cmp(text(b).encode_utf16()));
                } else {
                    return Err(error("list sort requires comparable numbers or strings"));
                }
                return Ok(Value::list(list));
            }
            (Self::Fields(b, ..), "hasErrors", [field]) => {
                return Ok(Value::Bool(b.matching(&text(field)).next().is_some()));
            }
            (Self::Fields(b, ..), "hasAnyErrors", []) => {
                return Ok(Value::Bool(!b.errors.is_empty()));
            }
            (Self::Fields(b, ..), "hasGlobalErrors", []) => {
                return Ok(Value::Bool(b.matching("global").next().is_some()));
            }
            (Self::Fields(b, lookup, locale), "errors", [field]) => {
                let messages = b
                    .matching(&text(field))
                    .map(|e| {
                        e.resolve_message(&**lookup, locale)
                            .map(Value::str)
                            .map_err(error)
                    })
                    .collect::<SpelResult<Vec<_>>>()?;
                return Ok(Value::list(messages));
            }
            (Self::Fields(b, lookup, locale), "allErrors", []) => {
                let messages = b
                    .errors
                    .iter()
                    .map(|e| {
                        e.resolve_message(&**lookup, locale)
                            .map(Value::str)
                            .map_err(error)
                    })
                    .collect::<SpelResult<Vec<_>>>()?;
                return Ok(Value::list(messages));
            }
            (Self::Fields(b, lookup, locale), "globalErrors", []) => {
                let messages = b
                    .matching("global")
                    .map(|e| {
                        e.resolve_message(&**lookup, locale)
                            .map(Value::str)
                            .map_err(error)
                    })
                    .collect::<SpelResult<Vec<_>>>()?;
                return Ok(Value::list(messages));
            }
            (Self::Messages(lookup, locale), "msg" | "msgOrNull", [code, args @ ..]) => {
                return Ok(message(
                    &**lookup,
                    locale,
                    &text(code),
                    &args.iter().map(text).collect::<Vec<_>>(),
                )
                .map(Value::str)
                .unwrap_or_else(|| {
                    if name == "msgOrNull" {
                        Value::Null
                    } else {
                        Value::str(absent_message(locale, &text(code)))
                    }
                }));
            }
            _ => {
                return Err(error(format!(
                    "unsupported Thymeleaf utility method {name}/{}",
                    args.len()
                )));
            }
        };
        Ok(Value::str(output))
    }
}

fn sequence(from: &Value, to: &Value, step: Option<&Value>) -> SpelResult<Value> {
    let from = from
        .as_i64()
        .ok_or_else(|| error("sequence start is not an integer"))?;
    let to = to
        .as_i64()
        .ok_or_else(|| error("sequence end is not an integer"))?;
    let step = step
        .map_or(Some(if from <= to { 1 } else { -1 }), Value::as_i64)
        .ok_or_else(|| error("sequence step is not an integer"))?;
    if step == 0 || (from < to && step < 0) || (from > to && step > 0) {
        return Err(error("invalid sequence step"));
    }
    let size = from.abs_diff(to) / step.unsigned_abs();
    if size >= 100_000 {
        return Err(error("sequence exceeds 100000 elements"));
    }
    let mut values = Vec::new();
    let mut current = from;
    for _ in 0..=size {
        values.push(i32::try_from(current).map_or(Value::Long(current), Value::Int));
        if let Some(next) = current.checked_add(step) {
            current = next;
        }
    }
    Ok(Value::list(values))
}

fn format_date(v: &Value, pattern: &str) -> SpelResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let mut pattern_out = String::new();
    let mut rest = pattern;
    while !rest.is_empty() {
        let patterns = [
            ("yyyy", "%Y"),
            ("uuuu", "%Y"),
            ("MM", "%m"),
            ("dd", "%d"),
            ("HH", "%H"),
            ("mm", "%M"),
            ("ss", "%S"),
        ];
        if let Some((from, to)) = patterns.iter().find(|(from, _)| rest.starts_with(from)) {
            pattern_out.push_str(to);
            rest = &rest[from.len()..];
        } else if let Some(quoted) = rest.strip_prefix('\'') {
            let (literal, suffix) = quoted
                .split_once('\'')
                .ok_or_else(|| error("unclosed date literal"))?;
            pattern_out.push_str(&literal.replace('%', "%%"));
            rest = suffix;
        } else if let Some(ch) = rest.chars().next() {
            if ch.is_ascii_alphabetic() {
                return Err(error(format!("unsupported date pattern {pattern}")));
            }
            if ch == '%' {
                pattern_out.push('%');
            }
            pattern_out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    let input = v.to_java_string();
    let formatted = if let Ok(date) = NaiveDate::parse_from_str(&input, "%Y-%m-%d") {
        date.format(&pattern_out).to_string()
    } else if let Ok(datetime) = NaiveDateTime::parse_from_str(&input, "%Y-%m-%dT%H:%M:%S%.f") {
        datetime.format(&pattern_out).to_string()
    } else {
        return Err(error(format!("unsupported date representation {input}")));
    };
    Ok(Value::str(formatted))
}
