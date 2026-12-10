//! AtomicInteger adapters with volatile Java memory ordering.
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const INTEGER: &str = "java.util.concurrent.atomic.AtomicInteger";

pub fn integer_type(heap: &mut Heap) {
    heap.set_parents(INTEGER, &["java.lang.Number", "java.io.Serializable"]);
    heap.register_virtual(INTEGER, "toString()", text);
}

pub fn initialize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let n = match *args {
        [] => 0,
        [Value::Int(n)] => n,
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    // The atomic stores only a primitive int.
    heap.set_native_leaf(receiver, AtomicI32::new(n))?;
    Ok(Value::Void)
}

pub fn get(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(
        heap.native_mut::<AtomicI32>(receiver)?.load(SeqCst),
    ))
}

pub fn set(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(n)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<AtomicI32>(receiver)?.store(n, SeqCst);
    Ok(Value::Void)
}

pub fn get_and_set(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(n)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Int(
        heap.native_mut::<AtomicI32>(receiver)?.swap(n, SeqCst),
    ))
}

pub fn get_and_add(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(delta)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Int(
        heap.native_mut::<AtomicI32>(receiver)?
            .fetch_add(delta, SeqCst),
    ))
}

pub fn add_and_get(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(delta)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let old = heap
        .native_mut::<AtomicI32>(receiver)?
        .fetch_add(delta, SeqCst);
    Ok(Value::Int(old.wrapping_add(delta)))
}

pub fn increment_and_get(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    add_and_get(heap, receiver, &[Value::Int(1)])
}

pub fn compare_and_set(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(expected), Value::Int(new)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Boolean(
        heap.native_mut::<AtomicI32>(receiver)?
            .compare_exchange(expected, new, SeqCst, SeqCst)
            .is_ok(),
    ))
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let n = heap.native_mut::<AtomicI32>(receiver)?.load(SeqCst);
    Ok(heap.string(n.to_string().encode_utf16().collect()))
}
