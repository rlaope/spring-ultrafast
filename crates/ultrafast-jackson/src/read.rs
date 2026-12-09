use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::{Value as Json, value::RawValue};
use std::fmt;
use ultrafast_jdk::{
    hash, list,
    time::{self, zones},
};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{
    BAD_DEFINITION, BAD_FORMAT, MISMATCH, READ_ERROR, TYPE_ID,
    metadata::{ReadCreator, ReadPlan, Target},
};

const HASH_SET: &str = "java.util.HashSet";
const ARRAY_LIST: &str = "java.util.ArrayList";

// Do not deserialize the wrapper to a map: it must have exactly one property,
// including when the input repeats the same key, and names are case-sensitive.
#[derive(Debug)]
struct Object<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Object<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = Object<'de>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Object(entries))
            }
        }
        deserializer.deserialize_map(Entries)
    }
}

impl ReadPlan {
    /// Parse a complete JSON document and invoke the exact Java constructor on `heap`.
    pub fn read(&self, heap: &mut Heap, input: &str) -> JavaResult {
        let mut parser = serde_json::Deserializer::from_str(input);
        let input = <&RawValue>::deserialize(&mut parser).map_err(|err| {
            let kind = if input.trim().is_empty() {
                MISMATCH
            } else {
                READ_ERROR
            };
            heap.throw_with_message(kind, &err.to_string())
        })?;
        parser
            .end()
            .map_err(|err| heap.throw_with_message(MISMATCH, &err.to_string()))?;
        self.read_nested(heap, input, 0)
    }

    fn read_nested(&self, heap: &mut Heap, input: &RawValue, depth: usize) -> JavaResult {
        if depth > 500 {
            return Err(heap.throw_with_message(
                "tools.jackson.core.exc.StreamConstraintsException",
                "JSON nesting exceeds 500",
            ));
        }
        if input.get() == "null" {
            return Ok(Value::Null);
        }
        let input = if let Some(wrapper) = self.wrapper {
            let Object(entries) = object(heap, input)?;
            let Some((name, body)) = entries.first() else {
                return Err(heap.throw_with_message(MISMATCH, "missing wrapper type id"));
            };
            if name != wrapper {
                return Err(heap.throw_with_message(
                    TYPE_ID,
                    &format!("unknown type id {name}; expected {wrapper}"),
                ));
            }
            if entries.len() != 1 {
                return Err(
                    heap.throw_with_message(MISMATCH, "expected exactly one wrapper property")
                );
            }
            *body
        } else {
            input
        };
        match &self.creator {
            ReadCreator::Properties(descriptor, properties) => {
                let Object(entries) = object(heap, input)?;
                let mut argv = Vec::with_capacity(properties.len());
                for (name, target) in properties {
                    let raw = entries
                        .iter()
                        .rev()
                        .find_map(|(key, value)| (key == name).then_some(*value));
                    argv.push(target.read(heap, raw, depth + 1)?);
                }
                heap.app_construct(self.class, descriptor, &argv)
            }
            ReadCreator::String(descriptor) => {
                let text = serde_json::from_str::<String>(input.get())
                    .map_err(|err| heap.throw_with_message(MISMATCH, &err.to_string()))?;
                let arg = heap.string(text.encode_utf16().collect());
                heap.app_construct(self.class, descriptor, &[arg])
            }
        }
    }
}

fn object<'a>(heap: &mut Heap, raw: &'a RawValue) -> JavaResult<Object<'a>> {
    serde_json::from_str(raw.get())
        .map_err(|err| heap.throw_with_message(MISMATCH, &err.to_string()))
}

impl Target {
    fn read(&self, heap: &mut Heap, raw: Option<&RawValue>, depth: usize) -> JavaResult {
        let Some(raw) = raw.filter(|value| value.get() != "null") else {
            return if matches!(self, Self::Scalar("I" | "J" | "Z")) {
                Err(heap.throw_with_message(MISMATCH, "missing or null primitive creator property"))
            } else {
                Ok(Value::Null)
            };
        };
        match self {
            Self::String => {
                let value: Json = serde_json::from_str(raw.get())
                    .map_err(|err| heap.throw_with_message(READ_ERROR, &err.to_string()))?;
                let text = match value {
                    Json::String(text) => text,
                    Json::Number(_) | Json::Bool(_) => raw.get().into(),
                    _ => return Err(heap.throw_with_message(MISMATCH, "expected String property")),
                };
                Ok(heap.string(text.encode_utf16().collect()))
            }
            Self::Scalar(desc) => scalar(heap, desc, raw.get()),
            Self::Zoned => {
                let text = serde_json::from_str::<String>(raw.get())
                    .map_err(|err| heap.throw_with_message(MISMATCH, &err.to_string()))?;
                let offset = text
                    .split_once('[')
                    .map_or(text.as_str(), |(offset, _)| offset);
                let instant = chrono::DateTime::parse_from_rfc3339(offset)
                    .map_err(|err| heap.throw_with_message(BAD_FORMAT, &err.to_string()))?;
                if instant.timestamp_subsec_nanos() >= 1_000_000_000 {
                    return Err(heap
                        .throw_with_message(BAD_FORMAT, "leap seconds are not valid local times"));
                }
                zones::zoned_type(heap);
                let date = time::instant_of_epoch_second(
                    heap,
                    &[
                        Value::Long(instant.timestamp()),
                        Value::Long(i64::from(instant.timestamp_subsec_nanos())),
                    ],
                )?;
                let utc = heap.intern(&[85, 84, 67]);
                let zone = zones::zone_of(heap, &[utc])?;
                zones::at_zone(heap, date, &[zone])
            }
            Self::Collection(desc, element) => {
                let items: Vec<&RawValue> = serde_json::from_str(raw.get())
                    .map_err(|err| heap.throw_with_message(MISMATCH, &err.to_string()))?;
                let collection = if *desc == "Ljava/util/Set;" {
                    hash::hash_set_type(heap);
                    let value = heap.object(HASH_SET, &[]);
                    hash::initialize_set(heap, value, &[])?;
                    value
                } else {
                    list::array_list_type(heap);
                    let value = heap.object(ARRAY_LIST, &[]);
                    list::initialize(heap, value, &[])?;
                    value
                };
                for item in items {
                    let item = element.read(heap, Some(item), depth + 1)?;
                    heap.invoke_virtual(collection, "add(java.lang.Object)", &[item])?;
                }
                Ok(collection)
            }
            Self::Object(target) => {
                let plan = heap
                    .app_metadata()
                    .ok_or_else(|| "missing application metadata".to_owned())
                    .and_then(|meta| ReadPlan::for_class(meta, target));
                plan.map_err(|msg| heap.throw_with_message(BAD_DEFINITION, &msg))?
                    .read_nested(heap, raw, depth)
            }
        }
    }
}

fn scalar(heap: &mut Heap, descriptor: &str, raw: &str) -> JavaResult {
    let value: Json = serde_json::from_str(raw)
        .map_err(|err| heap.throw_with_message(READ_ERROR, &err.to_string()))?;
    let bad = |heap: &mut Heap| {
        heap.throw_with_message(BAD_FORMAT, &format!("cannot coerce {raw} to {descriptor}"))
    };
    let result = match descriptor {
        "Z" | "Ljava/lang/Boolean;" => Value::Boolean(match value {
            Json::Bool(value) => value,
            Json::String(text) if matches!(text.trim(), "true" | "True" | "TRUE") => true,
            Json::String(text) if matches!(text.trim(), "false" | "False" | "FALSE") => false,
            Json::Number(n) if n.is_i64() || n.is_u64() => n.as_u64() != Some(0),
            _ => return Err(bad(heap)),
        }),
        _ => {
            let n = match value {
                Json::Number(n) => n.as_i64().or_else(|| {
                    n.as_f64()
                        .filter(|x| n.is_f64() && *x >= i64::MIN as f64 && *x < -(i64::MIN as f64))
                        .map(|x| x as i64)
                }),
                Json::String(text) => text.trim().parse::<i64>().ok(),
                _ => None,
            }
            .ok_or_else(|| bad(heap))?;
            if matches!(descriptor, "I" | "Ljava/lang/Integer;") {
                Value::Int(i32::try_from(n).map_err(|_| bad(heap))?)
            } else {
                Value::Long(n)
            }
        }
    };
    if descriptor.starts_with('L') {
        heap.box_primitive(result)
    } else {
        Ok(result)
    }
}
