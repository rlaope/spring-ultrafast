//! Sequential reference-stream pipelines. Stages are fused at terminal use.
mod sort;
use ultrafast_translate::runtime::{Heap, JavaResult, Value, VirtualAdapter};

use super::{collections, list, optional};

const STREAM: &str = "java.util.stream.Stream";
const COLLECTOR: &str = "java.util.stream.Collector";
const COLLECTOR_IMPL: &str = "java.util.stream.Collectors$CollectorImpl";
const HEAD: &str = "java.util.stream.ReferencePipeline$Head";
const FILTER: &str = "java.util.stream.ReferencePipeline$2";
const MAP: &str = "java.util.stream.ReferencePipeline$3";
const SORTED: &str = "java.util.stream.SortedOps$OfRef";
#[cfg(feature = "jdk-sort-data")]
const SORT_NULL_LINKS: bool = include!(concat!(env!("OUT_DIR"), "/sort_null_links.rs"));
#[cfg(not(feature = "jdk-sort-data"))]
const SORT_NULL_LINKS: bool = false;

#[derive(Clone, Copy)]
enum Stage {
    Filter(Value),
    Map(Value),
    Sort(Value),
}

struct Pipeline {
    source: Value,
    stages: Vec<Stage>,
}

#[derive(Clone, Copy)]
enum CollectorKind {
    List,
    #[cfg(feature = "jdk-hash-data")]
    Set,
}

pub fn collector_type(heap: &mut Heap) {
    heap.set_parents(COLLECTOR, &["java.lang.Object"]);
    heap.set_parents(COLLECTOR_IMPL, &[COLLECTOR]);
}

pub fn collectors_type(heap: &mut Heap) {
    heap.set_parents("java.util.stream.Collectors", &["java.lang.Object"]);
    collector_type(heap);
}

pub fn stream_type(heap: &mut Heap) {
    heap.set_parents("java.util.stream.BaseStream", &["java.lang.AutoCloseable"]);
    heap.set_parents(STREAM, &["java.util.stream.BaseStream"]);
    list::list_type(heap);
    optional::optional_type(heap);
    let slots: [(&str, VirtualAdapter); 6] = [
        ("filter(java.util.function.Predicate)", filter),
        ("map(java.util.function.Function)", map),
        ("sorted(java.util.Comparator)", sorted),
        ("findFirst()", find_first),
        ("toList()", to_list),
        ("collect(java.util.stream.Collector)", collect),
    ];
    for class in [HEAD, FILTER, MAP, SORTED] {
        heap.set_parents(class, &["java.util.stream.ReferencePipeline"]);
        for (slot, adapter) in slots {
            heap.register_virtual(class, slot, adapter);
        }
    }
    heap.set_parents("java.util.stream.ReferencePipeline", &[STREAM]);
}

fn create(heap: &mut Heap, class: &str, pipeline: Pipeline) -> JavaResult {
    let result = heap.object(class, &[]);
    heap.set_native_traced(result, Some(pipeline), |state, visit| {
        if let Some(Pipeline { source, stages }) = state {
            visit(*source);
            for &stage in stages {
                match stage {
                    Stage::Filter(callback) | Stage::Map(callback) | Stage::Sort(callback) => {
                        visit(callback);
                    }
                }
            }
        }
    })?;
    Ok(result)
}

pub fn collection_stream(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    // A chained call need not name Stream explicitly in source.
    stream_type(heap);
    create(
        heap,
        HEAD,
        Pipeline {
            source: receiver,
            stages: Vec::new(),
        },
    )
}

fn take(heap: &mut Heap, receiver: Value) -> JavaResult<Pipeline> {
    heap.native_mut::<Option<Pipeline>>(receiver)?
        .take()
        .ok_or_else(|| {
            heap.throw_with_message(
                "java.lang.IllegalStateException",
                "stream has already been operated upon or closed",
            )
        })
}

fn callback(heap: &mut Heap, args: &[Value]) -> JavaResult {
    super::objects::require_non_null(heap, args)
}

fn filter(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let callback = callback(heap, args)?;
    let mut pipeline = take(heap, receiver)?;
    pipeline.stages.push(Stage::Filter(callback));
    create(heap, FILTER, pipeline)
}

fn map(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let callback = callback(heap, args)?;
    let mut pipeline = take(heap, receiver)?;
    pipeline.stages.push(Stage::Map(callback));
    create(heap, MAP, pipeline)
}

fn sorted(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let (ordering, mut pipeline) = if SORT_NULL_LINKS {
        let pipeline = take(heap, receiver)?;
        (callback(heap, args)?, pipeline)
    } else {
        let ordering = callback(heap, args)?;
        (ordering, take(heap, receiver)?)
    };
    pipeline.stages.push(Stage::Sort(ordering));
    create(heap, SORTED, pipeline)
}

fn apply(heap: &mut Heap, stages: &[Stage], mut value: Value) -> JavaResult<Option<Value>> {
    for stage in stages {
        match *stage {
            Stage::Map(mapper) => {
                value = heap.invoke_virtual(mapper, "apply(java.lang.Object)", &[value])?
            }
            Stage::Filter(predicate) => {
                match heap.invoke_virtual(predicate, "test(java.lang.Object)", &[value])? {
                    Value::Boolean(false) => return Ok(None),
                    Value::Boolean(true) => (),
                    _ => return Err(heap.throw("java.lang.VerifyError")),
                }
            }
            Stage::Sort(_) => return Err(heap.throw("java.lang.VerifyError")),
        }
    }
    Ok(Some(value))
}

fn source(
    heap: &mut Heap,
    source: Value,
    short_circuit: bool,
    mut visit: impl FnMut(&mut Heap, Value) -> JavaResult<bool>,
) -> JavaResult<()> {
    if list::is_array_list(heap, source) {
        return list::traverse_array_list(heap, source, short_circuit, visit);
    }
    let iterator = collections::iterator_of(heap, source)?;
    while collections::has_next(heap, iterator)? {
        let item = collections::next(heap, iterator)?;
        if visit(heap, item)? {
            break;
        }
    }
    Ok(())
}

fn traverse(
    heap: &mut Heap,
    pipeline: Pipeline,
    short_circuit: bool,
    mut sink: impl FnMut(&mut Heap, Value) -> JavaResult<bool>,
) -> JavaResult<()> {
    let mut steps = pipeline.stages.as_slice();
    let mut buffered: Option<Vec<Value>> = None;
    while let Some(index) = steps
        .iter()
        .position(|stage| matches!(stage, Stage::Sort(_)))
    {
        let (prefix, remaining) = steps.split_at(index);
        let [Stage::Sort(ordering), rest @ ..] = remaining else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let mut items = Vec::new();
        if let Some(values) = buffered.take() {
            for item in values {
                if let Some(value) = apply(heap, prefix, item)? {
                    items.push(value);
                }
            }
        } else {
            source(heap, pipeline.source, short_circuit, |heap, item| {
                if let Some(value) = apply(heap, prefix, item)? {
                    items.push(value);
                }
                Ok(false)
            })?;
        }
        match sort::sort(&mut items, &mut |left, right| match heap.invoke_virtual(
            *ordering,
            super::comparator::COMPARE,
            &[left, right],
        )? {
            Value::Int(order) => Ok(order.cmp(&0)),
            _ => Err(heap.throw("java.lang.VerifyError")),
        }) {
            Ok(()) => (),
            Err(sort::Error::Thrown(error)) => return Err(error),
            Err(sort::Error::ComparisonContract) => {
                return Err(heap.throw_with_message(
                    "java.lang.IllegalArgumentException",
                    "Comparison method violates its general contract!",
                ));
            }
        }
        buffered = Some(items);
        steps = rest;
    }
    let mut visit = |heap: &mut Heap, item| match apply(heap, steps, item)? {
        Some(item) => sink(heap, item),
        None => Ok(false),
    };
    if let Some(values) = buffered {
        for item in values {
            if visit(heap, item)? {
                break;
            }
        }
        Ok(())
    } else {
        source(heap, pipeline.source, short_circuit, visit)
    }
}

fn find_first(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let pipeline = take(heap, receiver)?;
    let mut first = None;
    traverse(heap, pipeline, true, |_, item| {
        first = Some(item);
        Ok(true)
    })?;
    match first {
        Some(item) => optional::of(heap, &[item]),
        None => optional::empty(heap, &[]),
    }
}

fn to_list(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let pipeline = take(heap, receiver)?;
    let mut items = Vec::new();
    traverse(heap, pipeline, false, |_, item| {
        items.push(item);
        Ok(false)
    })?;
    list::unmodifiable_nullable(heap, &items)
}

pub fn collector_to_list(heap: &mut Heap, _: &[Value]) -> JavaResult {
    new_collector(heap, CollectorKind::List)
}

#[cfg(feature = "jdk-hash-data")]
pub fn collector_to_set(heap: &mut Heap, _: &[Value]) -> JavaResult {
    new_collector(heap, CollectorKind::Set)
}

fn new_collector(heap: &mut Heap, kind: CollectorKind) -> JavaResult {
    collector_type(heap);
    let collector = heap.object(COLLECTOR_IMPL, &[]);
    // CollectorKind is a fieldless enum; it captures no callbacks.
    heap.set_native_leaf(collector, kind)?;
    Ok(collector)
}

fn collect(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let collector = callback(heap, args)?;
    // Both linked factories have IDENTITY_FINISH. Other collector factories
    // and their callback interfaces remain unlinked.
    let kind = *heap.native_mut::<CollectorKind>(collector)?;
    let pipeline = take(heap, receiver)?;
    let result = match kind {
        CollectorKind::List => list::new_array_list(heap)?,
        #[cfg(feature = "jdk-hash-data")]
        CollectorKind::Set => super::hash::new_hash_set(heap)?,
    };
    traverse(heap, pipeline, false, |heap, item| {
        heap.invoke_virtual(result, "add(java.lang.Object)", &[item])?;
        Ok(false)
    })?;
    Ok(result)
}
