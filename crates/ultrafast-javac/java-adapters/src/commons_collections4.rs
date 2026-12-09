//! Iterator and map helpers from Apache Commons Collections 4.x.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn collection_utils_type(heap: &mut Heap) {
    heap.set_parents(
        "org.apache.commons.collections4.CollectionUtils",
        &["java.lang.Object"],
    );
}

pub fn map_utils_type(heap: &mut Heap) {
    heap.set_parents(
        "org.apache.commons.collections4.MapUtils",
        &["java.lang.Object"],
    );
}

pub fn add_all_iterator(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [collection, iterator] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if collection == Value::Null {
        return Err(heap.throw_with_message("java.lang.NullPointerException", "collection"));
    }
    if iterator == Value::Null {
        return Err(heap.throw_with_message("java.lang.NullPointerException", "iterator"));
    }
    let mut changed = false;
    loop {
        match heap.invoke_virtual(iterator, "hasNext()", &[])? {
            Value::Boolean(true) => (),
            Value::Boolean(false) => return Ok(Value::Boolean(changed)),
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
        let item = heap.invoke_virtual(iterator, "next()", &[])?;
        let Value::Boolean(added) =
            heap.invoke_virtual(collection, "add(java.lang.Object)", &[item])?
        else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        changed |= added;
    }
}

fn lookup(heap: &mut Heap, map: Value, key: Value, fallback: Value) -> JavaResult {
    if map == Value::Null {
        return Ok(fallback);
    }
    let value = heap.invoke_virtual(map, "get(java.lang.Object)", &[key])?;
    Ok(if value == Value::Null {
        fallback
    } else {
        value
    })
}

pub fn get_object(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [map, key] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    lookup(heap, map, key, Value::Null)
}

pub fn get_object_default(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [map, key, fallback] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    lookup(heap, map, key, fallback)
}
