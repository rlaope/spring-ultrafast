//! Java exception constructors and shared message/cause state.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn io_type(heap: &mut Heap) {
    heap.set_parents("java.io.IOException", &["java.lang.Exception"]);
}

pub fn illegal_access_type(heap: &mut Heap) {
    heap.set_parents(
        "java.lang.IllegalAccessError",
        &["java.lang.IncompatibleClassChangeError"],
    );
}

pub fn parse_type(heap: &mut Heap) {
    heap.set_parents("java.text.ParseException", &["java.lang.Exception"]);
}

pub fn new_message(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [message] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_throwable(receiver, message, None)?;
    Ok(Value::Void)
}

pub fn new_cause(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [cause] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_throwable_from_cause(receiver, cause)?;
    Ok(Value::Void)
}

pub fn new_message_and_cause(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [message, cause] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_throwable(receiver, message, Some(cause))?;
    Ok(Value::Void)
}

pub fn new_empty(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.initialize_throwable(receiver, Value::Null, None)?;
    Ok(Value::Void)
}

pub fn new_parse(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [message, Value::Int(offset)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_throwable(receiver, message, None)?;
    // The parse offset is a primitive int; the heap tracks the message separately.
    heap.set_native_leaf(receiver, offset)?;
    Ok(Value::Void)
}

pub fn message(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.throwable_message(receiver)
}

pub fn localized_message(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.invoke_virtual(receiver, "getMessage()", &[])
}

pub fn cause(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.throwable_cause(receiver)
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.throwable_to_string(receiver)
}

pub fn parse_offset(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(*heap.native_mut::<i32>(receiver)?))
}
