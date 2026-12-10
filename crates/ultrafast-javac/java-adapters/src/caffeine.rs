//! The default (unbounded, manually populated) Caffeine cache on the Java heap.
use std::collections::BTreeMap;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const BUILDER: &str = "com.github.benmanes.caffeine.cache.Caffeine";
const CACHE: &str = "com.github.benmanes.caffeine.cache.Cache";
const LOCAL: &str =
    "com.github.benmanes.caffeine.cache.UnboundedLocalCache.UnboundedLocalManualCache";
const LOCAL_BINARY: &str =
    "com.github.benmanes.caffeine.cache.UnboundedLocalCache$UnboundedLocalManualCache";

#[derive(Default)]
struct Cache {
    buckets: BTreeMap<i32, Vec<(Value, Value)>>,
    loading: BTreeMap<i32, Vec<Value>>,
}

pub fn cache_type(heap: &mut Heap) {
    heap.set_parents(CACHE, &["java.lang.Object"]);
    heap.set_parents(LOCAL, &["java.lang.Object", CACHE, "java.io.Serializable"]);
    heap.set_class_names(LOCAL, LOCAL_BINARY, "UnboundedLocalManualCache");
}

pub fn builder_type(heap: &mut Heap) {
    heap.set_parents(BUILDER, &["java.lang.Object"]);
    cache_type(heap);
}

pub fn new_builder(heap: &mut Heap, _: &[Value]) -> JavaResult {
    Ok(heap.object(BUILDER, &[]))
}

pub fn build(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    let cache = heap.object(LOCAL, &[]);
    heap.set_native_traced(cache, Cache::default(), |state, visit| {
        for &(key, value) in state.buckets.values().flatten() {
            visit(key);
            visit(value);
        }
        state.loading.values().flatten().copied().for_each(visit);
    })?;
    Ok(cache)
}

fn hash(heap: &mut Heap, key: Value) -> JavaResult<i32> {
    if key == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    match heap.invoke_virtual(key, "hashCode()", &[])? {
        Value::Int(code) => Ok(code),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn equal(heap: &mut Heap, key: Value, stored: Value) -> JavaResult<bool> {
    if key == stored {
        return Ok(true);
    }
    match heap.invoke_virtual(key, "equals(java.lang.Object)", &[stored])? {
        Value::Boolean(equal) => Ok(equal),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn lookup(
    heap: &mut Heap,
    receiver: Value,
    key: Value,
    hash: i32,
) -> JavaResult<Option<(Value, Value)>> {
    // Leave native data unborrowed while Java equals() can execute on the same heap.
    let bucket = heap
        .native_mut::<Cache>(receiver)?
        .buckets
        .get(&hash)
        .cloned()
        .unwrap_or_default();
    for (stored, value) in bucket {
        if equal(heap, key, stored)? {
            return Ok(Some((stored, value)));
        }
    }
    Ok(None)
}

fn check_loading(heap: &mut Heap, receiver: Value, key: Value, hash: i32) -> JavaResult<()> {
    let pending = heap
        .native_mut::<Cache>(receiver)?
        .loading
        .get(&hash)
        .cloned()
        .unwrap_or_default();
    for stored in pending {
        if equal(heap, key, stored)? {
            return Err(
                heap.throw_with_message("java.lang.IllegalStateException", "Recursive update")
            );
        }
    }
    Ok(())
}

fn one(heap: &mut Heap, args: &[Value]) -> JavaResult<Value> {
    match args {
        &[key] => Ok(key),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn get_if_present(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = one(heap, args)?;
    let hash = hash(heap, key)?;
    Ok(lookup(heap, receiver, key, hash)?.map_or(Value::Null, |entry| entry.1))
}

pub fn get(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [key, function] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if function == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let hash = hash(heap, key)?;
    if let Some((_, value)) = lookup(heap, receiver, key, hash)? {
        return Ok(value);
    }
    check_loading(heap, receiver, key, hash)?;
    heap.native_mut::<Cache>(receiver)?
        .loading
        .entry(hash)
        .or_default()
        .push(key);
    let result = heap.invoke_virtual(function, "apply(java.lang.Object)", &[key]);
    let state = heap.native_mut::<Cache>(receiver)?;
    if let Some(pending) = state.loading.get_mut(&hash) {
        pending.retain(|&candidate| candidate != key);
        if pending.is_empty() {
            state.loading.remove(&hash);
        }
    }
    let value = result?;
    if value != Value::Null {
        state.buckets.entry(hash).or_default().push((key, value));
    }
    Ok(value)
}

pub fn put(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [key, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if value == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let hash = hash(heap, key)?;
    check_loading(heap, receiver, key, hash)?;
    let old = lookup(heap, receiver, key, hash)?.map(|entry| entry.0);
    let bucket = heap
        .native_mut::<Cache>(receiver)?
        .buckets
        .entry(hash)
        .or_default();
    if let Some(entry) = bucket.iter_mut().find(|entry| Some(entry.0) == old) {
        entry.1 = value;
    } else {
        bucket.push((key, value));
    }
    Ok(Value::Void)
}

pub fn invalidate(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = one(heap, args)?;
    let hash = hash(heap, key)?;
    check_loading(heap, receiver, key, hash)?;
    if let Some((stored, _)) = lookup(heap, receiver, key, hash)? {
        let buckets = &mut heap.native_mut::<Cache>(receiver)?.buckets;
        if let Some(bucket) = buckets.get_mut(&hash) {
            bucket.retain(|entry| entry.0 != stored);
            if bucket.is_empty() {
                buckets.remove(&hash);
            }
        }
    }
    Ok(Value::Void)
}

pub fn invalidate_all(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let cache = heap.native_mut::<Cache>(receiver)?;
    if !cache.loading.is_empty() {
        return Err(heap.throw_with_message("java.lang.IllegalStateException", "Recursive update"));
    }
    cache.buckets.clear();
    Ok(Value::Void)
}

pub fn estimated_size(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let count: usize = heap
        .native_mut::<Cache>(receiver)?
        .buckets
        .values()
        .map(Vec::len)
        .sum();
    Ok(Value::Long(count as i64))
}

pub fn clean_up(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    // The default unbounded cache has no asynchronous maintenance queues.
    heap.native_mut::<Cache>(receiver)?;
    Ok(Value::Void)
}
