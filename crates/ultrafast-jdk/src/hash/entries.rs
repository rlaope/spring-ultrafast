//! Stable node-backed Map.Entry values and the entry-set cursor ABI.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::{
    LINKED_MAP, OBJECT, SET, objects, protocol, register, single, sorted, table, tree::Id,
};

const ENTRY: &str = "java.util.Map.Entry";
const HASH_ENTRY: &str = "java.util.HashMap$Node";
const LINKED_ENTRY: &str = "java.util.LinkedHashMap$Entry";
const TREE_BIN_ENTRY: &str = "java.util.HashMap$TreeNode";
const SORTED_ENTRY: &str = "java.util.TreeMap$Entry";
const HASH_SET: &str = "java.util.HashMap$EntrySet";
const LINKED_SET: &str = "java.util.LinkedHashMap$LinkedEntrySet";
const SORTED_SET: &str = "java.util.TreeMap$EntrySet";
const SORTED_KEYS: &str = "java.util.TreeMap$KeySet";
const HASH_ITER: &str = "java.util.HashMap$EntryIterator";
const LINKED_ITER: &str = "java.util.LinkedHashMap$LinkedEntryIterator";
const SORTED_ITER: &str = "java.util.TreeMap$EntryIterator";
const SORTED_KEY_ITER: &str = "java.util.TreeMap$KeyIterator";

#[derive(Clone, Copy)]
pub(super) struct Pair {
    pub key: Value,
    pub value: Value,
}

enum Entry {
    Hash { map: Value, id: Id },
    Owned(Pair),
}

impl Entry {
    fn trace(&self, visit: &mut dyn FnMut(Value)) {
        match *self {
            Self::Hash { map, .. } => visit(map),
            Self::Owned(Pair { key, value }) => {
                visit(key);
                visit(value);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct View {
    map: Value,
    keys: bool,
}

struct Cursor {
    view: View,
    revision: i32,
    order: std::vec::IntoIter<Id>,
}

pub(super) fn entry_type(heap: &mut Heap) {
    heap.set_parents(ENTRY, &[OBJECT]);
}

pub(super) fn register_entries(heap: &mut Heap) {
    entry_type(heap);
    heap.set_parents(HASH_ENTRY, &[OBJECT, ENTRY]);
    heap.set_parents(LINKED_ENTRY, &[HASH_ENTRY]);
    heap.set_parents(TREE_BIN_ENTRY, &[LINKED_ENTRY]);
    heap.set_parents(SORTED_ENTRY, &[OBJECT, ENTRY]);
    for class in [HASH_ENTRY, SORTED_ENTRY] {
        register(
            heap,
            class,
            &[
                ("getKey()", get_key),
                ("getValue()", get_value),
                ("setValue(java.lang.Object)", set_value),
                ("equals(java.lang.Object)", equals),
                ("hashCode()", hash),
                ("toString()", text),
            ],
        );
    }
    for class in [HASH_SET, LINKED_SET, SORTED_SET, SORTED_KEYS] {
        heap.set_parents(class, &["java.util.AbstractSet", SET]);
        register(
            heap,
            class,
            &[
                ("iterator()", iterator),
                ("size()", size),
                ("contains(java.lang.Object)", contains),
                ("remove(java.lang.Object)", remove),
                ("add(java.lang.Object)", super::unsupported),
                ("toArray()", as_array),
                ("equals(java.lang.Object)", super::set_equals),
                ("hashCode()", super::set_hash),
                ("toString()", protocol::text),
            ],
        );
    }
    for class in [HASH_ITER, LINKED_ITER, SORTED_ITER, SORTED_KEY_ITER] {
        heap.set_parents(class, &[protocol::ITERATOR]);
        register(heap, class, &[("hasNext()", has_next), ("next()", next)]);
    }
}

pub(super) fn new_sorted_node(heap: &mut Heap, pair: Pair) -> JavaResult {
    let value = heap.object(SORTED_ENTRY, &[]);
    heap.set_native_traced(value, Entry::Owned(pair), Entry::trace)?;
    Ok(value)
}

pub(super) fn replace_pair(heap: &mut Heap, node: Value, pair: Pair) -> JavaResult<()> {
    heap.set_native_traced(node, Entry::Owned(pair), Entry::trace)
}

fn expose_node(heap: &mut Heap, map: Value, id: Id) -> JavaResult {
    if sorted::is_sorted(heap, map) {
        return Ok(sorted::state(heap, map)?.nodes[id]);
    }
    let t = table::table(heap, map)?;
    if let Some(value) = t.entry(id).view {
        return Ok(value);
    }
    let class = if t.is_tree_node(id) {
        TREE_BIN_ENTRY
    } else if t.linked() {
        LINKED_ENTRY
    } else {
        HASH_ENTRY
    };
    let value = heap.object(class, &[]);
    heap.set_native_traced(value, Entry::Hash { map, id }, Entry::trace)?;
    table::table(heap, map)?.set_entry_view(id, value);
    Ok(value)
}

pub(super) fn pair(heap: &mut Heap, node: Value) -> JavaResult<Pair> {
    match *heap.native_mut::<Entry>(node)? {
        Entry::Owned(pair) => Ok(pair),
        Entry::Hash { map, id } => {
            let entry = table::table(heap, map)?.entry(id);
            Ok(Pair {
                key: entry.key,
                value: entry.value,
            })
        }
    }
}

pub(super) fn pair_at(heap: &mut Heap, map: Value, id: Id) -> JavaResult<Pair> {
    if sorted::is_sorted(heap, map) {
        let node = sorted::state(heap, map)?.nodes[id];
        pair(heap, node)
    } else {
        let entry = table::table(heap, map)?.entry(id);
        Ok(Pair {
            key: entry.key,
            value: entry.value,
        })
    }
}

pub(super) fn set_value(heap: &mut Heap, node: Value, args: &[Value]) -> JavaResult {
    let value = single(heap, args)?;
    match heap.native_mut::<Entry>(node)? {
        Entry::Owned(pair) => Ok(std::mem::replace(&mut pair.value, value)),
        &mut Entry::Hash { map, id } => Ok(table::table(heap, map)?.set_value(id, value)),
    }
}

fn get_key(heap: &mut Heap, node: Value, _: &[Value]) -> JavaResult {
    Ok(pair(heap, node)?.key)
}

fn get_value(heap: &mut Heap, node: Value, _: &[Value]) -> JavaResult {
    Ok(pair(heap, node)?.value)
}

fn hash(heap: &mut Heap, node: Value, _: &[Value]) -> JavaResult {
    let Pair { key, value } = pair(heap, node)?;
    Ok(Value::Int(
        objects::object_hash(heap, key)? ^ objects::object_hash(heap, value)?,
    ))
}

fn text(heap: &mut Heap, node: Value, _: &[Value]) -> JavaResult {
    let Pair { key, value } = pair(heap, node)?;
    let mut units = Vec::new();
    for (item, sep) in [(key, true), (value, false)] {
        let s = objects::text(heap, &[item])?;
        if s == Value::Null {
            units.extend("null".encode_utf16());
        } else {
            units.extend(super::super::string_units(heap, s)?);
        }
        if sep {
            units.push(u16::from(b'='));
        }
    }
    Ok(heap.string(units))
}

fn equals(heap: &mut Heap, node: Value, args: &[Value]) -> JavaResult {
    let other = single(heap, args)?;
    if other == node {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, ENTRY) {
        return Ok(Value::Boolean(false));
    }
    let rhs_key = heap.invoke_virtual(other, "getKey()", &[])?;
    let key = pair(heap, node)?.key;
    if objects::equal(heap, key, rhs_key)? != Value::Boolean(true) {
        return Ok(Value::Boolean(false));
    }
    let rhs_value = heap.invoke_virtual(other, "getValue()", &[])?;
    let value = pair(heap, node)?.value;
    objects::equal(heap, value, rhs_value)
}

pub(super) fn map_entries(heap: &mut Heap, map: Value, _: &[Value]) -> JavaResult {
    if sorted::is_sorted(heap, map) {
        sorted_view(heap, map, false)
    } else {
        let t = table::table(heap, map)?;
        if let Some(view) = t.entry_set {
            return Ok(view);
        }
        let class = if t.linked() { LINKED_SET } else { HASH_SET };
        let view = heap.object(class, &[]);
        heap.set_native_traced(view, View { map, keys: false }, |view, visit| {
            visit(view.map)
        })?;
        table::table(heap, map)?.entry_set = Some(view);
        Ok(view)
    }
}

pub(super) fn sorted_keys(heap: &mut Heap, map: Value, _: &[Value]) -> JavaResult {
    sorted_view(heap, map, true)
}

fn sorted_view(heap: &mut Heap, map: Value, keys: bool) -> JavaResult {
    let state = sorted::state(heap, map)?;
    if let Some(view) = if keys { state.key_set } else { state.entry_set } {
        return Ok(view);
    }
    let view = heap.object(if keys { SORTED_KEYS } else { SORTED_SET }, &[]);
    heap.set_native_traced(view, View { map, keys }, |view, visit| visit(view.map))?;
    let state = sorted::state(heap, map)?;
    if keys {
        state.key_set = Some(view);
    } else {
        state.entry_set = Some(view);
    }
    Ok(view)
}

pub(super) fn order(heap: &mut Heap, map: Value) -> JavaResult<(i32, Vec<Id>)> {
    if sorted::is_sorted(heap, map) {
        let state = sorted::state(heap, map)?;
        Ok((state.revision, state.order()))
    } else {
        let t = table::table(heap, map)?;
        Ok((t.revision, t.order()))
    }
}

pub(super) fn revision(heap: &mut Heap, map: Value) -> JavaResult<i32> {
    if sorted::is_sorted(heap, map) {
        Ok(sorted::state(heap, map)?.revision)
    } else {
        Ok(table::table(heap, map)?.revision)
    }
}

fn iterator(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let view = *heap.native_mut::<View>(receiver)?;
    let (revision, order) = order(heap, view.map)?;
    let class = if view.keys {
        SORTED_KEY_ITER
    } else if sorted::is_sorted(heap, view.map) {
        SORTED_ITER
    } else if heap.is_instance(view.map, LINKED_MAP) {
        LINKED_ITER
    } else {
        HASH_ITER
    };
    let iter = heap.object(class, &[]);
    heap.set_native_traced(
        iter,
        Cursor {
            view,
            revision,
            order: order.into_iter(),
        },
        |cursor, visit| visit(cursor.view.map),
    )?;
    Ok(iter)
}

fn has_next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        heap.native_mut::<Cursor>(receiver)?.order.len() != 0,
    ))
}

fn next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let state = heap.native_mut::<Cursor>(receiver)?;
    let (view, expected) = (state.view, state.revision);
    let exhausted = state.order.len() == 0;
    if exhausted && sorted::is_sorted(heap, view.map) {
        return Err(heap.throw(protocol::NO_ELEMENT));
    }
    if revision(heap, view.map)? != expected {
        return Err(heap.throw(protocol::CONCURRENT));
    }
    let id = heap
        .native_mut::<Cursor>(receiver)?
        .order
        .next()
        .ok_or_else(|| heap.throw(protocol::NO_ELEMENT))?;
    if view.keys {
        Ok(pair_at(heap, view.map, id)?.key)
    } else {
        expose_node(heap, view.map, id)
    }
}

fn size(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let view = *heap.native_mut::<View>(receiver)?;
    super::size(heap, view.map, args)
}

fn query_id(heap: &mut Heap, view: View, candidate: Value) -> JavaResult<Option<Id>> {
    let key = if view.keys {
        candidate
    } else {
        if !heap.is_instance(candidate, ENTRY) {
            return Ok(None);
        }
        heap.invoke_virtual(candidate, "getKey()", &[])?
    };
    let id = if sorted::is_sorted(heap, view.map) {
        sorted::find(heap, view.map, key)?
    } else {
        table::find(heap, view.map, key)?
    };
    if let Some(id) = id
        && !view.keys
    {
        let rev = revision(heap, view.map)?;
        let expected = heap.invoke_virtual(candidate, "getValue()", &[])?;
        if revision(heap, view.map)? != rev {
            return Err(heap.throw(protocol::CONCURRENT));
        }
        let actual = pair_at(heap, view.map, id)?.value;
        let equal = objects::equal(heap, actual, expected)? == Value::Boolean(true);
        if revision(heap, view.map)? != rev {
            return Err(heap.throw(protocol::CONCURRENT));
        }
        return Ok(equal.then_some(id));
    }
    Ok(id)
}

fn contains(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let candidate = single(heap, args)?;
    let view = *heap.native_mut::<View>(receiver)?;
    Ok(Value::Boolean(query_id(heap, view, candidate)?.is_some()))
}

fn remove(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let candidate = single(heap, args)?;
    let view = *heap.native_mut::<View>(receiver)?;
    let Some(id) = query_id(heap, view, candidate)? else {
        return Ok(Value::Boolean(false));
    };
    if sorted::is_sorted(heap, view.map) {
        sorted::delete(heap, view.map, id)?;
    } else {
        table::remove_id(heap, view.map, id)?;
    }
    Ok(Value::Boolean(true))
}

fn as_array(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let view = *heap.native_mut::<View>(receiver)?;
    let (_, order) = order(heap, view.map)?;
    let array = heap.array(OBJECT, order.len() as i32)?;
    for (i, id) in order.into_iter().enumerate() {
        let value = if view.keys {
            pair_at(heap, view.map, id)?.key
        } else {
            expose_node(heap, view.map, id)?
        };
        heap.array_put(array, i as i32, value)?;
    }
    Ok(array)
}
