//! Metadata for Java functional interfaces with generated implementations.
use ultrafast_translate::runtime::Heap;

pub fn function_type(heap: &mut Heap) {
    heap.set_parents("java.util.function.Function", &["java.lang.Object"]);
}

pub fn bi_function_type(heap: &mut Heap) {
    heap.set_parents("java.util.function.BiFunction", &["java.lang.Object"]);
}

pub fn predicate_type(heap: &mut Heap) {
    heap.set_parents("java.util.function.Predicate", &["java.lang.Object"]);
}

pub fn consumer_type(heap: &mut Heap) {
    heap.set_parents("java.util.function.Consumer", &["java.lang.Object"]);
}

pub fn supplier_type(heap: &mut Heap) {
    heap.set_parents("java.util.function.Supplier", &["java.lang.Object"]);
}

pub fn runnable_type(heap: &mut Heap) {
    heap.set_parents("java.lang.Runnable", &["java.lang.Object"]);
}
