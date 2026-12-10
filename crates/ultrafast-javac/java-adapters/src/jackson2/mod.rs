//! Same-heap nodes for the Jackson 2 default String tree reader.
mod parse;

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const MAPPER: &str = "com.fasterxml.jackson.databind.ObjectMapper";
const JSON_NODE: &str = "com.fasterxml.jackson.databind.JsonNode";
const TREE_NODE: &str = "com.fasterxml.jackson.core.TreeNode";
const BASE: &str = "com.fasterxml.jackson.databind.node.BaseJsonNode";
const CONTAINER: &str = "com.fasterxml.jackson.databind.node.ContainerNode";
const SCALAR: &str = "com.fasterxml.jackson.databind.node.ValueNode";
const NUMBER: &str = "com.fasterxml.jackson.databind.node.NumericNode";
const PARSE_ERROR: &str = "com.fasterxml.jackson.core.JsonParseException";
const PROCESSING_ERROR: &str = "com.fasterxml.jackson.core.JsonProcessingException";
const STREAM_ERROR: &str = "com.fasterxml.jackson.core.exc.StreamReadException";
const EOF: &str = "com.fasterxml.jackson.core.io.JsonEOFException";
const CONSTRAINT: &str = "com.fasterxml.jackson.core.exc.StreamConstraintsException";
const PREFIX: &str = "com.fasterxml.jackson.databind.node.";

pub fn mapper_type(heap: &mut Heap) {
    heap.set_parents(
        MAPPER,
        &[
            "com.fasterxml.jackson.core.ObjectCodec",
            "java.io.Serializable",
        ],
    );
    node_type(heap);
    parse_error_type(heap);
}

pub fn parse_error_type(heap: &mut Heap) {
    heap.set_parents("java.io.IOException", &["java.lang.Exception"]);
    heap.set_parents(
        "com.fasterxml.jackson.core.JacksonException",
        &["java.io.IOException"],
    );
    heap.set_parents(
        PROCESSING_ERROR,
        &["com.fasterxml.jackson.core.JacksonException"],
    );
    heap.set_parents(STREAM_ERROR, &[PROCESSING_ERROR]);
    heap.set_parents(PARSE_ERROR, &[STREAM_ERROR]);
    heap.set_parents(EOF, &[PARSE_ERROR]);
    heap.set_parents(CONSTRAINT, &[PROCESSING_ERROR]);
}

pub fn node_type(heap: &mut Heap) {
    heap.set_parents(TREE_NODE, &["java.lang.Object"]);
    heap.set_parents(
        JSON_NODE,
        &["java.lang.Object", TREE_NODE, "java.lang.Iterable"],
    );
    heap.set_parents(BASE, &[JSON_NODE, "java.io.Serializable"]);
    heap.set_parents(CONTAINER, &[BASE]);
    heap.set_parents(SCALAR, &[BASE]);
    heap.set_parents(NUMBER, &[SCALAR]);
    for (name, superclass) in [
        ("ObjectNode", CONTAINER),
        ("ArrayNode", CONTAINER),
        ("IntNode", NUMBER),
        ("LongNode", NUMBER),
        ("BigIntegerNode", NUMBER),
        ("DoubleNode", NUMBER),
        ("TextNode", SCALAR),
        ("BooleanNode", SCALAR),
        ("NullNode", SCALAR),
        ("MissingNode", SCALAR),
    ] {
        heap.set_parents(&format!("{PREFIX}{name}"), &[superclass]);
    }
}

pub fn init_mapper(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    // ObjectMapper's built-in defaults are immutable here; no configuration methods are mapped.
    Ok(Value::Void)
}

enum Node {
    Missing,
    Null,
    Boolean(bool),
    Text(Value),
    Int(i32),
    Long(i64),
    Big(String),
    Double(f64),
    Array(Vec<Value>),
    Object(Vec<(Vec<u16>, Value)>),
}

fn node(heap: &mut Heap, node: Node) -> JavaResult {
    let (name, cache) = match &node {
        Node::Missing => ("MissingNode", Some("missing".to_owned())),
        Node::Null => ("NullNode", Some("null".to_owned())),
        Node::Boolean(value) => ("BooleanNode", Some(value.to_string())),
        Node::Text(value) => (
            "TextNode",
            heap.string_units(*value)
                .filter(|text| text.is_empty())
                .map(|_| "empty".to_owned()),
        ),
        Node::Int(value) => (
            "IntNode",
            (-1..=10).contains(value).then(|| value.to_string()),
        ),
        Node::Long(_) => ("LongNode", None),
        Node::Big(_) => ("BigIntegerNode", None),
        Node::Double(_) => ("DoubleNode", None),
        Node::Array(_) => ("ArrayNode", None),
        Node::Object(_) => ("ObjectNode", None),
    };
    let key = cache.map(|suffix| format!("$Jackson2.{name}.{suffix}"));
    if let Some(key) = &key
        && let Ok(value) = heap.get_static(key)
    {
        return Ok(value);
    }
    let value = heap.object(&format!("{PREFIX}{name}"), &[]);
    heap.set_native_traced(value, node, |state, visit| match state {
        Node::Text(value) => visit(*value),
        Node::Array(values) => values.iter().copied().for_each(visit),
        Node::Object(fields) => fields.iter().map(|entry| entry.1).for_each(visit),
        Node::Missing
        | Node::Null
        | Node::Boolean(_)
        | Node::Int(_)
        | Node::Long(_)
        | Node::Big(_)
        | Node::Double(_) => {}
    })?;
    if let Some(key) = key {
        heap.set_static(&key, value);
    }
    Ok(value)
}

pub fn read_tree(heap: &mut Heap, _: Value, args: &[Value]) -> JavaResult {
    let [input] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if input == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "argument \"content\" is null",
        ));
    }
    let Some(input) = heap.string_units(input).map(<[u16]>::to_vec) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    parse::read(heap, &input)
}

fn at_key(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult<Option<Value>> {
    let [key] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let key = heap.string_units(key).map(<[u16]>::to_vec);
    let Node::Object(fields) = heap.native_mut::<Node>(receiver)? else {
        return Ok(None);
    };
    Ok(key.and_then(|key| {
        fields
            .iter()
            .find(|field| field.0 == key)
            .map(|field| field.1)
    }))
}

fn at_index(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult<Option<Value>> {
    let [Value::Int(index)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Node::Array(values) = heap.native_mut::<Node>(receiver)? else {
        return Ok(None);
    };
    Ok(usize::try_from(index)
        .ok()
        .and_then(|index| values.get(index))
        .copied())
}

pub fn get_key(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    Ok(at_key(heap, receiver, args)?.unwrap_or(Value::Null))
}

pub fn get_index(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    Ok(at_index(heap, receiver, args)?.unwrap_or(Value::Null))
}

pub fn path_key(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    match at_key(heap, receiver, args)? {
        Some(value) => Ok(value),
        None => node(heap, Node::Missing),
    }
}

pub fn path_index(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    match at_index(heap, receiver, args)? {
        Some(value) => Ok(value),
        None => node(heap, Node::Missing),
    }
}

pub fn size(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let count = match heap.native_mut::<Node>(receiver)? {
        Node::Object(fields) => fields.len(),
        Node::Array(values) => values.len(),
        _ => 0,
    };
    Ok(Value::Int(count as i32))
}

pub fn text_value(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(match heap.native_mut::<Node>(receiver)? {
        Node::Text(value) => *value,
        _ => Value::Null,
    })
}

pub fn boolean_value(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(matches!(
        heap.native_mut::<Node>(receiver)?,
        Node::Boolean(true)
    )))
}

fn big_low_bits(text: &str) -> i64 {
    let negative = text.starts_with('-');
    let digits = text.trim_start_matches('-').bytes();
    let magnitude = digits.fold(0i64, |acc, digit| {
        acc.wrapping_mul(10).wrapping_add(i64::from(digit - b'0'))
    });
    if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    }
}

pub fn int_value(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(match heap.native_mut::<Node>(receiver)? {
        Node::Int(value) => *value,
        Node::Long(value) => *value as i32,
        Node::Big(value) => big_low_bits(value) as i32,
        Node::Double(value) => *value as i32,
        _ => 0,
    }))
}

pub fn long_value(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Long(match heap.native_mut::<Node>(receiver)? {
        Node::Int(value) => i64::from(*value),
        Node::Long(value) => *value,
        Node::Big(value) => big_low_bits(value),
        Node::Double(value) => *value as i64,
        _ => 0,
    }))
}

macro_rules! predicate {
    ($name:ident, $pattern:pat) => {
        pub fn $name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
            Ok(Value::Boolean(matches!(
                heap.native_mut::<Node>(receiver)?,
                $pattern
            )))
        }
    };
}
predicate!(is_missing, Node::Missing);
predicate!(is_null, Node::Null);
predicate!(is_array, Node::Array(_));
predicate!(is_object, Node::Object(_));
predicate!(is_textual, Node::Text(_));
