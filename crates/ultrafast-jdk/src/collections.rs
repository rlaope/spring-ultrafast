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

const SINGLETON: &str = "java.util.Collections$SingletonSet";
const SINGLETON_ITERATOR: &str = "java.util.Collections$1";

pub fn collections_type(heap: &mut Heap) {
    use ultrafast_translate::runtime::VirtualAdapter;
    heap.set_parents("java.util.Collections", &["java.lang.Object"]);
    collection_type(heap);
    heap.set_parents("java.util.Set", &[COLLECTION]);
    heap.set_parents(
        "java.util.AbstractSet",
        &["java.util.AbstractCollection", "java.util.Set"],
    );
    heap.set_parents("java.util.AbstractCollection", &[COLLECTION]);
    heap.set_parents(
        SINGLETON,
        &["java.util.AbstractSet", "java.io.Serializable"],
    );
    heap.set_parents(SINGLETON_ITERATOR, &[ITERATOR]);
    let slots: [(&str, VirtualAdapter); 9] = [
        ("add(java.lang.Object)", singleton_add),
        ("remove(java.lang.Object)", singleton_remove),
        ("contains(java.lang.Object)", singleton_contains),
        ("iterator()", singleton_iterator),
        ("size()", singleton_size),
        ("toArray()", singleton_array),
        ("equals(java.lang.Object)", singleton_equals),
        ("hashCode()", singleton_hash),
        ("toString()", text),
    ];
    for (slot, adapter) in slots {
        heap.register_virtual(SINGLETON, slot, adapter);
    }
    heap.register_virtual(SINGLETON_ITERATOR, "hasNext()", singleton_has_next);
    heap.register_virtual(SINGLETON_ITERATOR, "next()", singleton_next);
}

pub fn singleton(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [item] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    collections_type(heap);
    let set = heap.object(SINGLETON, &[]);
    heap.set_native_traced(set, item, |item, visit| visit(*item))?;
    Ok(set)
}

fn singleton_add(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw(UNSUPPORTED))
}

fn singleton_remove(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    if singleton_contains(heap, receiver, args)? == Value::Boolean(true) {
        Err(heap.throw(UNSUPPORTED))
    } else {
        Ok(Value::Boolean(false))
    }
}

fn singleton_contains(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [candidate] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let element = *heap.native_mut::<Value>(receiver)?;
    if candidate == Value::Null {
        Ok(Value::Boolean(element == Value::Null))
    } else {
        heap.invoke_virtual(candidate, "equals(java.lang.Object)", &[element])
    }
}

fn singleton_size(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(1))
}

fn singleton_array(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let element = *heap.native_mut::<Value>(receiver)?;
    let array = heap.array("java.lang.Object", 1)?;
    heap.array_put(array, 0, element)?;
    Ok(array)
}

fn singleton_iterator(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let item = *heap.native_mut::<Value>(receiver)?;
    let iterator = heap.object(SINGLETON_ITERATOR, &[]);
    heap.set_native_traced(iterator, Some(item), |item, visit| {
        item.iter().copied().for_each(visit);
    })?;
    Ok(iterator)
}

fn singleton_has_next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        heap.native_mut::<Option<Value>>(receiver)?.is_some(),
    ))
}

fn singleton_next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.native_mut::<Option<Value>>(receiver)?
        .take()
        .ok_or_else(|| heap.throw(NO_ELEMENT))
}

fn singleton_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let element = *heap.native_mut::<Value>(receiver)?;
    super::objects::object_hash(heap, element).map(Value::Int)
}

fn singleton_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, "java.util.Set")
        || heap.invoke_virtual(other, "size()", &[])? != Value::Int(1)
    {
        return Ok(Value::Boolean(false));
    }
    let result: JavaResult = (|| {
        let it = iterator_of(heap, other)?;
        while has_next(heap, it)? {
            let value = next(heap, it)?;
            if singleton_contains(heap, receiver, &[value])? != Value::Boolean(true) {
                return Ok(Value::Boolean(false));
            }
        }
        Ok(Value::Boolean(true))
    })();
    if let Err(error) = result
        && (heap.is_instance(error.0, "java.lang.ClassCastException")
            || heap.is_instance(error.0, "java.lang.NullPointerException"))
    {
        Ok(Value::Boolean(false))
    } else {
        result
    }
}
