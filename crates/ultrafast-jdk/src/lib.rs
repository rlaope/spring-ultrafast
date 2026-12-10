//! OpenJDK adapters for the translated Java heap.
#![forbid(unsafe_code)]

pub mod atomic;
pub mod base64_url;
#[cfg(feature = "jdk-case-data")]
pub mod case;
pub mod charset;
pub mod class;
pub mod collections;
pub mod comparator;
pub mod crypto;
#[cfg(feature = "jdk-formatter-data")]
pub mod formatter;
#[cfg(feature = "jdk-full-case")]
pub mod full_case;
pub mod function;
#[cfg(feature = "jdk-hash-data")]
pub mod hash;
pub mod lang;
pub mod list;
pub mod locale;
pub mod math;
pub mod objects;
pub mod optional;
#[doc(hidden)]
pub mod regex;
pub mod stream;
pub mod throwable;
pub mod time;

#[cfg(test)]
mod gc_tests;

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

fn string_units(heap: &mut Heap, value: Value) -> JavaResult<&[u16]> {
    if value == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    // Check the kind before borrowing the contents across the return boundary.
    if heap.string_units(value).is_none() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    Ok(heap.string_units(value).unwrap_or_default())
}

fn read_bytes(heap: &mut Heap, array: Value) -> JavaResult<Vec<u8>> {
    let Value::Int(length) = heap.array_length(array)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    (0..length)
        .map(|i| match heap.array_get(array, i)? {
            Value::Byte(byte) => Ok(byte as u8),
            _ => Err(heap.throw("java.lang.VerifyError")),
        })
        .collect()
}

fn write_bytes(heap: &mut Heap, bytes: &[u8]) -> JavaResult {
    let length =
        i32::try_from(bytes.len()).map_err(|_| heap.throw("java.lang.OutOfMemoryError"))?;
    let value = heap.array("byte", length)?;
    for (i, &byte) in bytes.iter().enumerate() {
        heap.array_put(value, i as i32, Value::Byte(byte as i8))?;
    }
    Ok(value)
}
