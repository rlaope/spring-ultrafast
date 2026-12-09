//! Heap-level adapters for core Java string and integer operations.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::string_units;

pub fn char_sequence_type(heap: &mut Heap) {
    heap.set_parents("java.lang.CharSequence", &["java.lang.Object"]);
    heap.set_parents(
        "java.lang.String",
        &[
            "java.lang.Object",
            "java.io.Serializable",
            "java.lang.Comparable",
            "java.lang.CharSequence",
            "java.lang.constant.Constable",
            "java.lang.constant.ConstantDesc",
        ],
    );
}

pub fn contains(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [source] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let needle = heap.invoke_virtual(source, "toString()", &[])?;
    string_units(heap, needle)?;
    string_units(heap, receiver)?;
    Ok(Value::Boolean(
        heap.string_units(receiver)
            .zip(heap.string_units(needle))
            .is_some_and(|(text, pattern)| {
                pattern.is_empty() || text.windows(pattern.len()).any(|part| part == pattern)
            }),
    ))
}

pub fn string_from_bytes(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [bytes] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_string_utf8(receiver, bytes)?;
    Ok(Value::Void)
}

pub fn string_from_chars(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [chars] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_string_chars(receiver, chars)?;
    Ok(Value::Void)
}

pub fn math_type(heap: &mut Heap) {
    heap.set_parents("java.lang.Math", &["java.lang.Object"]);
}

pub fn index_error_type(heap: &mut Heap) {
    heap.set_parents(
        "java.lang.StringIndexOutOfBoundsException",
        &["java.lang.IndexOutOfBoundsException"],
    );
}

pub fn int_min(_: &mut Heap) -> JavaResult {
    Ok(Value::Int(i32::MIN))
}

pub fn int_max_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Int(a), Value::Int(b)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Int(a.max(b)))
}

pub fn concat(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [suffix] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let suffix = string_units(heap, suffix)?;
    if suffix.is_empty() {
        return Ok(receiver);
    }
    let suffix = suffix.to_vec();
    let mut combined = string_units(heap, receiver)?.to_vec();
    combined.extend(suffix);
    Ok(heap.string(combined))
}

pub fn starts_with(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [prefix] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    string_units(heap, prefix)?;
    string_units(heap, receiver)?;
    Ok(Value::Boolean(
        heap.string_units(prefix)
            .zip(heap.string_units(receiver))
            .is_some_and(|(prefix, units)| units.starts_with(prefix)),
    ))
}

pub fn substring_from(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(begin)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let units = string_units(heap, receiver)?;
    if begin == 0 {
        return Ok(receiver);
    }
    let Some(suffix) = units.get(begin as usize..) else {
        return Err(heap.throw("java.lang.StringIndexOutOfBoundsException"));
    };
    if suffix.is_empty() {
        Ok(heap.intern(&[]))
    } else {
        let suffix = suffix.to_vec();
        Ok(heap.string(suffix))
    }
}

fn java_whitespace(u: u16) -> bool {
    // Character.isWhitespace is not Unicode White_Space: Java includes
    // 0x1c..0x1f and excludes NBSP, FIGURE SPACE and NARROW NBSP.
    matches!(u, 0x09..=0x0d | 0x1c..=0x20 | 0x1680 | 0x2000..=0x2006
        | 0x2008..=0x200a | 0x2028..=0x2029 | 0x205f | 0x3000)
}

pub fn strip(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let units = string_units(heap, receiver)?;
    let Some(start) = units.iter().position(|&u| !java_whitespace(u)) else {
        return Ok(heap.intern(&[]));
    };
    let end = units
        .iter()
        .rposition(|&u| !java_whitespace(u))
        .map_or(start, |i| i + 1);
    if start == 0 && end == units.len() {
        return Ok(receiver);
    }
    let trimmed = units[start..end].to_vec();
    Ok(heap.string(trimmed))
}
