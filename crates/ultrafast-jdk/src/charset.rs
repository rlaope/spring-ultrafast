//! Standard charset adapters. UTF-8 is the only linked charset factory.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{string_units, write_bytes};

const UTF8_CLASS: &str = "sun.nio.cs.UTF_8";
const UTF8_FIELD: &str = "java.nio.charset.StandardCharsets#UTF_8";

pub fn charset_type(heap: &mut Heap) {
    heap.set_parents(
        "java.nio.charset.Charset",
        &["java.lang.Object", "java.lang.Comparable"],
    );
}

pub fn standard_charsets_type(heap: &mut Heap) {
    charset_type(heap);
    heap.set_parents("java.nio.charset.StandardCharsets", &["java.lang.Object"]);
    heap.set_parents(UTF8_CLASS, &["java.nio.charset.Charset"]);
    let utf8 = heap.object(UTF8_CLASS, &[]);
    heap.set_static(UTF8_FIELD, utf8);
}

pub fn utf8(heap: &mut Heap) -> JavaResult {
    heap.get_static(UTF8_FIELD)
}

pub fn encode(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [charset] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if charset == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    if heap.class(charset) != Some(UTF8_CLASS) {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    let units = string_units(heap, receiver)?;
    let mut encoded = Vec::with_capacity(units.len());
    let mut scalar = [0; 4];
    for value in char::decode_utf16(units.iter().copied()) {
        match value {
            Ok(c) => encoded.extend_from_slice(c.encode_utf8(&mut scalar).as_bytes()),
            Err(_) => encoded.push(b'?'), // Java UTF-8 encoder replacement byte.
        }
    }
    write_bytes(heap, &encoded)
}
