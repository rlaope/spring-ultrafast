//! The value-based Optional class and its reentrant SAM calls.
use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

const OPTIONAL: &str = "java.util.Optional";
const EMPTY: &str = "java.util.Optional#EMPTY";
const NO_VALUE: &str = "java.util.NoSuchElementException";

pub fn optional_type(heap: &mut Heap) {
    heap.set_parents(OPTIONAL, &["java.lang.Object"]);
    heap.register_virtual(OPTIONAL, "equals(java.lang.Object)", equals);
    heap.register_virtual(OPTIONAL, "hashCode()", hash_code);
    heap.register_virtual(OPTIONAL, "toString()", text);
}

pub fn no_such_element_type(heap: &mut Heap) {
    heap.set_parents(NO_VALUE, &["java.lang.RuntimeException"]);
}

fn make(heap: &mut Heap, value: Value) -> JavaResult {
    let optional = heap.object(OPTIONAL, &[]);
    heap.set_native_traced(optional, value, |item, visit| visit(*item))?;
    Ok(optional)
}

pub(super) fn wrap(heap: &mut Heap, value: Value) -> JavaResult {
    if value == Value::Null {
        empty(heap, &[])
    } else {
        make(heap, value)
    }
}

pub fn empty(heap: &mut Heap, _: &[Value]) -> JavaResult {
    // Static state is per heap; initialize on first active use.
    if let Ok(empty) = heap.get_static(EMPTY) {
        return Ok(empty);
    }
    let empty = make(heap, Value::Null)?;
    heap.set_static(EMPTY, empty);
    Ok(empty)
}

fn single(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn non_null(heap: &mut Heap, value: Value) -> JavaResult {
    if value == Value::Null {
        Err(heap.throw("java.lang.NullPointerException"))
    } else {
        Ok(value)
    }
}

fn item(heap: &mut Heap, receiver: Value) -> JavaResult {
    Ok(*heap.native_mut::<Value>(receiver)?)
}

pub fn of_nullable(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = single(heap, args)?;
    wrap(heap, value)
}

pub fn of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = single(heap, args)?;
    let value = non_null(heap, value)?;
    make(heap, value)
}

pub fn get(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let value = item(heap, receiver)?;
    if value == Value::Null {
        Err(heap.throw_with_message(NO_VALUE, "No value present"))
    } else {
        Ok(value)
    }
}

pub fn is_present(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(item(heap, receiver)? != Value::Null))
}

pub fn is_empty(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(item(heap, receiver)? == Value::Null))
}

pub fn filter(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let predicate = single(heap, args)?;
    non_null(heap, predicate)?;
    let value = item(heap, receiver)?;
    if value == Value::Null {
        return Ok(receiver);
    }
    match heap.invoke_virtual(predicate, "test(java.lang.Object)", &[value])? {
        Value::Boolean(true) => Ok(receiver),
        Value::Boolean(false) => empty(heap, &[]),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn map(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let mapper = single(heap, args)?;
    non_null(heap, mapper)?;
    let value = item(heap, receiver)?;
    if value == Value::Null {
        return empty(heap, &[]);
    }
    let result = heap.invoke_virtual(mapper, "apply(java.lang.Object)", &[value])?;
    wrap(heap, result)
}

pub fn flat_map(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let mapper = single(heap, args)?;
    non_null(heap, mapper)?;
    let value = item(heap, receiver)?;
    if value == Value::Null {
        return empty(heap, &[]);
    }
    let result = heap.invoke_virtual(mapper, "apply(java.lang.Object)", &[value])?;
    if result != Value::Null && !heap.is_instance(result, OPTIONAL) {
        return Err(heap.throw("java.lang.ClassCastException"));
    }
    non_null(heap, result)
}

pub fn if_present(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let consumer = single(heap, args)?;
    let value = item(heap, receiver)?;
    if value != Value::Null {
        heap.invoke_virtual(consumer, "accept(java.lang.Object)", &[value])?;
    }
    Ok(Value::Void)
}

pub fn if_present_or_else(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [consumer, fallback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let value = item(heap, receiver)?;
    if value == Value::Null {
        heap.invoke_virtual(fallback, "run()", &[])?;
    } else {
        heap.invoke_virtual(consumer, "accept(java.lang.Object)", &[value])?;
    }
    Ok(Value::Void)
}

pub fn or_else(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let fallback = single(heap, args)?;
    let value = item(heap, receiver)?;
    Ok(if value == Value::Null {
        fallback
    } else {
        value
    })
}

pub fn or_else_get(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let supplier = single(heap, args)?;
    let value = item(heap, receiver)?;
    if value == Value::Null {
        heap.invoke_virtual(supplier, "get()", &[])
    } else {
        Ok(value)
    }
}

pub fn or_else_throw(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let supplier = single(heap, args)?;
    let value = item(heap, receiver)?;
    if value != Value::Null {
        return Ok(value);
    }
    let exception = heap.invoke_virtual(supplier, "get()", &[])?;
    non_null(heap, exception)?;
    if !heap.is_instance(exception, "java.lang.Throwable") {
        return Err(heap.throw("java.lang.ClassCastException"));
    }
    Err(Thrown(exception))
}

pub fn equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let other = single(heap, args)?;
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, OPTIONAL) {
        return Ok(Value::Boolean(false));
    }
    let left = item(heap, receiver)?;
    let right = item(heap, other)?;
    if left == right || left == Value::Null {
        return Ok(Value::Boolean(left == right));
    }
    heap.invoke_virtual(left, "equals(java.lang.Object)", &[right])
}

pub fn hash_code(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let value = item(heap, receiver)?;
    if value == Value::Null {
        Ok(Value::Int(0))
    } else {
        heap.invoke_virtual(value, "hashCode()", &[])
    }
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let value = item(heap, receiver)?;
    if value == Value::Null {
        return Ok(heap.intern(&"Optional.empty".encode_utf16().collect::<Vec<_>>()));
    }
    let display = heap.invoke_virtual(value, "toString()", &[])?;
    let mut result: Vec<_> = "Optional[".encode_utf16().collect();
    if display == Value::Null {
        result.extend("null".encode_utf16());
    } else {
        result.extend(super::string_units(heap, display)?);
    }
    result.push(u16::from(b']'));
    Ok(heap.string(result))
}
