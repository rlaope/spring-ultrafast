//! Exact UTF-16, null and CharSequence behavior for the linked Commons Lang subset.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn string_utils(heap: &mut Heap) {
    heap.set_parents(
        "org.apache.commons.lang3.StringUtils",
        &["java.lang.Object"],
    );
}

pub fn object_utils(heap: &mut Heap) {
    heap.set_parents(
        "org.apache.commons.lang3.ObjectUtils",
        &["java.lang.Object"],
    );
}

fn unary(heap: &mut Heap, args: &[Value]) -> JavaResult<Value> {
    match args {
        &[value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn binary(heap: &mut Heap, args: &[Value]) -> JavaResult<(Value, Value)> {
    match args {
        &[left, right] => Ok((left, right)),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

// Character.isWhitespace(char), not Unicode White_Space: Java deliberately
// excludes the three non-breaking spaces and includes the ASCII separators.
fn whitespace(unit: u16) -> bool {
    matches!(unit, 0x0009..=0x000d | 0x001c..=0x0020 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200a | 0x2028 | 0x2029 | 0x205f | 0x3000)
}

fn length(heap: &mut Heap, value: Value) -> JavaResult<i32> {
    match heap.invoke_virtual(value, "length()", &[])? {
        Value::Int(count) => Ok(count),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn empty(heap: &mut Heap, value: Value) -> JavaResult<bool> {
    if value == Value::Null {
        return Ok(true);
    }
    if let Some(string) = heap.string_units(value) {
        return Ok(string.is_empty());
    }
    Ok(length(heap, value)? == 0)
}

fn blank(heap: &mut Heap, value: Value) -> JavaResult<bool> {
    if value == Value::Null {
        return Ok(true);
    }
    if let Some(string) = heap.string_units(value) {
        return Ok(string.iter().copied().all(whitespace));
    }
    for index in 0..length(heap, value)? {
        match heap.invoke_virtual(value, "charAt(int)", &[Value::Int(index)])? {
            Value::Char(unit) if whitespace(unit) => (),
            Value::Char(_) => return Ok(false),
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
    }
    Ok(true)
}

pub fn is_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(Value::Boolean(empty(heap, value)?))
}

pub fn is_not_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(Value::Boolean(!empty(heap, value)?))
}

pub fn is_blank(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(Value::Boolean(blank(heap, value)?))
}

pub fn is_not_blank(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(Value::Boolean(!blank(heap, value)?))
}

pub fn default_if_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (value, default) = binary(heap, args)?;
    Ok(if empty(heap, value)? { default } else { value })
}

pub fn default_if_blank(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (value, default) = binary(heap, args)?;
    Ok(if blank(heap, value)? { default } else { value })
}

pub fn default_if_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (value, default) = binary(heap, args)?;
    Ok(if value == Value::Null { default } else { value })
}

pub fn default_string(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(if value == Value::Null {
        heap.intern(&[])
    } else {
        value
    })
}

fn trim(
    heap: &mut Heap,
    args: &[Value],
    is_space: fn(u16) -> bool,
    empty_as_null: bool,
) -> JavaResult {
    let value = unary(heap, args)?;
    if value == Value::Null {
        return Ok(if empty_as_null {
            Value::Null
        } else {
            heap.intern(&[])
        });
    }
    let Some(string) = heap.string_units(value) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let start = string
        .iter()
        .position(|&unit| !is_space(unit))
        .unwrap_or(string.len());
    let end = string[start..]
        .iter()
        .rposition(|&unit| !is_space(unit))
        .map_or(start, |index| start + index + 1);
    let trimmed = &string[start..end];
    if trimmed.is_empty() && empty_as_null {
        return Ok(Value::Null);
    }
    if trimmed.len() == string.len() {
        return Ok(value);
    }
    if trimmed.is_empty() {
        return Ok(heap.intern(&[]));
    }
    let trimmed = trimmed.to_vec();
    Ok(heap.string(trimmed))
}

pub fn trim_to_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    trim(heap, args, |unit| unit <= 0x20, false)
}

pub fn trim_to_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    trim(heap, args, |unit| unit <= 0x20, true)
}

pub fn strip_to_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    trim(heap, args, whitespace, false)
}

pub fn strip_to_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    trim(heap, args, whitespace, true)
}
