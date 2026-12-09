//! Java heap representations of Jakarta Persistence configuration enums.
#![forbid(unsafe_code)]

use ultrafast_translate::runtime::{Field, Heap, JavaResult, Value};

fn constant(heap: &mut Heap, class: &str, name: &str, ordinal: i32) -> JavaResult {
    let key = format!("{class}#{name}");
    if let Ok(existing) = heap.get_static(&key) {
        return Ok(existing);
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

fn values(heap: &mut Heap, class: &str, names: &[&str]) -> JavaResult {
    let array = heap.array(class, names.len() as i32)?;
    for (index, name) in names.iter().enumerate() {
        let value = constant(heap, class, name, index as i32)?;
        heap.array_put(array, index as i32, value)?;
    }
    Ok(array)
}

fn value_of(heap: &mut Heap, class: &str, names: &[&str], args: &[Value]) -> JavaResult {
    let [name] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if name == Value::Null {
        return Err(heap.throw_with_message("java.lang.NullPointerException", "Name is null"));
    }
    let Some(units) = heap.string_units(name) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if let Some((index, &name)) = names
        .iter()
        .enumerate()
        .find(|&(_, name)| name.encode_utf16().eq(units.iter().copied()))
    {
        return constant(heap, class, name, index as i32);
    }
    let mut message: Vec<_> = format!("No enum constant {class}.")
        .encode_utf16()
        .collect();
    message.extend(units);
    let message = heap.string(message);
    let thrown = heap.throw("java.lang.IllegalArgumentException");
    heap.initialize_throwable(thrown.0, message, None)?;
    Err(thrown)
}

macro_rules! jpa_enum {
    ($module:ident, $class:literal, [$(($fn:ident, $name:literal, $index:literal)),+ $(,)?]) => {
        pub mod $module {
            use super::{Heap, JavaResult, Value, constant};
            const CLASS: &str = $class;
            const NAMES: &[&str] = &[$($name),+];

            pub fn setup(heap: &mut Heap) {
                heap.set_parents(CLASS, &["java.lang.Enum"]);
            }

            $(pub fn $fn(heap: &mut Heap) -> JavaResult {
                setup(heap);
                constant(heap, CLASS, $name, $index)
            })+

            pub fn values(heap: &mut Heap, _: &[Value]) -> JavaResult {
                setup(heap);
                super::values(heap, CLASS, NAMES)
            }

            pub fn value_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
                setup(heap);
                super::value_of(heap, CLASS, NAMES, args)
            }
        }
    };
}

jpa_enum!(
    cascade,
    "jakarta.persistence.CascadeType",
    [
        (all, "ALL", 0),
        (persist, "PERSIST", 1),
        (merge, "MERGE", 2),
        (remove, "REMOVE", 3),
        (refresh, "REFRESH", 4),
        (detach, "DETACH", 5),
    ]
);
jpa_enum!(
    fetch,
    "jakarta.persistence.FetchType",
    [(lazy, "LAZY", 0), (eager, "EAGER", 1)]
);
jpa_enum!(
    generation,
    "jakarta.persistence.GenerationType",
    [
        (table, "TABLE", 0),
        (sequence, "SEQUENCE", 1),
        (identity, "IDENTITY", 2),
        (uuid, "UUID", 3),
        (auto, "AUTO", 4),
    ]
);
