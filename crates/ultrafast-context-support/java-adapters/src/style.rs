//! Spring Core utilities over the translated Java heap.

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const CREATOR: &str = "org.springframework.core.style.ToStringCreator";

#[derive(Default)]
struct Creator {
    text: Vec<u16>,
    has_field: bool,
}

pub fn creator_type(heap: &mut Heap) {
    heap.set_parents(CREATOR, &["java.lang.Object"]);
    heap.register_virtual(CREATOR, "toString()", creator_to_string);
}

pub fn creator_init(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [object] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if *object == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "The object to be styled must not be null",
        ));
    }
    let Some(class) = heap.class(*object).map(str::to_owned) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let hash = heap.identity_hash(*object);
    let mut creator = Creator::default();
    if class.ends_with("[]") {
        creator.text.extend(format!("[@{hash:x} ").encode_utf16());
        style(heap, *object, &mut creator.text, 0)?;
    } else {
        let short = short_class(heap, &class);
        creator
            .text
            .extend(format!("[{short}@{hash:x}").encode_utf16());
    }
    // The builder keeps only its rendered UTF-16 buffer and delimiter flag.
    heap.set_native_leaf(receiver, creator)?;
    Ok(Value::Void)
}

pub fn creator_append(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, value] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let field = string_units(heap, *name)?;
    let creator = heap.native_mut::<Creator>(receiver)?;
    if creator.has_field {
        creator.text.push(u16::from(b','));
    }
    creator.has_field = true;
    creator.text.push(u16::from(b' '));
    creator.text.extend(field);
    creator.text.extend(" = ".encode_utf16());
    let mut styled = Vec::new();
    style(heap, *value, &mut styled, 0)?;
    heap.native_mut::<Creator>(receiver)?.text.extend(styled);
    Ok(receiver)
}

pub fn creator_to_string(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let creator = heap.native_mut::<Creator>(receiver)?;
    creator.text.push(u16::from(b']'));
    let snapshot = creator.text.clone();
    Ok(heap.string(snapshot))
}

fn string_units(heap: &mut Heap, value: Value) -> JavaResult<Vec<u16>> {
    if value == Value::Null {
        return Ok("null".encode_utf16().collect());
    }
    match heap.string_units(value) {
        Some(units) => Ok(units.to_vec()),
        None => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn short_class(heap: &Heap, class: &str) -> String {
    if let Some(element) = class.strip_suffix("[]") {
        return format!("{}[]", short_class(heap, element));
    }
    let name = heap.java_class_name(class, false);
    name.rsplit('.').next().unwrap_or(&name).replace('$', ".")
}

fn primitive_class(class: &str) -> Option<&'static str> {
    Some(match class {
        "boolean" => "Boolean",
        "byte" => "Byte",
        "char" => "Character",
        "double" => "Double",
        "float" => "Float",
        "int" => "Integer",
        "long" => "Long",
        "short" => "Short",
        _ => return None,
    })
}

fn style(heap: &mut Heap, value: Value, out: &mut Vec<u16>, depth: u16) -> JavaResult<()> {
    if depth == 256 {
        return Err(heap.throw("java.lang.StackOverflowError"));
    }
    let value = heap.boxed_value(value).unwrap_or(value);
    let primitive = match value {
        Value::Null => Some("[null]".to_owned()),
        Value::Boolean(val) => Some(val.to_string()),
        Value::Byte(val) => Some(val.to_string()),
        Value::Short(val) => Some(val.to_string()),
        Value::Int(val) => Some(val.to_string()),
        Value::Long(val) => Some(val.to_string()),
        Value::Char(unit) => {
            out.push(unit);
            return Ok(());
        }
        _ => None,
    };
    if let Some(primitive) = primitive {
        out.extend(primitive.encode_utf16());
    } else if let Some(units) = heap.string_units(value) {
        out.push(u16::from(b'\''));
        out.extend_from_slice(units);
        out.push(u16::from(b'\''));
    } else if let Some(class) = heap.represented_class(value) {
        out.extend(short_class(heap, class).encode_utf16());
    } else if heap.is_instance(value, "java.lang.reflect.Method") {
        let name = heap.invoke_virtual(value, "getName()", &[])?;
        let declaring = heap.invoke_virtual(value, "getDeclaringClass()", &[])?;
        out.extend(string_units(heap, name)?);
        out.push(u16::from(b'@'));
        let Some(class) = heap.represented_class(declaring) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        out.extend(short_class(heap, class).encode_utf16());
    } else if heap.is_instance(value, "java.util.Map") {
        out.extend("map".encode_utf16());
        let entries = heap.invoke_virtual(value, "entrySet()", &[])?;
        style_elements(heap, entries, out, depth)?;
    } else if heap.is_instance(value, "java.util.Map.Entry")
        || heap.is_instance(value, "java.util.Map$Entry")
    {
        let key = heap.invoke_virtual(value, "getKey()", &[])?;
        style(heap, key, out, depth + 1)?;
        out.extend(" -> ".encode_utf16());
        let value = heap.invoke_virtual(value, "getValue()", &[])?;
        style(heap, value, out, depth + 1)?;
    } else if heap.is_instance(value, "java.util.Collection") {
        let kind = if heap.is_instance(value, "java.util.List") {
            "list"
        } else if heap.is_instance(value, "java.util.Set") {
            "set"
        } else {
            "collection"
        };
        out.extend(kind.encode_utf16());
        style_elements(heap, value, out, depth)?;
    } else if let Some(component) = heap
        .class(value)
        .and_then(|class| class.strip_suffix("[]"))
        .map(str::to_owned)
    {
        let Value::Int(length) = heap.array_length(value)? else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let name = if let Some(wrapper) = primitive_class(&component) {
            if length == 0 { "Object" } else { wrapper }.to_owned()
        } else {
            short_class(heap, &component)
        };
        out.extend(format!("array<{name}>").encode_utf16());
        if length == 0 {
            out.extend("[[empty]]".encode_utf16());
        } else {
            out.push(u16::from(b'['));
            for index in 0..length {
                if index > 0 {
                    out.extend(", ".encode_utf16());
                }
                let element = heap.array_get(value, index)?;
                style(heap, element, out, depth + 1)?;
            }
            out.push(u16::from(b']'));
        }
    } else {
        let converted = heap.invoke_virtual(value, "toString()", &[])?;
        out.extend(string_units(heap, converted)?);
    }
    Ok(())
}

fn style_elements(
    heap: &mut Heap,
    source: Value,
    out: &mut Vec<u16>,
    depth: u16,
) -> JavaResult<()> {
    let iterator = heap.invoke_virtual(source, "iterator()", &[])?;
    let mut first = true;
    loop {
        match heap.invoke_virtual(iterator, "hasNext()", &[])? {
            Value::Boolean(false) => break,
            Value::Boolean(true) => {}
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
        if first {
            out.push(u16::from(b'['));
            first = false;
        } else {
            out.extend(", ".encode_utf16());
        }
        let item = heap.invoke_virtual(iterator, "next()", &[])?;
        style(heap, item, out, depth + 1)?;
    }
    if first {
        out.extend("[[empty]]".encode_utf16());
    } else {
        out.push(u16::from(b']'));
    }
    Ok(())
}
