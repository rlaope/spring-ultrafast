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

pub fn reference_type(_: &mut Heap) {}

pub fn optional_new(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [item] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    if *item == Value::Null
        && let Ok(empty) = h.get_static("fixture.optional.empty")
    {
        return Ok(empty);
    }
    let result = h.object("java.util.Optional", &[]);
    h.set_native(result, *item)?;
    if *item == Value::Null {
        h.set_static("fixture.optional.empty", result);
    }
    Ok(result)
}

pub fn optional_map(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [function] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    require_non_null(h, args)?;
    let item = *h.native_mut::<Value>(receiver)?;
    if item == Value::Null {
        return Ok(receiver);
    }
    let result = h.invoke_virtual(*function, "apply(java.lang.Object)", &[item])?;
    optional_new(h, &[result])
}

pub fn optional_or_else(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [fallback] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    let item = *h.native_mut::<Value>(receiver)?;
    Ok(if item == Value::Null { *fallback } else { item })
}

pub fn object_equals(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [left, right] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    if left == right || *left == Value::Null {
        return Ok(Value::Boolean(left == right));
    }
    h.invoke_virtual(*left, "equals(java.lang.Object)", &[*right])
}

pub fn object_hash(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [object] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    if *object == Value::Null {
        return Ok(Value::Int(0));
    }
    h.invoke_virtual(*object, "hashCode()", &[])
}

pub fn object_string(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [object] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    if *object == Value::Null {
        return Ok(h.intern(&[110, 117, 108, 108]));
    }
    h.invoke_virtual(*object, "toString()", &[])
}

pub fn require_non_null(h: &mut Heap, args: &[Value]) -> JavaResult {
    match args {
        [Value::Null] => Err(h.throw("java.lang.NullPointerException")),
        [v] => Ok(*v),
        _ => Err(h.throw("java.lang.VerifyError")),
    }
}

const NATURAL: &str = "java.util.Comparators$NaturalOrderComparator";
pub fn comparator_type(h: &mut Heap) {
    h.set_parents(NATURAL, &["java.lang.Enum", "java.util.Comparator"]);
    h.register_virtual(
        NATURAL,
        "compare(java.lang.Object,java.lang.Object)",
        natural_compare,
    );
    let comparator = h.object(NATURAL, &[]);
    h.set_static("fixture.naturalOrder", comparator);
}

pub fn natural_order(h: &mut Heap, _: &[Value]) -> JavaResult {
    h.get_static("fixture.naturalOrder")
}

pub fn natural_compare(h: &mut Heap, _: Value, args: &[Value]) -> JavaResult {
    let [left, right] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.invoke_virtual(*left, "compareTo(java.lang.Object)", &[*right])
}

pub fn object_class(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.object_class(receiver)
}

pub fn class_assignable(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [actual] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.class_is_assignable_from(receiver, *actual)
}

pub fn class_name(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.class_name(receiver, false)
}

pub fn class_simple_name(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.class_name(receiver, true)
}

pub fn string_bytes(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [bytes] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.initialize_string_utf8(receiver, *bytes)?;
    Ok(Value::Void)
}

pub fn string_chars(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [chars] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.initialize_string_chars(receiver, *chars)?;
    Ok(Value::Void)
}

pub fn throwable_from_cause(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [cause] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.initialize_throwable_from_cause(receiver, *cause)?;
    Ok(Value::Void)
}

pub fn throwable_with_message(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [message] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.initialize_throwable(receiver, *message, None)?;
    Ok(Value::Void)
}

pub fn throwable_message(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.throwable_message(receiver)
}

pub fn throwable_cause(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.throwable_cause(receiver)
}

pub fn throwable_string(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    h.throwable_to_string(receiver)
}

pub fn throwable_suppress(h: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [secondary] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    h.add_suppressed(receiver, *secondary)?;
    Ok(Value::Void)
}

pub fn mac_get_instance(h: &mut Heap, args: &[Value]) -> JavaResult {
    let [algorithm] = args else {
        return Err(h.throw("java.lang.VerifyError"));
    };
    let mac = h.object("javax.crypto.Mac", &[]);
    h.set_native(mac, *algorithm)?;
    Ok(mac)
}

pub fn mac_get_algorithm(h: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(*h.native_mut::<Value>(receiver)?)
}

pub fn deprecated(h: &mut Heap, site: AnnotationSite) -> JavaResult<()> {
    if site.target != "AdapterProbe" || site.name != "java.lang.Deprecated" || site.line != 1 {
        return Err(h.throw("java.lang.VerifyError"));
    }
    h.set_static("fixture.deprecated", Value::Boolean(true));
    Ok(())
}
