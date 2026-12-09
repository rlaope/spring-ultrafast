//! Null-safe object operations, with Java callbacks and Java integer overflow.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn objects_type(heap: &mut Heap) {
    heap.set_parents("java.util.Objects", &["java.lang.Object"]);
}

pub(super) fn equal(heap: &mut Heap, left: Value, right: Value) -> JavaResult {
    if left == right || left == Value::Null {
        return Ok(Value::Boolean(left == right));
    }
    heap.invoke_virtual(left, "equals(java.lang.Object)", &[right])
}

pub(super) fn object_hash(heap: &mut Heap, value: Value) -> JavaResult<i32> {
    if value == Value::Null {
        return Ok(0);
    }
    match heap.invoke_virtual(value, "hashCode()", &[])? {
        Value::Int(hash) => Ok(hash),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn equals(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [left, right] => equal(heap, left, right),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn hash_code(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [value] => Ok(Value::Int(object_hash(heap, value)?)),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn hash(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [array] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if array == Value::Null {
        return Ok(Value::Int(0));
    }
    let Value::Int(length) = heap.array_length(array)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut hash = 1i32;
    for index in 0..length {
        let value = heap.array_get(array, index)?;
        hash = hash
            .wrapping_mul(31)
            .wrapping_add(object_hash(heap, value)?);
    }
    Ok(Value::Int(hash))
}

pub fn text(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if value == Value::Null {
        return Ok(heap.intern(&[110, 117, 108, 108]));
    }
    heap.invoke_virtual(value, "toString()", &[])
}

pub fn text_or(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [Value::Null, fallback] => Ok(fallback),
        [value, _] => heap.invoke_virtual(value, "toString()", &[]),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn require_non_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [Value::Null] => Err(heap.throw("java.lang.NullPointerException")),
        [value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}
