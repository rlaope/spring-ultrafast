//! Shared collection interfaces and adapters for Java's iterator protocol.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub(super) const COLLECTION: &str = "java.util.Collection";
pub(super) const ITERATOR: &str = "java.util.Iterator";
pub(super) const CONCURRENT: &str = "java.util.ConcurrentModificationException";
pub(super) const NO_ELEMENT: &str = "java.util.NoSuchElementException";
pub(super) const UNSUPPORTED: &str = "java.lang.UnsupportedOperationException";

pub fn collection_type(heap: &mut Heap) {
    heap.set_parents(COLLECTION, &["java.lang.Iterable"]);
}

pub fn concurrent_modification_type(heap: &mut Heap) {
    heap.set_parents(CONCURRENT, &["java.lang.RuntimeException"]);
}

pub fn unsupported_operation_type(heap: &mut Heap) {
    heap.set_parents(UNSUPPORTED, &["java.lang.RuntimeException"]);
}

/// A mapped interface declares a slot without a method body. Java and native
/// implementations register on concrete receivers, not the interface itself.
pub fn abstract_slot(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw("java.lang.AbstractMethodError"))
}

pub(super) fn iterator_of(heap: &mut Heap, source: Value) -> JavaResult {
    heap.invoke_virtual(source, "iterator()", &[])
}

pub(super) fn has_next(heap: &mut Heap, iterator: Value) -> JavaResult<bool> {
    match heap.invoke_virtual(iterator, "hasNext()", &[])? {
        Value::Boolean(has) => Ok(has),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub(super) fn next(heap: &mut Heap, iterator: Value) -> JavaResult {
    heap.invoke_virtual(iterator, "next()", &[])
}

pub(super) fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let iterator = iterator_of(heap, receiver)?;
    let mut result = vec![u16::from(b'[')];
    let mut first = true;
    while has_next(heap, iterator)? {
        if !first {
            result.extend(", ".encode_utf16());
        }
        first = false;
        let item = next(heap, iterator)?;
        if item == receiver {
            result.extend("(this Collection)".encode_utf16());
        } else {
            let display = super::objects::text(heap, &[item])?;
            if display == Value::Null {
                result.extend("null".encode_utf16());
            } else {
                result.extend(super::string_units(heap, display)?);
            }
        }
    }
    result.push(u16::from(b']'));
    Ok(heap.string(result))
}
