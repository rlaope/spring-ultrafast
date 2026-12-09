//! Spring Data's heap-backed pagination and Optional helpers.
#![forbid(unsafe_code)]

mod page;
pub mod repository;
pub use page::*;

use ultrafast_jdk::optional;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn optionals_type(heap: &mut Heap) {
    heap.set_parents(
        "org.springframework.data.util.Optionals",
        &["java.lang.Object"],
    );
    optional::optional_type(heap);
}

pub fn map_if_all_present(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [left, right, callback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if left == Value::Null || right == Value::Null {
        return Err(argument(heap, "Optional must not be null"));
    }
    if callback == Value::Null {
        return Err(argument(heap, "BiFunction must not be null"));
    }
    if optional::is_empty(heap, left, &[])? == Value::Boolean(true)
        || optional::is_empty(heap, right, &[])? == Value::Boolean(true)
    {
        return optional::empty(heap, &[]);
    }
    let left = optional::get(heap, left, &[])?;
    let right = optional::get(heap, right, &[])?;
    let result = heap.invoke_virtual(
        callback,
        "apply(java.lang.Object,java.lang.Object)",
        &[left, right],
    )?;
    optional::of_nullable(heap, &[result])
}

fn argument(heap: &mut Heap, message: &str) -> ultrafast_translate::runtime::Thrown {
    heap.throw_with_message("java.lang.IllegalArgumentException", message)
}
