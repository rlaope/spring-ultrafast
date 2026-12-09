use std::{char::decode_utf16, fmt::Write};

use ultrafast_jdk::time::zones;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{
    BAD_DEFINITION, java_string,
    metadata::{Target, WritePlan},
};

impl WritePlan {
    /// Serialize through the live Java accessors in Jackson property order.
    pub fn write(&self, heap: &mut Heap, value: Value) -> JavaResult<String> {
        let mut out = String::new();
        self.append(heap, value, &mut out, 0)?;
        Ok(out)
    }

    fn append(
        &self,
        heap: &mut Heap,
        value: Value,
        out: &mut String,
        depth: usize,
    ) -> JavaResult<()> {
        if value == Value::Null {
            out.push_str("null");
            return Ok(());
        }
        if depth > 500 || heap.class(value) != Some(self.class) {
            return Err(heap.throw_with_message(
                BAD_DEFINITION,
                &format!("no supported JSON properties for {}", self.class),
            ));
        }
        if let Some(wrapper) = self.wrapper {
            out.push('{');
            quoted(out, wrapper.encode_utf16());
            out.push(':');
        }
        out.push('{');
        for (index, (name, getter, target)) in self.properties.iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            quoted(out, name.encode_utf16());
            out.push(':');
            let property = heap.app_invoke(*getter, Some(value), &[])?;
            target.append(heap, property, out, depth + 1)?;
        }
        out.push('}');
        if self.wrapper.is_some() {
            out.push('}');
        }
        Ok(())
    }
}

impl Target {
    fn append(
        &self,
        heap: &mut Heap,
        value: Value,
        out: &mut String,
        depth: usize,
    ) -> JavaResult<()> {
        if value == Value::Null {
            out.push_str("null");
            return Ok(());
        }
        let invalid = |heap: &mut Heap| {
            heap.throw_with_message(BAD_DEFINITION, "unexpected Java value for JSON property")
        };
        match self {
            Self::String => {
                let Some(units) = heap.string_units(value) else {
                    return Err(invalid(heap));
                };
                quoted(out, units.iter().copied());
            }
            Self::Scalar(_) => match heap.boxed_value(value).unwrap_or(value) {
                Value::Boolean(value) => out.push_str(if value { "true" } else { "false" }),
                Value::Int(value) => {
                    let _ = write!(out, "{value}");
                }
                Value::Long(value) => {
                    let _ = write!(out, "{value}");
                }
                _ => return Err(invalid(heap)),
            },
            Self::Zoned => {
                let value = zones::zoned_text(heap, value, &[])?;
                let raw = java_string(heap, value)?;
                let time = raw
                    .split_once('[')
                    .map_or(raw.as_str(), |(offset, _)| offset);
                let (date, clock) = time.split_once('T').ok_or_else(|| invalid(heap))?;
                let (clock, offset) = clock
                    .find(['Z', '+', '-'])
                    .map(|i| clock.split_at(i))
                    .ok_or_else(|| invalid(heap))?;
                let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
                let fraction = fraction.trim_end_matches('0');
                let mut text = format!("{date}T{clock}");
                if clock.len() == 5 {
                    text.push_str(":00");
                }
                if !fraction.is_empty() {
                    text.push('.');
                    text.push_str(fraction);
                }
                text.push_str(offset);
                quoted(out, text.encode_utf16());
            }
            Self::Collection(_, target) => {
                let iter = heap.invoke_virtual(value, "iterator()", &[])?;
                out.push('[');
                let mut first = true;
                loop {
                    match heap.invoke_virtual(iter, "hasNext()", &[])? {
                        Value::Boolean(true) => {
                            if !first {
                                out.push(',');
                            }
                            first = false;
                            let item = heap.invoke_virtual(iter, "next()", &[])?;
                            target.append(heap, item, out, depth + 1)?;
                        }
                        Value::Boolean(false) => break,
                        _ => return Err(invalid(heap)),
                    }
                }
                out.push(']');
            }
            Self::Object(target) => {
                let plan = heap
                    .app_metadata()
                    .ok_or_else(|| "missing application metadata".to_owned())
                    .and_then(|metadata| WritePlan::for_class(metadata, target));
                plan.map_err(|msg| heap.throw_with_message(BAD_DEFINITION, &msg))?
                    .append(heap, value, out, depth)?;
            }
        }
        Ok(())
    }
}

fn quoted(out: &mut String, units: impl IntoIterator<Item = u16>) {
    out.push('"');
    for c in decode_utf16(units) {
        match c {
            Ok('"') => out.push_str("\\\""),
            Ok('\\') => out.push_str("\\\\"),
            Ok('\n') => out.push_str("\\n"),
            Ok('\r') => out.push_str("\\r"),
            Ok('\t') => out.push_str("\\t"),
            Ok('\u{8}') => out.push_str("\\b"),
            Ok('\u{c}') => out.push_str("\\f"),
            Ok(c @ '\0'..='\u{1f}') => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            Ok(c) => out.push(c),
            Err(err) => {
                let _ = write!(out, "\\u{:04X}", err.unpaired_surrogate());
            }
        }
    }
    out.push('"');
}
