//! Natural-order TreeMap nodes and their live entry view.
use std::cmp::Ordering;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::{
    MAP,
    entries::{self, Pair},
    protocol, register, single,
    tree::{self, Edge, Id, Link, Side},
};

const TREE_MAP: &str = "java.util.TreeMap";
const COMPARABLE: &str = "java.lang.Comparable";

pub(super) struct SortedMap {
    root: Edge,
    links: Vec<Link>,
    pub(super) nodes: Vec<Value>,
    free: Vec<Id>,
    pub(super) revision: i32,
    pub(super) size: usize,
    pub(super) entry_set: Option<Value>,
    pub(super) key_set: Option<Value>,
}

impl SortedMap {
    pub(super) fn order(&self) -> Vec<Id> {
        let mut order = Vec::with_capacity(self.size);
        let mut pending = Vec::new();
        let mut current = self.root;
        loop {
            while let Some(id) = current {
                pending.push(id);
                current = self.links[id].child(Side::Left);
            }
            let Some(id) = pending.pop() else {
                break;
            };
            order.push(id);
            current = self.links[id].child(Side::Right);
        }
        order
    }
}

pub(super) fn is_sorted(heap: &Heap, map: Value) -> bool {
    heap.is_instance(map, TREE_MAP)
}

pub(super) fn state(heap: &mut Heap, map: Value) -> JavaResult<&mut SortedMap> {
    heap.native_mut(map)
}

pub(super) fn map_type(heap: &mut Heap) {
    super::map_type(heap);
    super::set_type(heap);
    entries::register_entries(heap);
    heap.set_parents("java.util.AbstractMap", &[MAP]);
    heap.set_parents("java.util.SortedMap", &[MAP]);
    heap.set_parents("java.util.NavigableMap", &["java.util.SortedMap"]);
    heap.set_parents(
        TREE_MAP,
        &[
            "java.util.AbstractMap",
            "java.util.NavigableMap",
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
    register(
        heap,
        TREE_MAP,
        &[
            ("put(java.lang.Object,java.lang.Object)", put),
            ("get(java.lang.Object)", get),
            ("remove(java.lang.Object)", remove),
            ("containsKey(java.lang.Object)", contains_key),
            ("size()", super::size),
            ("keySet()", entries::sorted_keys),
            ("entrySet()", entries::map_entries),
            ("equals(java.lang.Object)", super::map_equals),
            ("hashCode()", super::map_hash),
            ("toString()", super::map_text),
        ],
    );
}

pub(super) fn initialize(heap: &mut Heap, map: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    heap.set_native_traced(
        map,
        SortedMap {
            root: None,
            links: Vec::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            revision: 0,
            size: 0,
            entry_set: None,
            key_set: None,
        },
        |state, visit| {
            // Vacant nodes are set to Null on removal.
            state.nodes.iter().copied().for_each(&mut *visit);
            state.entry_set.into_iter().for_each(&mut *visit);
            state.key_set.into_iter().for_each(visit);
        },
    )?;
    Ok(Value::Void)
}

fn compare(heap: &mut Heap, left: Value, right: Value) -> JavaResult<Ordering> {
    let result = heap.invoke_virtual(left, "compareTo(java.lang.Object)", &[right])?;
    let Value::Int(result) = result else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(result.cmp(&0))
}

enum Search {
    Found(Id),
    Vacant(Option<(Id, Side)>),
}

fn search(heap: &mut Heap, map: Value, key: Value, inserting: bool) -> JavaResult<Search> {
    let s = state(heap, map)?;
    let (mut node, revision) = (s.root, s.revision);
    if key == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    if !heap.is_instance(key, COMPARABLE) {
        return Err(heap.throw("java.lang.ClassCastException"));
    }
    let mut parent = None;
    if inserting && node.is_none() {
        compare(heap, key, key)?;
        if state(heap, map)?.revision != revision {
            return Err(heap.throw(protocol::CONCURRENT));
        }
    }
    while let Some(id) = node {
        let element = state(heap, map)?.nodes[id];
        let other = entries::pair(heap, element)?.key;
        let ordering = compare(heap, key, other)?;
        let s = state(heap, map)?;
        if s.revision != revision {
            return Err(heap.throw(protocol::CONCURRENT));
        }
        let side = match ordering {
            Ordering::Equal => return Ok(Search::Found(id)),
            Ordering::Less => Side::Left,
            Ordering::Greater => Side::Right,
        };
        node = s.links[id].child(side);
        parent = Some((id, side));
    }
    Ok(Search::Vacant(parent))
}

pub(super) fn find(heap: &mut Heap, map: Value, key: Value) -> JavaResult<Option<Id>> {
    Ok(match search(heap, map, key, false)? {
        Search::Found(id) => Some(id),
        Search::Vacant(_) => None,
    })
}

fn put(heap: &mut Heap, map: Value, args: &[Value]) -> JavaResult {
    let [key, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let parent = match search(heap, map, key, true)? {
        Search::Found(id) => {
            let node = state(heap, map)?.nodes[id];
            return entries::set_value(heap, node, &[value]);
        }
        Search::Vacant(parent) => parent,
    };
    let node = entries::new_sorted_node(heap, Pair { key, value })?;
    let s = state(heap, map)?;
    let id = if let Some(id) = s.free.pop() {
        s.nodes[id] = node;
        id
    } else {
        let id = s.nodes.len();
        s.nodes.push(node);
        s.links.push(Link::default());
        id
    };
    s.root = if let (Some((parent, side)), Some(mut root)) = (parent, s.root) {
        tree::insert(&mut s.links, &mut root, parent, side, id);
        Some(root)
    } else {
        Some(id)
    };
    s.revision = s.revision.wrapping_add(1);
    s.size += 1;
    Ok(Value::Null)
}

fn get(heap: &mut Heap, map: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    if let Some(id) = find(heap, map, key)? {
        let node = state(heap, map)?.nodes[id];
        Ok(entries::pair(heap, node)?.value)
    } else {
        Ok(Value::Null)
    }
}

fn contains_key(heap: &mut Heap, map: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    Ok(Value::Boolean(find(heap, map, key)?.is_some()))
}

fn remove(heap: &mut Heap, map: Value, args: &[Value]) -> JavaResult {
    let key = single(heap, args)?;
    match find(heap, map, key)? {
        Some(id) => delete(heap, map, id),
        None => Ok(Value::Null),
    }
}

pub(super) fn delete(heap: &mut Heap, map: Value, mut id: Id) -> JavaResult {
    let s = state(heap, map)?;
    let old = s.nodes[id];
    let link = s.links[id];
    let successor = match (link.child(Side::Left), link.child(Side::Right)) {
        (Some(_), Some(mut next)) => {
            while let Some(earlier) = s.links[next].child(Side::Left) {
                next = earlier;
            }
            Some((next, s.nodes[next]))
        }
        _ => None,
    };
    let value = entries::pair(heap, old)?.value;
    if let Some((next, node)) = successor {
        // The removed slot's successor replaces its key/value; the successor's
        // old node is then detached. The surviving position stays live.
        let pair = entries::pair(heap, node)?;
        entries::replace_pair(heap, old, pair)?;
        id = next;
    }
    let s = state(heap, map)?;
    let Some(mut root) = s.root else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    s.root = if s.size == 1 {
        None
    } else {
        tree::remove(&mut s.links, &mut root, id);
        Some(root)
    };
    s.nodes[id] = Value::Null;
    s.links[id] = Link::default();
    s.free.push(id);
    s.size -= 1;
    s.revision = s.revision.wrapping_add(1);
    Ok(value)
}
