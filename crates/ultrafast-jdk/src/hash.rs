//! HashMap, HashSet, and LinkedHashSet over the Java heap's object protocol.
mod entries;
mod sorted;
mod table;
mod tree;

use ultrafast_translate::runtime::{Heap, JavaResult, Value, VirtualAdapter};

use self::table::{Table, table};
use super::{collections as protocol, objects};

const HASH_MAP: &str = "java.util.HashMap";
const LINKED_MAP: &str = "java.util.LinkedHashMap";
const HASH_SET: &str = "java.util.HashSet";
const LINKED_SET: &str = "java.util.LinkedHashSet";
const MAP: &str = "java.util.Map";
const SET: &str = "java.util.Set";
const KEY_SET: &str = "java.util.HashMap$KeySet";
const LINKED_KEY_SET: &str = "java.util.LinkedHashMap$LinkedKeySet";
const ITERATOR: &str = "java.util.HashMap$KeyIterator";
const LINKED_ITERATOR: &str = "java.util.LinkedHashMap$LinkedKeyIterator";
const OBJECT: &str = "java.lang.Object";

const COMPACT_COLLECTION_SIZING: bool = include!(concat!(env!("OUT_DIR"), "/hash_sizing.rs"));

pub fn map_type(heap: &mut Heap) {
    heap.set_parents(MAP, &[OBJECT]);
}

pub fn set_type(heap: &mut Heap) {
    protocol::collection_type(heap);
    heap.set_parents(SET, &[protocol::COLLECTION]);
}

fn register(heap: &mut Heap, class: &str, slots: &[(&str, VirtualAdapter)]) {
    for &(slot, adapter) in slots {
        heap.register_virtual(class, slot, adapter);
    }
}

pub fn hash_map_type(heap: &mut Heap) {
    map_type(heap);
    set_type(heap);
    entries::register_entries(heap);
    heap.set_parents("java.util.AbstractMap", &[MAP]);
    heap.set_parents(
        HASH_MAP,
        &[
            "java.util.AbstractMap",
            MAP,
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
    register(
        heap,
        HASH_MAP,
        &[
            ("put(java.lang.Object,java.lang.Object)", map_put),
            ("get(java.lang.Object)", map_get),
            ("remove(java.lang.Object)", map_remove),
            ("containsKey(java.lang.Object)", map_has),
            ("size()", size),
            ("keySet()", key_set),
            ("entrySet()", entries::map_entries),
            ("equals(java.lang.Object)", map_equals),
            ("hashCode()", map_hash),
            ("toString()", map_text),
        ],
    );
    for keys in [KEY_SET, LINKED_KEY_SET] {
        heap.set_parents(keys, &["java.util.AbstractSet", SET]);
        register_set(heap, keys);
        heap.register_virtual(keys, "add(java.lang.Object)", unsupported);
    }
}

pub fn map_entry_type(heap: &mut Heap) {
    entries::entry_type(heap);
}

pub fn entry_set(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    entries::map_entries(heap, receiver, args)
}

pub fn tree_map_type(heap: &mut Heap) {
    sorted::map_type(heap);
}

pub fn initialize_tree_map(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    sorted::initialize(heap, receiver, args)
}

pub fn linked_map_type(heap: &mut Heap) {
    hash_map_type(heap);
    heap.set_parents(LINKED_MAP, &[HASH_MAP, MAP]);
}

pub fn hash_set_type(heap: &mut Heap) {
    set_type(heap);
    heap.set_parents("java.util.AbstractCollection", &[protocol::COLLECTION]);
    heap.set_parents(
        "java.util.AbstractSet",
        &["java.util.AbstractCollection", SET],
    );
    heap.set_parents(
        HASH_SET,
        &[
            "java.util.AbstractSet",
            SET,
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
    register_set(heap, HASH_SET);
    heap.register_virtual(HASH_SET, "add(java.lang.Object)", set_add);
}

pub fn linked_set_type(heap: &mut Heap) {
    hash_set_type(heap);
    heap.set_parents(LINKED_SET, &[HASH_SET]);
}

fn register_set(heap: &mut Heap, class: &str) {
    register(
        heap,
        class,
        &[
            ("contains(java.lang.Object)", set_has),
            ("remove(java.lang.Object)", set_remove),
            ("size()", set_size),
            ("iterator()", iterator),
            ("toArray()", set_array),
            ("equals(java.lang.Object)", set_equals),
            ("hashCode()", set_hash),
            ("toString()", protocol::text),
        ],
    );
    for iter in [ITERATOR, LINKED_ITERATOR] {
        heap.set_parents(iter, &[protocol::ITERATOR]);
        register(heap, iter, &[("hasNext()", has_next), ("next()", next)]);
    }
}

fn single(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn initialize_map(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.set_native_traced(receiver, Table::new(None, false), Table::trace)?;
    Ok(Value::Void)
}

pub fn initialize_linked_map(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.set_native_traced(receiver, Table::new(None, true), Table::trace)?;
    Ok(Value::Void)
}

pub(super) fn new_hash_set(heap: &mut Heap) -> JavaResult {
    hash_set_type(heap);
    let result = heap.object(HASH_SET, &[]);
    initialize_set(heap, result, &[])?;
    Ok(result)
}

pub fn initialize_set(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let linked = heap.is_instance(receiver, LINKED_SET);
    heap.set_native_traced(
        receiver,
        Table::new(linked.then_some(16), linked),
        Table::trace,
    )?;
    Ok(Value::Void)
}

pub fn initialize_set_with_collection(
    heap: &mut Heap,
    receiver: Value,
    args: &[Value],
) -> JavaResult {
    let source = single(heap, args)?;
    let Value::Int(size) = heap.invoke_virtual(source, "size()", &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let capacity = if COMPACT_COLLECTION_SIZING {
        ((f64::from(size.max(12)) / 0.75).ceil() as i32) as usize
    } else {
        ((size as f32 / 0.75) as i32).wrapping_add(1).max(16) as usize
    };
    heap.set_native_traced(receiver, Table::new(Some(capacity), false), Table::trace)?;
    let iterator = protocol::iterator_of(heap, source)?;
    while protocol::has_next(heap, iterator)? {
        let item = protocol::next(heap, iterator)?;
        heap.invoke_virtual(receiver, "add(java.lang.Object)", &[item])?;
    }
    Ok(Value::Void)
}

fn unsupported(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw(protocol::UNSUPPORTED))
}

fn map_put(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [key, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(table::put(heap, receiver, key, value)?.unwrap_or(Value::Null))
}

fn map_get(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    Ok(table::get(heap, receiver, key)?.map_or(Value::Null, |entry| entry.value))
}

fn map_has(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    Ok(Value::Boolean(table::get(heap, receiver, key)?.is_some()))
}

fn map_remove(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    Ok(table::remove(heap, receiver, key)?.unwrap_or(Value::Null))
}

fn size(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let len = if sorted::is_sorted(heap, receiver) {
        sorted::state(heap, receiver)?.size
    } else {
        table(heap, receiver)?.len
    };
    Ok(Value::Int(len as i32))
}

fn key_set(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    if let Some(set) = table(heap, receiver)?.key_set {
        return Ok(set);
    }
    let class = if table(heap, receiver)?.linked() {
        LINKED_KEY_SET
    } else {
        KEY_SET
    };
    let view = heap.object(class, &[]);
    heap.set_native_traced(view, receiver, |map, visit| visit(*map))?;
    table(heap, receiver)?.key_set = Some(view);
    Ok(view)
}

fn set_receiver(heap: &mut Heap, receiver: Value) -> JavaResult {
    if matches!(heap.class(receiver), Some(KEY_SET | LINKED_KEY_SET)) {
        Ok(*heap.native_mut::<Value>(receiver)?)
    } else {
        Ok(receiver)
    }
}

fn set_add(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    // Only membership is exposed on a set. The marker never leaves its table.
    Ok(Value::Boolean(
        table::put(heap, receiver, key, Value::Null)?.is_none(),
    ))
}

fn set_has(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let underlying = set_receiver(heap, receiver)?;
    map_has(heap, underlying, args)
}

fn set_remove(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    let underlying = set_receiver(heap, receiver)?;
    Ok(Value::Boolean(
        table::remove(heap, underlying, key)?.is_some(),
    ))
}

fn set_size(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let underlying = set_receiver(heap, receiver)?;
    size(heap, underlying, args)
}

fn set_array(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let underlying = set_receiver(heap, receiver)?;
    let t = table(heap, underlying)?;
    let keys: Vec<_> = t
        .order()
        .into_iter()
        .map(|index| t.entry(index).key)
        .collect();
    let array = heap.array(OBJECT, keys.len() as i32)?;
    for (index, key) in keys.into_iter().enumerate() {
        heap.array_put(array, index as i32, key)?;
    }
    Ok(array)
}

struct Cursor {
    table: Value,
    revision: i32,
    members: std::vec::IntoIter<tree::Id>,
}

fn iterator(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let underlying = set_receiver(heap, receiver)?;
    let t = table(heap, underlying)?;
    let class = if t.linked() {
        LINKED_ITERATOR
    } else {
        ITERATOR
    };
    let state = Cursor {
        table: underlying,
        revision: t.revision,
        members: t.order().into_iter(),
    };
    let iterator = heap.object(class, &[]);
    heap.set_native_traced(iterator, state, |cursor, visit| visit(cursor.table))?;
    Ok(iterator)
}

fn has_next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        heap.native_mut::<Cursor>(receiver)?.members.len() != 0,
    ))
}

fn next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let cursor = heap.native_mut::<Cursor>(receiver)?;
    let (underlying, revision) = (cursor.table, cursor.revision);
    if table(heap, underlying)?.revision != revision {
        return Err(heap.throw(protocol::CONCURRENT));
    }
    let id = heap
        .native_mut::<Cursor>(receiver)?
        .members
        .next()
        .ok_or_else(|| heap.throw(protocol::NO_ELEMENT))?;
    Ok(table(heap, underlying)?.entry(id).key)
}

fn set_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let iter = protocol::iterator_of(heap, receiver)?;
    let mut hash = 0i32;
    while protocol::has_next(heap, iter)? {
        let item = protocol::next(heap, iter)?;
        hash = hash.wrapping_add(objects::object_hash(heap, item)?);
    }
    Ok(Value::Int(hash))
}

fn set_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let other = single(heap, args)?;
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, SET) {
        return Ok(Value::Boolean(false));
    }
    let actual = heap.invoke_virtual(receiver, "size()", &[])?;
    if heap.invoke_virtual(other, "size()", &[])? != actual {
        return Ok(Value::Boolean(false));
    }
    let result: JavaResult = (|| {
        let iterator = protocol::iterator_of(heap, other)?;
        while protocol::has_next(heap, iterator)? {
            let key = protocol::next(heap, iterator)?;
            if heap.invoke_virtual(receiver, "contains(java.lang.Object)", &[key])?
                != Value::Boolean(true)
            {
                return Ok(Value::Boolean(false));
            }
        }
        Ok(Value::Boolean(true))
    })();
    equality_result(heap, result)
}

fn equality_result(heap: &Heap, result: JavaResult) -> JavaResult {
    if let Err(error) = result
        && (heap.is_instance(error.0, "java.lang.ClassCastException")
            || heap.is_instance(error.0, "java.lang.NullPointerException"))
    {
        Ok(Value::Boolean(false))
    } else {
        result
    }
}

fn walk_map(
    heap: &mut Heap,
    receiver: Value,
    mut visit: impl FnMut(&mut Heap, entries::Pair) -> JavaResult<bool>,
) -> JavaResult<bool> {
    let (revision, order) = entries::order(heap, receiver)?;
    for id in order {
        if entries::revision(heap, receiver)? != revision {
            return Err(heap.throw(protocol::CONCURRENT));
        }
        let entry = entries::pair_at(heap, receiver, id)?;
        if !visit(heap, entry)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn map_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let mut hash = 0i32;
    walk_map(heap, receiver, |heap, entry| {
        hash = hash.wrapping_add(
            objects::object_hash(heap, entry.key)? ^ objects::object_hash(heap, entry.value)?,
        );
        Ok(true)
    })?;
    Ok(Value::Int(hash))
}

fn map_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let other = single(heap, args)?;
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, MAP) {
        return Ok(Value::Boolean(false));
    }
    let count = size(heap, receiver, &[])?;
    if heap.invoke_virtual(other, "size()", &[])? != count {
        return Ok(Value::Boolean(false));
    }
    let result = walk_map(heap, receiver, |heap, entry| {
        let value = heap.invoke_virtual(other, "get(java.lang.Object)", &[entry.key])?;
        if entry.value == Value::Null {
            Ok(value == Value::Null
                && heap.invoke_virtual(other, "containsKey(java.lang.Object)", &[entry.key])?
                    == Value::Boolean(true))
        } else {
            Ok(
                heap.invoke_virtual(entry.value, "equals(java.lang.Object)", &[value])?
                    == Value::Boolean(true),
            )
        }
    })
    .map(Value::Boolean);
    equality_result(heap, result)
}

fn map_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let mut text = vec![u16::from(b'{')];
    walk_map(heap, receiver, |heap, item| {
        if text.len() > 1 {
            text.extend(", ".encode_utf16());
        }
        for (value, suffix) in [(item.key, Some(b'=')), (item.value, None)] {
            if value == receiver {
                text.extend("(this Map)".encode_utf16());
            } else {
                let display = objects::text(heap, &[value])?;
                if display == Value::Null {
                    text.extend("null".encode_utf16());
                } else {
                    text.extend(super::string_units(heap, display)?);
                }
            }
            text.extend(suffix.map(u16::from));
        }
        Ok(true)
    })?;
    text.push(u16::from(b'}'));
    Ok(heap.string(text))
}
