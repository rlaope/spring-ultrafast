//! Language-only Locale constants used by application formatters.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const LOCALE: &str = "java.util.Locale";
const ENGLISH: &str = "java.util.Locale#ENGLISH";

struct LanguageLocale(&'static str);

pub fn locale_type(heap: &mut Heap) {
    heap.set_parents(
        LOCALE,
        &[
            "java.lang.Object",
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
}

pub fn english(heap: &mut Heap) -> JavaResult {
    if let Ok(value) = heap.get_static(ENGLISH) {
        return Ok(value);
    }
    let value = heap.object(LOCALE, &[]);
    heap.set_native(value, LanguageLocale("en"))?;
    heap.set_static(ENGLISH, value);
    Ok(value)
}

pub fn equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(other) != Some(LOCALE) {
        return Ok(Value::Boolean(false));
    }
    let language = heap.native_mut::<LanguageLocale>(receiver)?.0;
    Ok(Value::Boolean(
        language == heap.native_mut::<LanguageLocale>(other)?.0,
    ))
}

pub fn hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let language = heap.native_mut::<LanguageLocale>(receiver)?.0;
    let hash = language
        .bytes()
        .fold(0_i32, |h, b| h.wrapping_mul(31).wrapping_add(i32::from(b)));
    Ok(Value::Int(hash))
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let language = heap.native_mut::<LanguageLocale>(receiver)?.0;
    Ok(heap.string(language.encode_utf16().collect()))
}
