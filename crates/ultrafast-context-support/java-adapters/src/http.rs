//! Spring HTTP values passed between translated application code and MVC.

use ultrafast_jdk::optional;
use ultrafast_translate::runtime::{Field, Heap, JavaResult, Value};

const ENTITY: &str = "org.springframework.http.HttpEntity";
const RESPONSE: &str = "org.springframework.http.ResponseEntity";
const HEADERS: &str = "org.springframework.http.HttpHeaders";
const METHOD: &str = "org.springframework.http.HttpMethod";
const STATUS: &str = "org.springframework.http.HttpStatus";
const STATUS_CODE: &str = "org.springframework.http.HttpStatusCode";
const OBJECT: &str = "java.lang.Object";

const OK: (&str, i32, i32, &str) = ("OK", 200, 4, "OK");
const CREATED: (&str, i32, i32, &str) = ("CREATED", 201, 5, "Created");
const NO_CONTENT: (&str, i32, i32, &str) = ("NO_CONTENT", 204, 8, "No Content");
const BAD_REQUEST: (&str, i32, i32, &str) = ("BAD_REQUEST", 400, 21, "Bad Request");
const NOT_FOUND: (&str, i32, i32, &str) = ("NOT_FOUND", 404, 25, "Not Found");

#[derive(Clone, Copy)]
struct Response {
    status: Value,
    body: Value,
}

pub fn entity_type(heap: &mut Heap) {
    heap.set_parents(ENTITY, &[OBJECT]);
    heap.register_virtual(ENTITY, "getBody()", get_body);
    heap.register_virtual(ENTITY, "hasBody()", has_body);
}

pub fn response_type(heap: &mut Heap) {
    entity_type(heap);
    status_type(heap);
    heap.set_parents(RESPONSE, &[ENTITY]);
    heap.register_virtual(RESPONSE, "equals(java.lang.Object)", response_equals);
    heap.register_virtual(RESPONSE, "hashCode()", response_hash);
    heap.register_virtual(RESPONSE, "toString()", response_text);
}

pub fn headers_type(heap: &mut Heap) {
    heap.set_parents(HEADERS, &[OBJECT, "java.io.Serializable"]);
}

pub fn method_type(heap: &mut Heap) {
    heap.set_parents(
        METHOD,
        &[OBJECT, "java.lang.Comparable", "java.io.Serializable"],
    );
    heap.register_virtual(METHOD, "equals(java.lang.Object)", method_equals);
    heap.register_virtual(METHOD, "hashCode()", method_hash);
    heap.register_virtual(METHOD, "toString()", method_name);
    heap.register_virtual(METHOD, "compareTo(java.lang.Object)", method_compare);
}

pub fn status_code_type(heap: &mut Heap) {
    heap.set_parents(STATUS_CODE, &[OBJECT, "java.io.Serializable"]);
}

pub fn status_type(heap: &mut Heap) {
    status_code_type(heap);
    heap.set_parents(STATUS, &["java.lang.Enum", STATUS_CODE]);
    heap.register_virtual(STATUS, "value()", status_value);
    heap.register_virtual(STATUS, "toString()", status_text);
}

pub fn authorization(heap: &mut Heap) -> JavaResult {
    Ok(heap.intern(&"Authorization".encode_utf16().collect::<Vec<_>>()))
}

fn method(heap: &mut Heap, name: &str) -> JavaResult {
    let key = format!("{METHOD}#{name}");
    heap.initialize(METHOD, |heap| {
        // Attributed static imports may link the constants without a type site.
        method_type(heap);
        for name in ["GET", "POST"] {
            let text = heap.intern(&name.encode_utf16().collect::<Vec<_>>());
            let method = heap.object(METHOD, &[Field::new("name", "java.lang.String")]);
            heap.put(method, "name", text)?;
            heap.set_static(&format!("{METHOD}#{name}"), method);
        }
        Ok(())
    })?;
    heap.get_static(&key)
}

pub fn method_get(heap: &mut Heap) -> JavaResult {
    method(heap, "GET")
}

pub fn method_post(heap: &mut Heap) -> JavaResult {
    method(heap, "POST")
}

pub fn method_name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.get(receiver, "name")
}

fn method_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if !heap.is_instance(*other, METHOD) {
        return Ok(Value::Boolean(false));
    }
    let a = heap.get(receiver, "name")?;
    let b = heap.get(*other, "name")?;
    Ok(Value::Boolean(a == b))
}

fn method_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let name = heap.get(receiver, "name")?;
    heap.invoke_virtual(name, "hashCode()", &[])
}

fn method_compare(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if *other != Value::Null && !heap.is_instance(*other, METHOD) {
        return Err(heap.throw("java.lang.ClassCastException"));
    }
    let a = heap.get(receiver, "name")?;
    let b = heap.get(*other, "name")?;
    heap.invoke_virtual(a, "compareTo(java.lang.Object)", &[b])
}

fn status(heap: &mut Heap, name: &str) -> JavaResult {
    let key = format!("{STATUS}#{name}");
    heap.initialize(STATUS, |heap| {
        for (name, code, ordinal, reason) in [OK, CREATED, NO_CONTENT, BAD_REQUEST, NOT_FOUND] {
            let name_value = heap.intern(&name.encode_utf16().collect::<Vec<_>>());
            let reason = heap.intern(&reason.encode_utf16().collect::<Vec<_>>());
            let status = heap.object(
                STATUS,
                &[
                    Field::new("$enum_name", "java.lang.String"),
                    Field::new("$enum_ordinal", "int"),
                    Field::new("code", "int"),
                    Field::new("reason", "java.lang.String"),
                ],
            );
            heap.put(status, "$enum_name", name_value)?;
            heap.put(status, "$enum_ordinal", Value::Int(ordinal))?;
            heap.put(status, "code", Value::Int(code))?;
            heap.put(status, "reason", reason)?;
            heap.set_static(&format!("{STATUS}#{name}"), status);
        }
        Ok(())
    })?;
    heap.get_static(&key)
}

pub fn created(heap: &mut Heap) -> JavaResult {
    status(heap, CREATED.0)
}

pub fn no_content(heap: &mut Heap) -> JavaResult {
    status(heap, NO_CONTENT.0)
}

pub fn bad_request(heap: &mut Heap) -> JavaResult {
    status(heap, BAD_REQUEST.0)
}

pub fn not_found(heap: &mut Heap) -> JavaResult {
    status(heap, NOT_FOUND.0)
}

pub fn status_value(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.get(receiver, "code")
}

fn status_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Value::Int(code) = status_value(heap, receiver, &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = heap.get(receiver, "$enum_name")?;
    let mut text: Vec<_> = format!("{code} ").encode_utf16().collect();
    append_text(heap, &mut text, name)?;
    Ok(heap.string(text))
}

pub fn from_optional(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [body] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if *body == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Body must not be null",
        ));
    }
    let body = optional::or_else(heap, *body, &[Value::Null])?;
    let status = status(
        heap,
        if body == Value::Null {
            NOT_FOUND.0
        } else {
            OK.0
        },
    )?;
    let response = heap.object(RESPONSE, &[]);
    heap.set_native_traced(response, Response { status, body }, |state, visit| {
        visit(state.status);
        visit(state.body);
    })?;
    Ok(response)
}

pub fn get_body(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Response>(receiver)?.body)
}

pub fn has_body(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        get_body(heap, receiver, &[])? != Value::Null,
    ))
}

pub fn get_status(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Response>(receiver)?.status)
}

/// Decode a translated response without copying its Java body. This overload
/// supplies no HTTP headers; the same borrowed heap must serialize the body.
pub fn response_parts(heap: &mut Heap, receiver: Value) -> JavaResult<(u16, Value)> {
    let response = *heap.native_mut::<Response>(receiver)?;
    let Value::Int(code) = status_value(heap, response.status, &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let code = u16::try_from(code).map_err(|_| heap.throw("java.lang.VerifyError"))?;
    Ok((code, response.body))
}

fn response_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(receiver) != heap.class(*other) {
        return Ok(Value::Boolean(false));
    }
    let a = *heap.native_mut::<Response>(receiver)?;
    let b = *heap.native_mut::<Response>(*other)?;
    Ok(Value::Boolean(
        spring_equals(heap, a.body, b.body)? && a.status == b.status,
    ))
}

fn spring_equals(heap: &mut Heap, a: Value, b: Value) -> JavaResult<bool> {
    if a == b {
        return Ok(true);
    }
    if a == Value::Null || b == Value::Null {
        return Ok(false);
    }
    if matches!(
        heap.invoke_virtual(a, "equals(java.lang.Object)", &[b])?,
        Value::Boolean(true)
    ) {
        return Ok(true);
    }
    let Some(a_class) = heap.class(a).and_then(|class| class.strip_suffix("[]")) else {
        return Ok(false);
    };
    let Some(b_class) = heap.class(b).and_then(|class| class.strip_suffix("[]")) else {
        return Ok(false);
    };
    let primitive = |name: &str| {
        matches!(
            name,
            "boolean" | "byte" | "char" | "double" | "float" | "int" | "long" | "short"
        )
    };
    if (primitive(a_class) || primitive(b_class)) && a_class != b_class {
        return Ok(false);
    }
    let Value::Int(length) = heap.array_length(a)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.array_length(b)? != Value::Int(length) {
        return Ok(false);
    }
    for i in 0..length {
        let (x, y) = (heap.array_get(a, i)?, heap.array_get(b, i)?);
        if x != y
            && (x == Value::Null
                || y == Value::Null
                || matches!(x, Value::Ref(_))
                    && heap.invoke_virtual(x, "equals(java.lang.Object)", &[y])?
                        != Value::Boolean(true)
                || !matches!(x, Value::Ref(_)))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn response_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let response = *heap.native_mut::<Response>(receiver)?;
    let body = spring_hash(heap, response.body)?;
    let header_and_body = 31_i32.wrapping_mul(31).wrapping_add(body);
    let hash = 29_i32
        .wrapping_mul(header_and_body)
        .wrapping_add(heap.identity_hash(response.status));
    Ok(Value::Int(hash))
}

fn spring_hash(heap: &mut Heap, value: Value) -> JavaResult<i32> {
    if value == Value::Null {
        return Ok(0);
    }
    if heap.class(value).is_some_and(|class| class.ends_with("[]")) {
        let Value::Int(length) = heap.array_length(value)? else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let mut hash = 1_i32;
        for i in 0..length {
            let element = heap.array_get(value, i)?;
            let element = match element {
                Value::Null => 0,
                Value::Boolean(b) => {
                    if b {
                        1231
                    } else {
                        1237
                    }
                }
                Value::Byte(n) => i32::from(n),
                Value::Short(n) => i32::from(n),
                Value::Char(n) => i32::from(n),
                Value::Int(n) => n,
                Value::Long(n) => (n ^ (n >> 32)) as i32,
                _ => object_hash(heap, element)?,
            };
            hash = hash.wrapping_mul(31).wrapping_add(element);
        }
        return Ok(hash);
    }
    object_hash(heap, value)
}

fn object_hash(heap: &mut Heap, value: Value) -> JavaResult<i32> {
    let Value::Int(hash) = heap.invoke_virtual(value, "hashCode()", &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(hash)
}

fn response_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let response = *heap.native_mut::<Response>(receiver)?;
    let mut text = vec![u16::from(b'<')];
    let status = status_text(heap, response.status, &[])?;
    append_text(heap, &mut text, status)?;
    text.push(u16::from(b' '));
    let reason = heap.get(response.status, "reason")?;
    append_text(heap, &mut text, reason)?;
    text.push(u16::from(b','));
    if response.body != Value::Null {
        let body = heap.invoke_virtual(response.body, "toString()", &[])?;
        append_text(heap, &mut text, body)?;
        text.push(u16::from(b','));
    }
    text.extend("[]>".encode_utf16());
    Ok(heap.string(text))
}

fn append_text(heap: &mut Heap, output: &mut Vec<u16>, value: Value) -> JavaResult<()> {
    if value == Value::Null {
        output.extend("null".encode_utf16());
    } else if let Some(units) = heap.string_units(value) {
        output.extend_from_slice(units);
    } else {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_method_constants_install_virtual_names_without_a_type_reference() {
        let mut heap = Heap::default();
        for (make, expected) in [
            (method_get as fn(&mut Heap) -> JavaResult, "GET"),
            (method_post, "POST"),
        ] {
            let method = make(&mut heap).unwrap();
            let name = heap.invoke_virtual(method, "toString()", &[]).unwrap();
            assert_eq!(
                String::from_utf16(heap.string_units(name).unwrap()).unwrap(),
                expected
            );
            assert_eq!(make(&mut heap).unwrap(), method);
        }
    }
}
