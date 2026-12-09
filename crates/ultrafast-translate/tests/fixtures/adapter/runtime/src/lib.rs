#![forbid(unsafe_code)]
use ultrafast_translate::runtime::{AnnotationSite, Heap, JavaResult, Value};

pub fn math_type(h: &mut Heap) {
    h.set_parents("java.lang.Math", &["java.lang.Object"]);
}

pub fn atomic_type(h: &mut Heap) {
    h.set_parents(
        "java.util.concurrent.atomic.AtomicInteger",
        &["java.lang.Number"],
    );
}

#[cfg(feature = "math")]
pub fn abs(h: &mut Heap, args: &[Value]) -> JavaResult {
    // Also verify that the generated heap actually ran both startup hooks.
    if h.get_static("fixture.deprecated")? != Value::Boolean(true) {
        return Err(h.throw("java.lang.VerifyError"));
    }
    match args {
        [Value::Int(n)] => Ok(Value::Int(n.wrapping_abs())),
        _ => Err(h.throw("java.lang.VerifyError")),
    }
}

pub fn atomic_new(h: &mut Heap, this: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(value)] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.set_native(this, *value)?;
    Ok(Value::Void)
}

pub fn increment(h: &mut Heap, this: Value, _: &[Value]) -> JavaResult {
    add(h, this, &[Value::Int(1)])
}

pub fn add(h: &mut Heap, this: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(delta)] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    let value = h.native_mut::<i32>(this)?;
    *value = value.wrapping_add(*delta);
    Ok(Value::Int(*value))
}

pub fn text(h: &mut Heap, this: Value, _: &[Value]) -> JavaResult {
    let value = h.native_mut::<i32>(this)?.to_string();
    Ok(h.string(value.encode_utf16().collect()))
}

pub fn boolean_true(h: &mut Heap) -> JavaResult {
    h.box_primitive(Value::Boolean(true))
}

const LIST: &str = "java.util.Collections$SingletonList";
const ITER: &str = "java.util.Collections$SingletonIterator";
pub fn list_type(h: &mut Heap) {
    h.set_parents("java.util.List", &["java.lang.Iterable"]);
    h.set_parents(LIST, &["java.util.List"]);
    h.set_parents(ITER, &["java.util.Iterator"]);
    h.register_virtual(LIST, "iterator()", iterator);
    h.register_virtual(ITER, "hasNext()", has_next);
    h.register_virtual(ITER, "next()", next);
}
pub fn collections_type(_: &mut Heap) {}
pub fn singleton(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [item] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    let list = h.object(LIST, &[]);
    h.set_native(list, *item)?;
    Ok(list)
}
fn iterator(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let item = *h.native_mut::<Value>(receiver)?;
    let iter = h.object(ITER, &[]);
    h.set_native(iter, Some(item))?;
    Ok(iter)
}
fn has_next(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        h.native_mut::<Option<Value>>(receiver)?.is_some(),
    ))
}
fn next(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.native_mut::<Option<Value>>(receiver)?
        .take()
        .ok_or_else(|| h.throw("java.util.NoSuchElementException"))
}

pub fn function_type(h: &mut Heap) {
    h.set_parents("java.util.function.Function", &["java.lang.Object"]);
}

// Function.apply is abstract. Generated lambda classes take the virtual
// branch; reaching the interface declaration itself is a Java linkage error.
pub fn apply_abstract(h: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(h.throw("java.lang.AbstractMethodError"))
}

pub fn deprecated(h: &mut Heap, site: AnnotationSite) -> JavaResult<()> {
    if site.target != "AdapterProbe" || site.name != "java.lang.Deprecated" || site.line != 1 {
        return Err(h.throw("java.lang.VerifyError"));
    }
    h.set_static("fixture.deprecated", Value::Boolean(true));
    Ok(())
}
