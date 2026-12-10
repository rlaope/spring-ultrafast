//! OpenJDK-style hash table shared by maps and their set wrappers.
use std::cmp::Ordering;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::tree::{self, Edge, Id, Link, Side};
use crate::{collections, objects};

const DEFAULT_CAPACITY: usize = 16;
const MAX_CAPACITY: usize = 1 << 30;
const MIN_TREE_CAPACITY: usize = 64;
const TREEIFY: usize = 8;
const UNTREEIFY: usize = 6;

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub key: Value,
    pub value: Value,
    pub view: Option<Value>,
    hash: i32,
}

#[derive(Default)]
struct Bin {
    chain: Vec<Id>,
    root: Edge,
}

pub(super) struct Table {
    bins: Vec<Bin>,
    entries: Vec<Entry>,
    links: Vec<Link>,
    free: Vec<Id>,
    insertion: Option<Vec<Id>>,
    threshold: usize,
    pub len: usize,
    pub revision: i32,
    pub key_set: Option<Value>,
    pub entry_set: Option<Value>,
}

impl Table {
    pub(super) fn trace(&self, visit: &mut dyn FnMut(Value)) {
        // Removal resets vacant entries to Null/None, so no temporary order
        // vector or bitmap is needed to walk the table at a safe point.
        for entry in &self.entries {
            visit(entry.key);
            visit(entry.value);
            entry.view.into_iter().for_each(&mut *visit);
        }
        self.key_set.into_iter().for_each(&mut *visit);
        self.entry_set.into_iter().for_each(visit);
    }

    pub fn new(initial_capacity: Option<usize>, linked: bool) -> Self {
        let threshold =
            initial_capacity.map_or(0, |n| n.max(1).next_power_of_two().min(MAX_CAPACITY));
        Self {
            bins: Vec::new(),
            entries: Vec::new(),
            links: Vec::new(),
            free: Vec::new(),
            insertion: linked.then(Vec::new),
            threshold,
            len: 0,
            revision: 0,
            key_set: None,
            entry_set: None,
        }
    }

    pub fn order(&self) -> Vec<Id> {
        self.insertion.clone().unwrap_or_else(|| {
            self.bins
                .iter()
                .flat_map(|bin| bin.chain.iter().copied())
                .collect()
        })
    }

    pub fn entry(&self, id: Id) -> Entry {
        self.entries[id]
    }

    pub(super) fn set_entry_view(&mut self, id: Id, view: Value) {
        self.entries[id].view = Some(view);
    }

    pub(super) fn set_value(&mut self, id: Id, value: Value) -> Value {
        std::mem::replace(&mut self.entries[id].value, value)
    }

    pub(super) fn is_tree_node(&self, id: Id) -> bool {
        self.bins[self.bin(self.entries[id].hash)].root.is_some()
    }

    pub fn linked(&self) -> bool {
        self.insertion.is_some()
    }

    fn bin(&self, hash: i32) -> usize {
        (hash as usize) & (self.bins.len() - 1)
    }

    fn move_root_to_front(&mut self, bin: usize, root: Id) {
        let bucket = &mut self.bins[bin];
        if let Some(index) = bucket.chain.iter().position(|&id| id == root) {
            bucket.chain[..=index].rotate_right(1);
        }
        bucket.root = Some(root);
    }
}

pub(super) fn table(heap: &mut Heap, receiver: Value) -> JavaResult<&mut Table> {
    heap.native_mut(receiver)
}

fn hash(heap: &mut Heap, key: Value) -> JavaResult<i32> {
    let hash = objects::object_hash(heap, key)?;
    Ok(hash ^ ((hash as u32 >> 16) as i32))
}

fn matches(heap: &mut Heap, key: Value, hash: i32, entry: Entry) -> JavaResult<bool> {
    Ok(hash == entry.hash && objects::equal(heap, key, entry.key)? == Value::Boolean(true))
}

fn binary_name<'a>(heap: &'a Heap, class: &'a str) -> &'a str {
    heap.app_metadata()
        .and_then(|meta| meta.classes.iter().find(|item| item.name == class))
        .map_or(class, |item| item.binary_name)
}

fn self_comparable(heap: &Heap, class: &str) -> bool {
    if matches!(
        class,
        "java.lang.String"
            | "java.lang.Boolean"
            | "java.lang.Byte"
            | "java.lang.Short"
            | "java.lang.Character"
            | "java.lang.Integer"
            | "java.lang.Long"
            | "java.math.BigInteger"
            | "java.math.BigDecimal"
    ) {
        return true;
    }
    heap.app_metadata()
        .and_then(|meta| meta.classes.iter().find(|item| item.name == class))
        .and_then(|item| item.generic_signature)
        .is_some_and(|signature| {
            let binary = binary_name(heap, class).replace('.', "/");
            let target = format!("Ljava/lang/Comparable<L{binary};>;");
            let mut nest = 0;
            let mut start = 0;
            for (index, byte) in signature.bytes().enumerate() {
                match byte {
                    b'<' => nest += 1,
                    b'>' => {
                        nest -= 1;
                        if nest == 0 && start == 0 && signature.starts_with('<') {
                            start = index + 1;
                        }
                    }
                    b';' if nest == 0 => {
                        if signature[start..=index] == target {
                            return true;
                        }
                        start = index + 1;
                    }
                    _ => (),
                }
            }
            false
        })
}

fn comparable_order(heap: &mut Heap, left: Value, right: Value) -> JavaResult<Ordering> {
    if let Some(class) = heap.class(left)
        && heap.class(right) == Some(class)
        && self_comparable(heap, class)
    {
        return match heap.invoke_virtual(left, "compareTo(java.lang.Object)", &[right])? {
            Value::Int(order) => Ok(order.cmp(&0)),
            _ => Err(heap.throw("java.lang.VerifyError")),
        };
    }
    Ok(Ordering::Equal)
}

fn tie_break(heap: &Heap, left: Value, right: Value) -> Side {
    if let (Some(l), Some(r)) = (heap.class(left), heap.class(right)) {
        match binary_name(heap, l)
            .encode_utf16()
            .cmp(binary_name(heap, r).encode_utf16())
        {
            Ordering::Less => return Side::Left,
            Ordering::Greater => return Side::Right,
            Ordering::Equal => (),
        }
    }
    if heap.identity_hash(left) <= heap.identity_hash(right) {
        Side::Left
    } else {
        Side::Right
    }
}

fn side(order: Ordering) -> Side {
    if order.is_lt() {
        Side::Left
    } else {
        Side::Right
    }
}

fn verify_revision(heap: &mut Heap, receiver: Value, revision: i32) -> JavaResult<()> {
    if table(heap, receiver)?.revision != revision {
        Err(heap.throw(collections::CONCURRENT))
    } else {
        Ok(())
    }
}

fn tree_lookup(
    heap: &mut Heap,
    receiver: Value,
    mut cursor: Edge,
    key: Value,
    hash: i32,
) -> JavaResult<Edge> {
    while let Some(id) = cursor {
        let t = table(heap, receiver)?;
        let (entry, link, revision) = (t.entry(id), t.links[id], t.revision);
        let left = link.child(Side::Left);
        let right = link.child(Side::Right);
        let order = hash.cmp(&entry.hash);
        if order != Ordering::Equal {
            cursor = link.child(side(order));
        } else if matches(heap, key, hash, entry)? {
            verify_revision(heap, receiver, revision)?;
            return Ok(Some(id));
        } else {
            verify_revision(heap, receiver, revision)?;
            cursor = match (left, right) {
                (Some(l), Some(r)) => {
                    let order = comparable_order(heap, key, entry.key)?;
                    verify_revision(heap, receiver, revision)?;
                    if order == Ordering::Equal {
                        if let Some(found) = tree_lookup(heap, receiver, Some(r), key, hash)? {
                            return Ok(Some(found));
                        }
                        Some(l)
                    } else {
                        link.child(side(order))
                    }
                }
                _ => left.or(right),
            };
        }
    }
    Ok(None)
}

fn lookup(heap: &mut Heap, receiver: Value, key: Value, hash: i32) -> JavaResult<Edge> {
    let t = table(heap, receiver)?;
    if t.bins.is_empty() {
        return Ok(None);
    }
    let index = t.bin(hash);
    let revision = t.revision;
    let bin = &t.bins[index];
    let Some(&first) = bin.chain.first() else {
        return Ok(None);
    };
    let root = bin.root;
    let entry = t.entry(first);
    let matched = matches(heap, key, hash, entry)?;
    verify_revision(heap, receiver, revision)?;
    if matched {
        return Ok(Some(first));
    }
    if let Some(root) = root {
        return tree_lookup(heap, receiver, Some(root), key, hash);
    }
    for offset in 1..table(heap, receiver)?.bins[index].chain.len() {
        let (id, entry) = {
            let t = table(heap, receiver)?;
            let id = t.bins[index].chain[offset];
            (id, t.entry(id))
        };
        let matched = matches(heap, key, hash, entry)?;
        verify_revision(heap, receiver, revision)?;
        if matched {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub(super) fn get(heap: &mut Heap, receiver: Value, key: Value) -> JavaResult<Option<Entry>> {
    let id = find(heap, receiver, key)?;
    id.map(|i| table(heap, receiver).map(|t| t.entry(i)))
        .transpose()
}

pub(super) fn find(heap: &mut Heap, receiver: Value, key: Value) -> JavaResult<Option<Id>> {
    let hash = hash(heap, key)?;
    lookup(heap, receiver, key, hash)
}

fn tree_insert_position(
    heap: &mut Heap,
    receiver: Value,
    root: Id,
    key: Value,
    hash: i32,
) -> JavaResult<Result<Id, (Id, Side)>> {
    let mut node = root;
    let mut searched = false;
    loop {
        let t = table(heap, receiver)?;
        let (entry, link, revision) = (t.entry(node), t.links[node], t.revision);
        let mut order = hash.cmp(&entry.hash);
        let direction = if order == Ordering::Equal {
            let found = matches(heap, key, hash, entry)?;
            verify_revision(heap, receiver, revision)?;
            if found {
                return Ok(Ok(node));
            }
            order = comparable_order(heap, key, entry.key)?;
            verify_revision(heap, receiver, revision)?;
            if order == Ordering::Equal {
                if !searched {
                    searched = true;
                    for child in [link.child(Side::Left), link.child(Side::Right)] {
                        if let Some(found) = tree_lookup(heap, receiver, child, key, hash)? {
                            return Ok(Ok(found));
                        }
                    }
                }
                tie_break(heap, key, entry.key)
            } else {
                side(order)
            }
        } else {
            side(order)
        };
        if let Some(child) = link.child(direction) {
            node = child;
        } else {
            return Ok(Err((node, direction)));
        }
    }
}

fn treeify(heap: &mut Heap, receiver: Value, index: usize) -> JavaResult<()> {
    let t = table(heap, receiver)?;
    let chain = t.bins[index].chain.clone();
    let revision = t.revision;
    let Some((&first, rest)) = chain.split_first() else {
        return Ok(());
    };
    let mut root = first;
    t.links[root] = Link::default();
    for &id in rest {
        let inserted = table(heap, receiver)?.entry(id);
        let mut parent = root;
        let direction = loop {
            let t = table(heap, receiver)?;
            let (prev, link) = (t.entry(parent), t.links[parent]);
            let mut order = inserted.hash.cmp(&prev.hash);
            if order == Ordering::Equal {
                order = comparable_order(heap, inserted.key, prev.key)?;
                verify_revision(heap, receiver, revision)?;
            }
            let direction = if order == Ordering::Equal {
                tie_break(heap, inserted.key, prev.key)
            } else {
                side(order)
            };
            if let Some(child) = link.child(direction) {
                parent = child;
            } else {
                break direction;
            }
        };
        tree::insert(
            &mut table(heap, receiver)?.links,
            &mut root,
            parent,
            direction,
            id,
        );
    }
    table(heap, receiver)?.move_root_to_front(index, root);
    Ok(())
}

fn resize(heap: &mut Heap, receiver: Value) -> JavaResult<()> {
    let t = table(heap, receiver)?;
    let old_capacity = t.bins.len();
    let new_capacity = match old_capacity {
        0 if t.threshold != 0 => t.threshold,
        0 => DEFAULT_CAPACITY,
        MAX_CAPACITY => {
            t.threshold = usize::MAX;
            return Ok(());
        }
        n => n * 2,
    };
    let mut new_bins = Vec::new();
    if new_bins.try_reserve_exact(new_capacity).is_err() {
        return Err(heap.throw("java.lang.OutOfMemoryError"));
    }
    new_bins.resize_with(new_capacity, Bin::default);
    let t = table(heap, receiver)?;
    let mut rebuild = Vec::new();
    for (i, bin) in std::mem::take(&mut t.bins).into_iter().enumerate() {
        for id in bin.chain {
            let placement = (t.entry(id).hash as usize) & (new_capacity - 1);
            new_bins[placement].chain.push(id);
        }
        if let Some(root) = bin.root {
            let split =
                !new_bins[i].chain.is_empty() && !new_bins[i + old_capacity].chain.is_empty();
            for placement in [i, i + old_capacity] {
                if new_bins[placement].chain.len() > UNTREEIFY {
                    if split {
                        rebuild.push(placement);
                    } else {
                        new_bins[placement].root = Some(root);
                    }
                }
            }
        }
    }
    t.bins = new_bins;
    t.threshold = if new_capacity == MAX_CAPACITY {
        usize::MAX
    } else {
        new_capacity * 3 / 4
    };
    for index in rebuild {
        treeify(heap, receiver, index)?;
    }
    Ok(())
}

pub(super) fn put(
    heap: &mut Heap,
    receiver: Value,
    key: Value,
    value: Value,
) -> JavaResult<Option<Value>> {
    let hash = hash(heap, key)?;
    if table(heap, receiver)?.bins.is_empty() {
        resize(heap, receiver)?;
    }
    let t = table(heap, receiver)?;
    let bin = t.bin(hash);
    let root = t.bins[bin].root;
    let mut parent = None;
    let found = if let Some(root) = root {
        let first = t.entry(root);
        let rev = t.revision;
        let matches_root = matches(heap, key, hash, first)?;
        verify_revision(heap, receiver, rev)?;
        if matches_root {
            Some(root)
        } else {
            match tree_insert_position(heap, receiver, root, key, hash)? {
                Ok(existing) => Some(existing),
                Err(insertion) => {
                    parent = Some(insertion);
                    None
                }
            }
        }
    } else {
        lookup(heap, receiver, key, hash)?
    };
    let t = table(heap, receiver)?;
    if let Some(id) = found {
        return Ok(Some(t.set_value(id, value)));
    }
    let entry = Entry {
        key,
        value,
        view: None,
        hash,
    };
    let id = if let Some(free) = t.free.pop() {
        t.entries[free] = entry;
        free
    } else {
        let id = t.entries.len();
        t.entries.push(entry);
        t.links.push(Link::default());
        id
    };
    if let (Some(mut root), Some((parent, branch))) = (root, parent) {
        let chain = &mut t.bins[bin].chain;
        if let Some(position) = chain.iter().position(|&item| item == parent) {
            chain.insert(position + 1, id);
        }
        tree::insert(&mut t.links, &mut root, parent, branch, id);
        t.move_root_to_front(bin, root);
    } else {
        t.bins[bin].chain.push(id);
    }
    if let Some(order) = &mut t.insertion {
        order.push(id);
    }
    let collision = root.is_none() && t.bins[bin].chain.len() > TREEIFY;
    if collision {
        if t.bins.len() < MIN_TREE_CAPACITY {
            resize(heap, receiver)?;
        } else {
            treeify(heap, receiver, bin)?;
        }
    }
    let t = table(heap, receiver)?;
    t.len += 1;
    t.revision = t.revision.wrapping_add(1);
    if t.len > t.threshold {
        resize(heap, receiver)?;
    }
    Ok(None)
}

pub(super) fn remove(heap: &mut Heap, receiver: Value, key: Value) -> JavaResult<Option<Value>> {
    let Some(id) = find(heap, receiver, key)? else {
        return Ok(None);
    };
    remove_id(heap, receiver, id).map(Some)
}

pub(super) fn remove_id(heap: &mut Heap, receiver: Value, id: Id) -> JavaResult {
    let t = table(heap, receiver)?;
    let bin = t.bin(t.entry(id).hash);
    t.bins[bin].chain.retain(|&old| old != id);
    if let Some(mut root) = t.bins[bin].root {
        if tree::small_after_remove(&t.links, root) {
            t.bins[bin].root = None;
        } else {
            tree::remove(&mut t.links, &mut root, id);
            t.move_root_to_front(bin, root);
        }
    }
    if let Some(order) = &mut t.insertion {
        order.retain(|&old| old != id);
    }
    t.revision = t.revision.wrapping_add(1);
    t.len -= 1;
    t.free.push(id);
    t.links[id] = Link::default();
    let removed = std::mem::replace(
        &mut t.entries[id],
        Entry {
            key: Value::Null,
            value: Value::Null,
            view: None,
            hash: 0,
        },
    );
    if let Some(view) = removed.view {
        super::entries::replace_pair(
            heap,
            view,
            super::entries::Pair {
                key: removed.key,
                value: removed.value,
            },
        )?;
    }
    Ok(removed.value)
}
