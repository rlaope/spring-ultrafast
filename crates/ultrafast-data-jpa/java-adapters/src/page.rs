use ultrafast_jdk::{list, stream};
use ultrafast_translate::runtime::{Heap, JavaResult, Value, VirtualAdapter};

use crate::argument;

const PAGEABLE: &str = "org.springframework.data.domain.Pageable";
const REQUEST: &str = "org.springframework.data.domain.PageRequest";
const ABSTRACT_REQUEST: &str = "org.springframework.data.domain.AbstractPageRequest";
const UNPAGED: &str = "org.springframework.data.domain.Unpaged";
const UNPAGED_SINGLETON: &str = "org.springframework.data.domain.Unpaged#INSTANCE";
const PAGE: &str = "org.springframework.data.domain.Page";
const IMPL: &str = "org.springframework.data.domain.PageImpl";
const CHUNK: &str = "org.springframework.data.domain.Chunk";
const SLICE: &str = "org.springframework.data.domain.Slice";
const STREAMABLE: &str = "org.springframework.data.util.Streamable";
const ARRAY_LIST: &str = "java.util.ArrayList";
const WRAPPER: &str = "java.util.Collections$UnmodifiableRandomAccessList";

pub fn pageable_type(heap: &mut Heap) {
    heap.set_parents(PAGEABLE, &["java.lang.Object"]);
    heap.set_parents(UNPAGED, &[PAGEABLE]);
    heap.register_virtual(PAGEABLE, "isPaged()", is_paged);
    heap.register_virtual(UNPAGED, "isPaged()", is_unpaged);
    for slot in ["getPageNumber()", "getPageSize()", "getOffset()"] {
        heap.register_virtual(UNPAGED, slot, immutable);
    }
}

pub fn page_request_type(heap: &mut Heap) {
    pageable_type(heap);
    heap.set_parents(
        ABSTRACT_REQUEST,
        &["java.lang.Object", PAGEABLE, "java.io.Serializable"],
    );
    heap.set_parents(REQUEST, &[ABSTRACT_REQUEST]);
    let methods: &[(&str, VirtualAdapter)] = &[
        ("getPageNumber()", page_number),
        ("getPageSize()", page_size),
        ("getOffset()", offset),
        ("equals(java.lang.Object)", request_equals),
        ("hashCode()", request_hash),
        ("toString()", request_text),
    ];
    for &(slot, adapter) in methods {
        heap.register_virtual(REQUEST, slot, adapter);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub property: String,
    pub descending: bool,
    pub ignore_case: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Request {
    number: i32,
    size: i32,
    sort: Vec<Order>,
}

pub fn page_request_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Int(number), Value::Int(size)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    page_request_with_sort(heap, number, size, &[])
}

/// Attach default Spring Data sort parameters to the original Pageable value.
pub fn page_request_with_sort(
    heap: &mut Heap,
    number: i32,
    size: i32,
    parameters: &[String],
) -> JavaResult {
    if number < 0 {
        return Err(argument(heap, "Page index must not be less than zero"));
    }
    if size < 1 {
        return Err(argument(heap, "Page size must not be less than one"));
    }
    page_request_type(heap);
    let reference = heap.object(REQUEST, &[]);
    // The request keeps numeric bounds and owned sort-property descriptors.
    heap.set_native_leaf(
        reference,
        Request {
            number,
            size,
            sort: parse_sort(parameters),
        },
    )?;
    Ok(reference)
}

fn parse_sort(parameters: &[String]) -> Vec<Order> {
    let mut orders = Vec::new();
    for param in parameters {
        let mut parts = param
            .split(',')
            .filter(|part| part.chars().any(|ch| ch != '.' && !ch.is_whitespace()))
            .collect::<Vec<_>>();
        let ignore_case = parts
            .last()
            .is_some_and(|last| last.eq_ignore_ascii_case("ignorecase"));
        if ignore_case {
            parts.pop();
        }
        let descending = parts
            .last()
            .is_some_and(|last| last.eq_ignore_ascii_case("desc"));
        if descending
            || parts
                .last()
                .is_some_and(|last| last.eq_ignore_ascii_case("asc"))
        {
            parts.pop();
        }
        orders.extend(parts.into_iter().map(|property| Order {
            property: property.to_owned(),
            descending,
            ignore_case,
        }));
    }
    orders
}

pub(crate) fn sort(heap: &mut Heap, pageable: Value) -> JavaResult<Vec<Order>> {
    Ok(heap.native_mut::<Request>(pageable)?.sort.clone())
}

/// Equality key for the supported immutable PageRequest and unpaged values.
pub fn cache_key(heap: &mut Heap, pageable: Value) -> JavaResult<String> {
    match heap.class(pageable) {
        Some(REQUEST) => {
            let Request { number, size, sort } = heap.native_mut::<Request>(pageable)?;
            if sort.is_empty() {
                Ok(format!("page:{number}:{size}"))
            } else {
                Ok(format!("page:{number}:{size}:{sort:?}"))
            }
        }
        Some(UNPAGED) => Ok("page:unpaged".into()),
        _ if pageable == Value::Null => Ok("null".into()),
        _ => Err(argument(heap, "unsupported Pageable cache key")),
    }
}

pub fn page_number(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(heap.native_mut::<Request>(receiver)?.number))
}

pub fn page_size(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(heap.native_mut::<Request>(receiver)?.size))
}

pub fn offset(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let request = heap.native_mut::<Request>(receiver)?;
    Ok(Value::Long(
        i64::from(request.number) * i64::from(request.size),
    ))
}

fn request_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, REQUEST) {
        return Ok(Value::Boolean(false));
    }
    let left = heap.native_mut::<Request>(receiver)?.clone();
    Ok(Value::Boolean(left == *heap.native_mut::<Request>(other)?))
}

fn request_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let request = heap.native_mut::<Request>(receiver)?;
    let abstract_hash = 31i32
        .wrapping_add(request.number)
        .wrapping_mul(31)
        .wrapping_add(request.size);
    // Keep the empty-list Java hash. Include equality fields for ordered requests.
    let sort_hash = request.sort.iter().fold(1i32, |hash, order| {
        let property = order.property.encode_utf16().fold(0i32, |h, code| {
            h.wrapping_mul(31).wrapping_add(i32::from(code))
        });
        hash.wrapping_mul(31).wrapping_add(
            property
                .wrapping_mul(31)
                .wrapping_add(i32::from(order.descending) * 2 + i32::from(order.ignore_case)),
        )
    });
    Ok(Value::Int(
        abstract_hash
            .wrapping_mul(31)
            .wrapping_add(31)
            .wrapping_add(sort_hash),
    ))
}

fn request_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Request { number, size, sort } = heap.native_mut::<Request>(receiver)?;
    let sort = if sort.is_empty() {
        "UNSORTED".to_owned()
    } else {
        sort.iter()
            .map(|order| {
                let direction = if order.descending { "DESC" } else { "ASC" };
                let ignore = if order.ignore_case {
                    ", ignoring case"
                } else {
                    ""
                };
                format!("{}: {direction}{ignore}", order.property)
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let description = format!("Page request [number: {number}, size {size}, sort: {sort}]");
    Ok(heap.string(description.encode_utf16().collect()))
}

fn is_paged(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(true))
}
fn is_unpaged(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(false))
}
fn immutable(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw("java.lang.UnsupportedOperationException"))
}

fn unpaged(heap: &mut Heap) -> Value {
    if let Ok(existing) = heap.get_static(UNPAGED_SINGLETON) {
        return existing;
    }
    let value = heap.object(UNPAGED, &[]);
    heap.set_static(UNPAGED_SINGLETON, value);
    value
}

pub fn page_type(heap: &mut Heap) {
    pageable_type(heap);
    heap.set_parents(
        STREAMABLE,
        &["java.lang.Iterable", "java.util.function.Supplier"],
    );
    heap.set_parents(SLICE, &[STREAMABLE]);
    heap.set_parents(PAGE, &[SLICE]);
    heap.set_parents(CHUNK, &["java.lang.Object", SLICE, "java.io.Serializable"]);
    heap.set_parents(IMPL, &[CHUNK, PAGE]);
    heap.set_parents(
        WRAPPER,
        &[
            "java.util.List",
            "java.util.RandomAccess",
            "java.io.Serializable",
        ],
    );
    list::array_list_type(heap);
    let methods: &[(&str, VirtualAdapter)] = &[
        ("getTotalElements()", total_elements),
        ("getNumberOfElements()", number_of_elements),
        ("getTotalPages()", total_pages),
        ("getContent()", content),
        ("iterator()", page_iterator),
        ("isEmpty()", streamable_is_empty),
        ("stream()", streamable_stream),
        ("map(java.util.function.Function)", page_map),
        ("equals(java.lang.Object)", page_equals),
        ("hashCode()", page_hash),
        ("toString()", page_text),
    ];
    for &(slot, adapter) in methods {
        heap.register_virtual(IMPL, slot, adapter);
    }
    for (slot, adapter) in [
        ("size()", list_size as VirtualAdapter),
        ("get(int)", list_get),
        ("contains(java.lang.Object)", list_contains),
        ("iterator()", list_iterator),
        ("toArray()", list_to_array),
        ("toArray(java.lang.Object[])", list_to_array_typed),
        ("equals(java.lang.Object)", list_equals),
        ("hashCode()", list_hash),
        ("toString()", list_text),
        ("add(java.lang.Object)", immutable),
        ("addAll(java.util.Collection)", immutable),
    ] {
        heap.register_virtual(WRAPPER, slot, adapter);
    }
}

#[derive(Clone, Copy)]
struct Chunk {
    content: Value,
    count: i32,
    pageable: Value,
    total: i64,
}

fn trace_chunk(chunk: &Chunk, visit: &mut dyn FnMut(Value)) {
    visit(chunk.content);
    visit(chunk.pageable);
}

pub(crate) fn new_list(heap: &mut Heap) -> JavaResult {
    let list = heap.object(ARRAY_LIST, &[]);
    list::initialize(heap, list, &[])?;
    Ok(list)
}

fn paged(heap: &mut Heap, value: Value) -> JavaResult<bool> {
    match heap.invoke_virtual(value, "isPaged()", &[])? {
        Value::Boolean(paged) => Ok(paged),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn int_slot(heap: &mut Heap, value: Value, slot: &str) -> JavaResult<i32> {
    match heap.invoke_virtual(value, slot, &[])? {
        Value::Int(value) => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn state(
    heap: &mut Heap,
    content: Value,
    count: i32,
    pageable: Value,
    mut total: i64,
) -> JavaResult<Chunk> {
    if count != 0 && paged(heap, pageable)? {
        let Value::Long(offset) = heap.invoke_virtual(pageable, "getOffset()", &[])? else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let size = i64::from(int_slot(heap, pageable, "getPageSize()")?);
        if offset.wrapping_add(size) > total {
            total = offset.wrapping_add(i64::from(count));
        }
    }
    Ok(Chunk {
        content,
        count,
        pageable,
        total,
    })
}

pub fn page_initialize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [source, pageable, Value::Long(total)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if source == Value::Null {
        return Err(argument(heap, "Content must not be null"));
    }
    if pageable == Value::Null {
        return Err(argument(heap, "Pageable must not be null"));
    }
    page_type(heap);
    let content = new_list(heap)?;
    heap.invoke_virtual(content, "addAll(java.util.Collection)", &[source])?;
    let count = int_slot(heap, content, "size()")?;
    let chunk = state(heap, content, count, pageable, total)?;
    heap.set_native_traced(receiver, chunk, trace_chunk)?;
    Ok(Value::Void)
}

pub fn empty(heap: &mut Heap, _: &[Value]) -> JavaResult {
    page_type(heap);
    let content = new_list(heap)?;
    let pageable = unpaged(heap);
    let receiver = heap.object(IMPL, &[]);
    heap.set_native_traced(
        receiver,
        Chunk {
            content,
            count: 0,
            pageable,
            total: 0,
        },
        trace_chunk,
    )?;
    Ok(receiver)
}

pub(crate) fn page_from_values(
    heap: &mut Heap,
    values: &[Value],
    pageable: Value,
    total: i64,
) -> JavaResult {
    page_type(heap);
    let content = new_list(heap)?;
    for &value in values {
        heap.invoke_virtual(content, "add(java.lang.Object)", &[value])?;
    }
    let count = i32::try_from(values.len()).map_err(|_| heap.throw("java.lang.VerifyError"))?;
    let chunk = state(heap, content, count, pageable, total)?;
    let reference = heap.object(IMPL, &[]);
    heap.set_native_traced(reference, chunk, trace_chunk)?;
    Ok(reference)
}

pub fn number_of_elements(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(heap.native_mut::<Chunk>(receiver)?.count))
}

pub fn total_elements(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Long(heap.native_mut::<Chunk>(receiver)?.total))
}

pub fn total_pages(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Chunk {
        count,
        pageable,
        total,
        ..
    } = *heap.native_mut::<Chunk>(receiver)?;
    let size = if paged(heap, pageable)? {
        int_slot(heap, pageable, "getPageSize()")?
    } else {
        count
    };
    Ok(Value::Int(if size == 0 {
        1
    } else {
        (total as f64 / f64::from(size)).ceil() as i32
    }))
}

pub fn content(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let list = heap.native_mut::<Chunk>(receiver)?.content;
    let wrapper = heap.object(WRAPPER, &[]);
    heap.set_native_traced(wrapper, list, |list, visit| visit(*list))?;
    Ok(wrapper)
}

fn page_iterator(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let list = heap.native_mut::<Chunk>(receiver)?.content;
    heap.invoke_virtual(list, "iterator()", &[])
}

pub fn streamable_is_empty(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let iterator = heap.invoke_virtual(receiver, "iterator()", &[])?;
    match heap.invoke_virtual(iterator, "hasNext()", &[])? {
        Value::Boolean(has_next) => Ok(Value::Boolean(!has_next)),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn streamable_stream(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    stream::collection_stream(heap, receiver, &[])
}

pub fn page_map(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [mapper] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if mapper == Value::Null {
        return Err(argument(heap, "Function must not be null"));
    }
    let Chunk {
        content,
        count,
        pageable,
        total,
    } = *heap.native_mut::<Chunk>(receiver)?;
    let output = new_list(heap)?;
    for index in 0..count {
        let item = heap.invoke_virtual(content, "get(int)", &[Value::Int(index)])?;
        let mapped = heap.invoke_virtual(mapper, "apply(java.lang.Object)", &[item])?;
        heap.invoke_virtual(output, "add(java.lang.Object)", &[mapped])?;
    }
    let chunk = state(heap, output, count, pageable, total)?;
    let result = heap.object(IMPL, &[]);
    heap.set_native_traced(result, chunk, trace_chunk)?;
    Ok(result)
}

fn page_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, IMPL) {
        return Ok(Value::Boolean(false));
    }
    let left = *heap.native_mut::<Chunk>(receiver)?;
    let right = *heap.native_mut::<Chunk>(other)?;
    if left.total != right.total
        || heap.invoke_virtual(left.content, "equals(java.lang.Object)", &[right.content])?
            != Value::Boolean(true)
    {
        return Ok(Value::Boolean(false));
    }
    if left.pageable == right.pageable {
        return Ok(Value::Boolean(true));
    }
    heap.invoke_virtual(left.pageable, "equals(java.lang.Object)", &[right.pageable])
}

fn page_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let chunk = *heap.native_mut::<Chunk>(receiver)?;
    let content = int_slot(heap, chunk.content, "hashCode()")?;
    // Spring Data's singleton Unpaged.hashCode is its unsorted Sort hash (1).
    let pageable = if heap.class(chunk.pageable) == Some(UNPAGED) {
        1
    } else {
        int_slot(heap, chunk.pageable, "hashCode()")?
    };
    Ok(Value::Int(
        31i32
            .wrapping_add(content)
            .wrapping_mul(31)
            .wrapping_add(pageable)
            .wrapping_mul(31)
            .wrapping_add((chunk.total ^ ((chunk.total as u64 >> 32) as i64)) as i32),
    ))
}

fn page_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let chunk = *heap.native_mut::<Chunk>(receiver)?;
    let number = if paged(heap, chunk.pageable)? {
        int_slot(heap, chunk.pageable, "getPageNumber()")?
    } else {
        0
    };
    let Value::Int(pages) = total_pages(heap, receiver, &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let first = if chunk.count == 0 {
        Value::Null
    } else {
        heap.invoke_virtual(chunk.content, "get(int)", &[Value::Int(0)])?
    };
    let name = if first == Value::Null {
        "UNKNOWN".encode_utf16().collect()
    } else {
        let class = heap.object_class(first)?;
        let name = heap.class_name(class, false)?;
        let Some(units) = heap.string_units(name) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        units.to_vec()
    };
    let mut text: Vec<_> = format!("Page {} of {pages} containing ", number.wrapping_add(1))
        .encode_utf16()
        .collect();
    text.extend(name);
    text.extend(" instances".encode_utf16());
    Ok(heap.string(text))
}

macro_rules! delegate {
    ($name:ident, $slot:literal) => {
        fn $name(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
            let list = *heap.native_mut::<Value>(receiver)?;
            heap.invoke_virtual(list, $slot, args)
        }
    };
}

delegate!(list_size, "size()");
delegate!(list_get, "get(int)");
delegate!(list_contains, "contains(java.lang.Object)");
delegate!(list_iterator, "iterator()");
delegate!(list_to_array, "toArray()");
delegate!(list_to_array_typed, "toArray(java.lang.Object[])");
delegate!(list_equals, "equals(java.lang.Object)");
delegate!(list_hash, "hashCode()");
delegate!(list_text, "toString()");
