//! Bounded Jackson 3 adapters for translated DTOs on the original application heap.
#![forbid(unsafe_code)]

mod metadata;
mod read;
mod write;

use ultrafast_translate::runtime::{Field, Heap, JavaResult, Value};

pub use metadata::{ReadPlan, WritePlan, annotation, preflight};

pub const MAPPER: &str = "tools.jackson.databind.ObjectMapper";
const MAPPER_ERROR: &str = "tools.jackson.databind.DatabindException";
const MISMATCH: &str = "tools.jackson.databind.exc.MismatchedInputException";
const TYPE_ID: &str = "tools.jackson.databind.exc.InvalidTypeIdException";
const BAD_FORMAT: &str = "tools.jackson.databind.exc.InvalidFormatException";
const BAD_DEFINITION: &str = "tools.jackson.databind.exc.InvalidDefinitionException";
const READ_ERROR: &str = "tools.jackson.core.exc.StreamReadException";

pub fn mapper_type(heap: &mut Heap) {
    heap.set_parents(MAPPER, &["java.lang.Object"]);
    heap.set_parents(
        "tools.jackson.core.JacksonException",
        &["java.lang.RuntimeException"],
    );
    heap.set_parents(MAPPER_ERROR, &["tools.jackson.core.JacksonException"]);
    heap.set_parents(MISMATCH, &[MAPPER_ERROR]);
    heap.set_parents(TYPE_ID, &[MISMATCH]);
    heap.set_parents(BAD_FORMAT, &[MISMATCH]);
    heap.set_parents(BAD_DEFINITION, &[MAPPER_ERROR]);
    heap.set_parents(READ_ERROR, &["tools.jackson.core.JacksonException"]);
    heap.set_parents(
        "tools.jackson.core.exc.StreamReadException",
        &["tools.jackson.core.JacksonException"],
    );
    heap.set_parents(
        "tools.jackson.core.exc.StreamConstraintsException",
        &["tools.jackson.core.JacksonException"],
    );
    heap.register_virtual(
        MAPPER,
        "readValue(java.lang.String,java.lang.Class)",
        read_value,
    );
    heap.register_virtual(
        MAPPER,
        "writeValueAsString(java.lang.Object)",
        write_value_as_string,
    );
}

#[derive(Debug)]
struct Mapper;

/// Boot uses this same-heap object for its auto-configured mapper singleton.
pub fn new_mapper(heap: &mut Heap) -> JavaResult {
    mapper_type(heap);
    let mapper = heap.object(MAPPER, &[]);
    init_mapper(heap, mapper, &[])?;
    Ok(mapper)
}

pub fn init_mapper(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    // Mapper is a unit marker; it carries no Java references.
    heap.set_native_leaf(receiver, Mapper)?;
    Ok(Value::Void)
}

pub fn read_value(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    heap.native_mut::<Mapper>(receiver)?;
    let [input, token] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if input == Value::Null || token == Value::Null {
        return Err(
            heap.throw_with_message("java.lang.IllegalArgumentException", "null mapper argument")
        );
    }
    let text = java_string(heap, input)?;
    let Some(target) = heap.represented_class(token) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let plan = heap
        .app_metadata()
        .ok_or_else(|| "missing application metadata".to_owned())
        .and_then(|metadata| ReadPlan::for_class(metadata, target));
    let plan = plan.map_err(|message| heap.throw_with_message(BAD_DEFINITION, &message))?;
    plan.read(heap, &text)
}

pub fn write_value_as_string(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    heap.native_mut::<Mapper>(receiver)?;
    let [value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let text = if value == Value::Null {
        "null".into()
    } else {
        let plan = heap
            .class(value)
            .zip(heap.app_metadata())
            .ok_or_else(|| "missing application metadata or value class".to_owned())
            .and_then(|(target, metadata)| WritePlan::for_class(metadata, target));
        let plan = plan.map_err(|message| heap.throw_with_message(BAD_DEFINITION, &message))?;
        plan.write(heap, value)?
    };
    Ok(heap.string(text.encode_utf16().collect()))
}

fn java_string(heap: &mut Heap, value: Value) -> JavaResult<String> {
    heap.string_units(value)
        .and_then(|units| String::from_utf16(units).ok())
        .ok_or_else(|| heap.throw_with_message(MISMATCH, "expected a UTF-16 Java String"))
}

pub fn type_id(heap: &mut Heap) {
    heap.set_parents(metadata::ID, &["java.lang.Enum"]);
}

pub fn type_as(heap: &mut Heap) {
    heap.set_parents(metadata::AS, &["java.lang.Enum"]);
}

pub fn name_id(heap: &mut Heap) -> JavaResult {
    type_id(heap);
    enum_value(heap, metadata::ID, "NAME", 3)
}

pub fn wrapper_object(heap: &mut Heap) -> JavaResult {
    type_as(heap);
    enum_value(heap, metadata::AS, "WRAPPER_OBJECT", 1)
}

fn enum_value(heap: &mut Heap, class: &str, name: &str, ordinal: i32) -> JavaResult {
    let key = format!("{class}#{name}");
    if let Ok(value) = heap.get_static(&key) {
        return Ok(value);
    }
    let value = heap.object(
        class,
        &[
            Field::new("$enum_name", "java.lang.String"),
            Field::new("$enum_ordinal", "int"),
        ],
    );
    let label = heap.intern(&name.encode_utf16().collect::<Vec<_>>());
    heap.put(value, "$enum_name", label)?;
    heap.put(value, "$enum_ordinal", Value::Int(ordinal))?;
    heap.set_static(&key, value);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    #[test]
    fn mapper_is_a_collectible_leaf() {
        let mut heap = Heap::default();
        let mapper = new_mapper(&mut heap).unwrap();
        let garbage = heap.object("test.Garbage", &[]);
        assert_eq!(heap.collect_at_safe_point([mapper]), Ok(1));
        assert_eq!(heap.class(garbage), None);
        assert_eq!(heap.class(mapper), Some(MAPPER));
        assert_eq!(heap.collect_at_safe_point([]), Ok(1));
        assert_eq!(heap.class(mapper), None);
    }

    #[test]
    fn native_registrations_are_classified() {
        fn check(dir: &Path) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    check(&path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    for (line, text) in fs::read_to_string(&path).unwrap().lines().enumerate() {
                        assert!(
                            !text
                                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                .any(|token| token == concat!("set_", "native")),
                            "Unaudited native registration at {}:{}",
                            path.display(),
                            line + 1,
                        );
                    }
                }
            }
        }
        check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }
}
