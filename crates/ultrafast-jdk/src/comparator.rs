//! Comparators that extract Java keys in left-to-right order.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const COMPARATOR: &str = "java.util.Comparator";
const KEY_COMPARATOR: &str = "java.util.Comparator$$Lambda$KeyExtractor";
pub(super) const COMPARE: &str = "compare(java.lang.Object,java.lang.Object)";

#[derive(Clone, Copy)]
struct KeyComparator {
    extractor: Value,
    ordering: Option<Value>,
}

pub fn comparator_type(heap: &mut Heap) {
    heap.set_parents(COMPARATOR, &["java.lang.Object"]);
    heap.set_parents(KEY_COMPARATOR, &[COMPARATOR, "java.io.Serializable"]);
    heap.register_virtual(KEY_COMPARATOR, COMPARE, compare_keys);
}

pub fn comparing(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (extractor, ordering) = match *args {
        [extractor] => (extractor, None),
        [extractor, ordering] => (extractor, Some(ordering)),
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    if extractor == Value::Null || ordering == Some(Value::Null) {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let result = heap.object(KEY_COMPARATOR, &[]);
    heap.set_native_traced(
        result,
        KeyComparator {
            extractor,
            ordering,
        },
        |state, visit| {
            visit(state.extractor);
            state.ordering.into_iter().for_each(visit);
        },
    )?;
    Ok(result)
}

fn compare_keys(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [left, right] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let comparator = *heap.native_mut::<KeyComparator>(receiver)?;
    let left = heap.invoke_virtual(comparator.extractor, "apply(java.lang.Object)", &[left])?;
    if comparator.ordering.is_none()
        && left != Value::Null
        && !heap.is_instance(left, "java.lang.Comparable")
    {
        return Err(heap.throw("java.lang.ClassCastException"));
    }
    let right = heap.invoke_virtual(comparator.extractor, "apply(java.lang.Object)", &[right])?;
    if let Some(ordering) = comparator.ordering {
        heap.invoke_virtual(ordering, COMPARE, &[left, right])
    } else {
        heap.invoke_virtual(left, "compareTo(java.lang.Object)", &[right])
    }
}
