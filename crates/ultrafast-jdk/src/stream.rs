//! Sequential reference-stream pipelines. Stages are fused at terminal use.
use ultrafast_translate::runtime::{Heap, JavaResult, Value, VirtualAdapter};

use super::{collections, list, optional};

const STREAM: &str = "java.util.stream.Stream";
const COLLECTOR: &str = "java.util.stream.Collector";
const COLLECTOR_IMPL: &str = "java.util.stream.Collectors$CollectorImpl";
const HEAD: &str = "java.util.stream.ReferencePipeline$Head";
const FILTER: &str = "java.util.stream.ReferencePipeline$2";
const MAP: &str = "java.util.stream.ReferencePipeline$3";

#[derive(Clone, Copy)]
enum Stage {
    Filter(Value),
    Map(Value),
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
    let slots: [(&str, VirtualAdapter); 5] = [
        ("filter(java.util.function.Predicate)", filter),
        ("map(java.util.function.Function)", map),
        ("findFirst()", find_first),
        ("toList()", to_list),
        ("collect(java.util.stream.Collector)", collect),
    ];
    for class in [HEAD, FILTER, MAP] {
        heap.set_parents(class, &["java.util.stream.ReferencePipeline"]);
        for (slot, adapter) in slots {
            heap.register_virtual(class, slot, adapter);
        }
    }
    heap.set_parents("java.util.stream.ReferencePipeline", &[STREAM]);
}

fn create(heap: &mut Heap, class: &str, pipeline: Pipeline) -> JavaResult {
    let result = heap.object(class, &[]);
    heap.set_native(result, Some(pipeline))?;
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

fn traverse(
    heap: &mut Heap,
    pipeline: Pipeline,
    short_circuit: bool,
    mut sink: impl FnMut(&mut Heap, Value) -> JavaResult<bool>,
) -> JavaResult<()> {
    let mut downstream = |heap: &mut Heap, mut value| {
        for stage in &pipeline.stages {
            match *stage {
                Stage::Map(mapper) => {
                    value = heap.invoke_virtual(mapper, "apply(java.lang.Object)", &[value])?
                }
                Stage::Filter(predicate) => {
                    match heap.invoke_virtual(predicate, "test(java.lang.Object)", &[value])? {
                        Value::Boolean(false) => return Ok(false),
                        Value::Boolean(true) => (),
                        _ => return Err(heap.throw("java.lang.VerifyError")),
                    }
                }
            }
        }
        sink(heap, value)
    };
    if list::is_array_list(heap, pipeline.source) {
        return list::traverse_array_list(heap, pipeline.source, short_circuit, downstream);
    }
    let iterator = collections::iterator_of(heap, pipeline.source)?;
    while collections::has_next(heap, iterator)? {
        let item = collections::next(heap, iterator)?;
        if downstream(heap, item)? {
            break;
        }
    }
    Ok(())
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
    heap.set_native(collector, kind)?;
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
