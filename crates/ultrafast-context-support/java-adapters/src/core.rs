//! Spring Core utilities over the translated Java heap.

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn assert_type(heap: &mut Heap) {
    heap.set_parents("org.springframework.util.Assert", &["java.lang.Object"]);
}

fn check(heap: &mut Heap, passes: bool, message: Value, class: &str) -> JavaResult {
    if passes {
        return Ok(Value::Void);
    }
    let thrown = heap.throw(class);
    heap.initialize_throwable(thrown.0, message, None)?;
    Err(thrown)
}

pub fn assert_state(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Boolean(passes), message] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    check(heap, *passes, *message, "java.lang.IllegalStateException")
}

pub fn assert_not_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [value, message] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    check(
        heap,
        *value != Value::Null,
        *message,
        "java.lang.IllegalArgumentException",
    )
}
