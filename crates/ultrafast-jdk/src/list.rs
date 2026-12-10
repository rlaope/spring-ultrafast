//! ArrayList and the two-element, null-rejecting List.of overload.
use ultrafast_translate::runtime::{Heap, JavaResult, Value, VirtualAdapter};

use super::{collections as protocol, objects};

const ARRAY: &str = "java.util.ArrayList";
const LIST: &str = "java.util.List";
const FIXED: &str = "java.util.ImmutableCollections$List12";
const LIST_N: &str = "java.util.ImmutableCollections$ListN";
const EMPTY_NULLABLE: &str = "java.util.ImmutableCollections#EMPTY_LIST_NULLS";
const ARRAY_ITERATOR: &str = "java.util.ArrayList$Itr";
const FIXED_ITERATOR: &str = "java.util.ImmutableCollections$ListItr";
const OBJECT: &str = "java.lang.Object";

// The backing array is a heap reference rather than a borrowed or cloned Vec.
// If an equals callback grows the list, OpenJDK's in-flight search still reads
// its original backing array; writes without growth remain visible to it.
#[derive(Clone, Copy)]
struct State {
    backing: Value,
    capacity: i32,
    len: i32,
    modifications: i32,
}

#[derive(Clone, Copy)]
struct Cursor {
    list: Value,
    next: i32,
    expected: i32,
}

pub fn list_type(heap: &mut Heap) {
    heap.set_parents(LIST, &[protocol::COLLECTION]);
    protocol::collection_type(heap);
    heap.set_parents(
        FIXED,
        &[LIST, "java.util.RandomAccess", "java.io.Serializable"],
    );
    register(heap, FIXED, FIXED_ITERATOR, immutable, immutable);
    heap.set_parents(
        LIST_N,
        &[LIST, "java.util.RandomAccess", "java.io.Serializable"],
    );
    register(heap, LIST_N, FIXED_ITERATOR, immutable, immutable);
}

pub fn array_list_type(heap: &mut Heap) {
    // ArrayList may be the only List-family name present in source.
    list_type(heap);
    heap.set_parents(
        ARRAY,
        &[
            "java.util.AbstractList",
            LIST,
            "java.util.RandomAccess",
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
    heap.set_parents(
        "java.util.AbstractList",
        &["java.util.AbstractCollection", LIST],
    );
    heap.set_parents("java.util.AbstractCollection", &[protocol::COLLECTION]);
    register(heap, ARRAY, ARRAY_ITERATOR, add, add_all);
}

fn register(
    heap: &mut Heap,
    class: &str,
    iter: &str,
    push: VirtualAdapter,
    extend: VirtualAdapter,
) {
    heap.set_parents(iter, &[protocol::ITERATOR]);
    for (slot, adapter) in [
        ("add(java.lang.Object)", push),
        ("addAll(java.util.Collection)", extend),
        ("contains(java.lang.Object)", contains),
        ("get(int)", get),
        ("size()", size),
        ("iterator()", iterator),
        ("toArray()", to_array),
        ("toArray(java.lang.Object[])", to_array_typed),
        ("equals(java.lang.Object)", equals),
        ("hashCode()", hash_code),
        ("toString()", protocol::text),
    ] {
        heap.register_virtual(class, slot, adapter);
    }
    heap.register_virtual(iter, "hasNext()", has_next);
    heap.register_virtual(iter, "next()", next);
}

fn trace_list(state: &State, visit: &mut dyn FnMut(Value)) {
    visit(state.backing);
}

pub fn initialize(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.set_native_traced(
        receiver,
        State {
            backing: Value::Null,
            capacity: 0,
            len: 0,
            modifications: 0,
        },
        trace_list,
    )?;
    Ok(Value::Void)
}

pub fn of_two(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [a, b] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if a == Value::Null || b == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let array = heap.array(OBJECT, 2)?;
    heap.array_put(array, 0, a)?;
    heap.array_put(array, 1, b)?;
    let list = heap.object(FIXED, &[]);
    heap.set_native_traced(
        list,
        State {
            backing: array,
            capacity: 2,
            len: 2,
            modifications: 0,
        },
        trace_list,
    )?;
    Ok(list)
}

pub(super) fn new_array_list(heap: &mut Heap) -> JavaResult {
    array_list_type(heap);
    let list = heap.object(ARRAY, &[]);
    initialize(heap, list, &[])?;
    Ok(list)
}

pub(super) fn unmodifiable_nullable(heap: &mut Heap, items: &[Value]) -> JavaResult {
    if items.is_empty()
        && let Ok(empty) = heap.get_static(EMPTY_NULLABLE)
    {
        return Ok(empty);
    }
    let len = i32::try_from(items.len()).map_err(|_| heap.throw("java.lang.OutOfMemoryError"))?;
    let backing = heap.array(OBJECT, len)?;
    for (i, &item) in items.iter().enumerate() {
        heap.array_put(backing, i as i32, item)?;
    }
    let list = heap.object(LIST_N, &[]);
    heap.set_native_traced(
        list,
        State {
            backing,
            capacity: len,
            len,
            modifications: 0,
        },
        trace_list,
    )?;
    if items.is_empty() {
        heap.set_static(EMPTY_NULLABLE, list);
    }
    Ok(list)
}

pub(super) fn is_array_list(heap: &Heap, receiver: Value) -> bool {
    heap.is_instance(receiver, ARRAY)
}

/// ArrayList's late-binding spliterator checks modCount after each advance
/// in short-circuit mode, or once after the entire bulk traversal.
pub(super) fn traverse_array_list(
    heap: &mut Heap,
    receiver: Value,
    short_circuit: bool,
    mut visit: impl FnMut(&mut Heap, Value) -> JavaResult<bool>,
) -> JavaResult<()> {
    let snapshot = state(heap, receiver)?;
    for i in 0..snapshot.len {
        let item = heap.array_get(snapshot.backing, i)?;
        let stop = visit(heap, item)?;
        if short_circuit {
            check_revision(heap, receiver, snapshot)?;
        }
        if stop {
            break;
        }
    }
    if !short_circuit {
        check_revision(heap, receiver, snapshot)?;
    }
    Ok(())
}

fn state(heap: &mut Heap, receiver: Value) -> JavaResult<State> {
    Ok(*heap.native_mut::<State>(receiver)?)
}

fn length(heap: &mut Heap, array: Value) -> JavaResult<i32> {
    match heap.array_length(array)? {
        Value::Int(len) => Ok(len),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn single(heap: &mut Heap, args: &[Value]) -> JavaResult {
    match *args {
        [value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn immutable(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw(protocol::UNSUPPORTED))
}

fn grow(heap: &mut Heap, state: &mut State, minimum: i32) -> JavaResult<()> {
    if minimum <= state.capacity {
        return Ok(());
    }
    let preferred = if state.capacity == 0 {
        10
    } else {
        state.capacity.saturating_add(state.capacity / 2)
    };
    let capacity = minimum.max(preferred);
    let replacement = heap.array(OBJECT, capacity)?;
    for i in 0..state.len {
        let item = heap.array_get(state.backing, i)?;
        heap.array_put(replacement, i, item)?;
    }
    state.capacity = capacity;
    state.backing = replacement;
    Ok(())
}

fn add(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let item = single(heap, args)?;
    let mut current = state(heap, receiver)?;
    let wanted = current
        .len
        .checked_add(1)
        .ok_or_else(|| heap.throw("java.lang.OutOfMemoryError"))?;
    current.modifications = current.modifications.wrapping_add(1);
    grow(heap, &mut current, wanted)?;
    heap.array_put(current.backing, current.len, item)?;
    current.len = wanted;
    *heap.native_mut(receiver)? = current;
    Ok(Value::Boolean(true))
}

fn add_all(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let source = single(heap, args)?;
    let array = heap.invoke_virtual(source, "toArray()", &[])?;
    let additional = length(heap, array)?;
    let mut current = state(heap, receiver)?;
    let wanted = current
        .len
        .checked_add(additional)
        .ok_or_else(|| heap.throw("java.lang.OutOfMemoryError"))?;
    current.modifications = current.modifications.wrapping_add(1);
    grow(heap, &mut current, wanted)?;
    for i in 0..additional {
        let item = heap.array_get(array, i)?;
        heap.array_put(current.backing, current.len + i, item)?;
    }
    current.len = wanted;
    *heap.native_mut(receiver)? = current;
    Ok(Value::Boolean(additional != 0))
}

fn contains(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let target = single(heap, args)?;
    if target == Value::Null && heap.class(receiver) == Some(FIXED) {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let current = state(heap, receiver)?;
    let structural_identity = heap.class(receiver) == Some(LIST_N);
    for i in 0..current.len {
        let item = heap.array_get(current.backing, i)?;
        let found = if structural_identity {
            objects::equal(heap, target, item)? == Value::Boolean(true)
        } else if target == Value::Null {
            item == Value::Null
        } else {
            heap.invoke_virtual(target, "equals(java.lang.Object)", &[item])?
                == Value::Boolean(true)
        };
        if found {
            return Ok(Value::Boolean(true));
        }
    }
    Ok(Value::Boolean(false))
}

fn size(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(state(heap, receiver)?.len))
}

fn get(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(index)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let current = state(heap, receiver)?;
    if heap.class(receiver) == Some(LIST_N) {
        return heap.array_get(current.backing, index);
    }
    if !(0..current.len).contains(&index) {
        let message = if heap.class(receiver) == Some(FIXED) {
            format!("Index: {index} Size: {}", current.len)
        } else {
            format!("Index {index} out of bounds for length {}", current.len)
        };
        return Err(heap.throw_with_message("java.lang.IndexOutOfBoundsException", &message));
    }
    heap.array_get(current.backing, index)
}

fn to_array(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let current = state(heap, receiver)?;
    let array = heap.array(OBJECT, current.len)?;
    copy_to(heap, current, array)?;
    Ok(array)
}

fn to_array_typed(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let exemplar = single(heap, args)?;
    let capacity = length(heap, exemplar)?;
    let current = state(heap, receiver)?;
    let array = if capacity < current.len {
        let Some(component) = heap
            .class(exemplar)
            .and_then(|class| class.strip_suffix("[]"))
        else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let component = component.to_owned();
        heap.array(&component, current.len)?
    } else {
        exemplar
    };
    copy_to(heap, current, array)?;
    if capacity > current.len {
        heap.array_put(array, current.len, Value::Null)?;
    }
    Ok(array)
}

fn copy_to(heap: &mut Heap, current: State, array: Value) -> JavaResult<()> {
    for i in 0..current.len {
        let item = heap.array_get(current.backing, i)?;
        heap.array_put(array, i, item)?;
    }
    Ok(())
}

fn iterator(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let current = state(heap, receiver)?;
    let class = if matches!(heap.class(receiver), Some(FIXED | LIST_N)) {
        FIXED_ITERATOR
    } else {
        ARRAY_ITERATOR
    };
    let value = heap.object(class, &[]);
    heap.set_native_traced(
        value,
        Cursor {
            list: receiver,
            next: 0,
            expected: current.modifications,
        },
        |state, visit| visit(state.list),
    )?;
    Ok(value)
}

fn cursor(heap: &mut Heap, receiver: Value) -> JavaResult<Cursor> {
    Ok(*heap.native_mut::<Cursor>(receiver)?)
}

fn has_next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let it = cursor(heap, receiver)?;
    Ok(Value::Boolean(it.next != state(heap, it.list)?.len))
}

fn next(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let it = cursor(heap, receiver)?;
    let current = state(heap, it.list)?;
    if it.expected != current.modifications {
        return Err(heap.throw(protocol::CONCURRENT));
    }
    if it.next >= current.len {
        return Err(heap.throw(protocol::NO_ELEMENT));
    }
    let item = heap.array_get(current.backing, it.next)?;
    heap.native_mut::<Cursor>(receiver)?.next += 1;
    Ok(item)
}

fn check_revision(heap: &mut Heap, list: Value, snapshot: State) -> JavaResult<()> {
    if state(heap, list)?.modifications != snapshot.modifications {
        Err(heap.throw(protocol::CONCURRENT))
    } else {
        Ok(())
    }
}

fn equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let other = single(heap, args)?;
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, LIST) {
        return Ok(Value::Boolean(false));
    }
    let current = state(heap, receiver)?;
    let mut equal = true;
    if heap.class(other) == Some(ARRAY) && is_array_list(heap, receiver) {
        let rhs = state(heap, other)?;
        equal = current.len == rhs.len;
        if equal {
            for i in 0..current.len {
                let left = heap.array_get(current.backing, i)?;
                let right = heap.array_get(rhs.backing, i)?;
                if objects::equal(heap, left, right)? != Value::Boolean(true) {
                    equal = false;
                    break;
                }
            }
        }
        check_revision(heap, other, rhs)?;
    } else {
        let iterator = protocol::iterator_of(heap, other)?;
        for i in 0..current.len {
            if !protocol::has_next(heap, iterator)? {
                equal = false;
                break;
            }
            let left = heap.array_get(current.backing, i)?;
            let right = protocol::next(heap, iterator)?;
            if objects::equal(heap, left, right)? != Value::Boolean(true) {
                equal = false;
                break;
            }
        }
        equal = equal && !protocol::has_next(heap, iterator)?;
    }
    check_revision(heap, receiver, current)?;
    Ok(Value::Boolean(equal))
}

fn hash_code(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let current = state(heap, receiver)?;
    let mut hash = 1i32;
    for i in 0..current.len {
        let item = heap.array_get(current.backing, i)?;
        hash = hash
            .wrapping_mul(31)
            .wrapping_add(objects::object_hash(heap, item)?);
    }
    check_revision(heap, receiver, current)?;
    Ok(Value::Int(hash))
}
