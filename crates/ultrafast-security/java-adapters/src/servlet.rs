//! Synchronous servlet filter callbacks on the generated application's heap.

use std::collections::BTreeSet;
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const REQUEST: &str = "jakarta.servlet.http.HttpServletRequest";
const RESPONSE: &str = "jakarta.servlet.http.HttpServletResponse";
const CHAIN: &str = "jakarta.servlet.FilterChain";
const FILTER: &str = "jakarta.servlet.Filter";
const EXCEPTION: &str = "jakarta.servlet.ServletException";
const ONCE: &str = "org.springframework.web.filter.OncePerRequestFilter";
const HOST_REQUEST: &str = "ultrafast.servlet.Request";
const HOST_RESPONSE: &str = "ultrafast.servlet.Response";
const HOST_CHAIN: &str = "ultrafast.servlet.FilterChain";
const CHAIN_SLOT: &str = "doFilter(jakarta.servlet.ServletRequest,jakarta.servlet.ServletResponse)";
const FILTER_SLOT: &str = "doFilter(jakarta.servlet.ServletRequest,jakarta.servlet.ServletResponse,jakarta.servlet.FilterChain)";
const INTERNAL_SLOT: &str = "doFilterInternal(jakarta.servlet.http.HttpServletRequest,jakarta.servlet.http.HttpServletResponse,jakarta.servlet.FilterChain)";
const MARKER_SLOT: &str = "getAlreadyFilteredAttributeName()";
const SKIP_SLOT: &str = "shouldNotFilter(jakarta.servlet.http.HttpServletRequest)";

struct Request {
    headers: Vec<(String, String)>,
    filtering: BTreeSet<Vec<u16>>,
}

/// The host terminal does not own or borrow the heap elsewhere. `binding` is
/// an optional host-created Java handle for the original owned HTTP exchange.
pub type Terminal = fn(&mut Heap, Value, Value, Value) -> JavaResult<()>;

struct Chain {
    request: Value,
    response: Value,
    filters: Vec<Value>,
    cursor: usize,
    terminate: Terminal,
    binding: Value,
}

pub fn request_type(heap: &mut Heap) {
    heap.set_parents(REQUEST, &["jakarta.servlet.ServletRequest"]);
    heap.set_parents(HOST_REQUEST, &["java.lang.Object", REQUEST]);
    heap.register_virtual(HOST_REQUEST, "getHeader(java.lang.String)", get_header);
}

pub fn response_type(heap: &mut Heap) {
    heap.set_parents(RESPONSE, &["jakarta.servlet.ServletResponse"]);
    heap.set_parents(HOST_RESPONSE, &["java.lang.Object", RESPONSE]);
    heap.register_virtual(HOST_RESPONSE, "setStatus(int)", set_status);
    heap.register_virtual(HOST_RESPONSE, "getStatus()", get_status);
}

pub fn chain_type(heap: &mut Heap) {
    heap.set_parents(HOST_CHAIN, &["java.lang.Object", CHAIN]);
    heap.register_virtual(HOST_CHAIN, CHAIN_SLOT, chain_step);
}

pub fn exception_type(heap: &mut Heap) {
    heap.set_parents(EXCEPTION, &["java.lang.Exception"]);
}

pub fn initialize_exception(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [message] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.initialize_throwable(receiver, message, None)?;
    Ok(Value::Void)
}

pub fn once_type(heap: &mut Heap) {
    let generic = "org.springframework.web.filter.GenericFilterBean";
    heap.set_parents(generic, &["java.lang.Object", FILTER]);
    heap.set_parents(ONCE, &[generic]);
    heap.register_virtual(ONCE, FILTER_SLOT, filter);
    heap.register_virtual(ONCE, MARKER_SLOT, marker);
    heap.register_virtual(ONCE, SKIP_SLOT, default_skip);
}

pub fn initialize_once(heap: &mut Heap, _: Value, args: &[Value]) -> JavaResult {
    if !args.is_empty() {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    // Spring's default constructor has no request state. That state is
    // held by the current servlet request, not the filter instance.
    Ok(Value::Void)
}

fn state<T: 'static>(heap: &mut Heap, receiver: Value) -> JavaResult<&mut T> {
    heap.native_mut::<T>(receiver)
}

fn get_header(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if name == Value::Null {
        return Ok(Value::Null);
    }
    let Some(units) = heap.string_units(name) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = String::from_utf16_lossy(units);
    let value = state::<Request>(heap, receiver)?
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(&name))
        .map(|(_, value)| value.encode_utf16().collect());
    Ok(value.map_or(Value::Null, |units| heap.string(units)))
}

struct ResponseState {
    status: i32,
    committed: bool,
}

/// Read the current status without dispatching through a Java wrapper.
pub fn response_status(heap: &mut Heap, response: Value) -> JavaResult<i32> {
    Ok(state::<ResponseState>(heap, response)?.status)
}

/// Set the current status before committing the native HTTP response.
pub fn response_set_status(heap: &mut Heap, response: Value, status: i32) -> JavaResult<()> {
    let response = state::<ResponseState>(heap, response)?;
    if !response.committed {
        response.status = status;
    }
    Ok(())
}

/// Commit the response after MVC has written its body. Subsequent servlet
/// `setStatus` calls have no effect on the HTTP exchange.
pub fn response_commit(heap: &mut Heap, response: Value) -> JavaResult<()> {
    state::<ResponseState>(heap, response)?.committed = true;
    Ok(())
}

fn get_status(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    response_status(heap, receiver).map(Value::Int)
}

fn set_status(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Int(status)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    response_set_status(heap, receiver, status)?;
    Ok(Value::Void)
}

fn marker(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Some(class) = heap.class(receiver) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = heap.java_class_name(class, false);
    Ok(heap.string(format!("{name}.FILTERED").encode_utf16().collect()))
}

fn default_skip(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(false))
}

fn filter(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [request, response, chain] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if !(heap.is_instance(request, REQUEST) && heap.is_instance(response, RESPONSE)) {
        return Err(heap.throw_with_message(
            EXCEPTION,
            "OncePerRequestFilter only supports HTTP requests",
        ));
    }
    let name = heap.invoke_virtual(receiver, MARKER_SLOT, &[])?;
    let Some(name) = heap.string_units(name).map(<[u16]>::to_vec) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let filtered = state::<Request>(heap, request)?.filtering.contains(&name);
    let skip = heap.invoke_virtual(receiver, SKIP_SLOT, &[request])?;
    match skip {
        Value::Boolean(true) => {
            return heap.invoke_virtual(chain, CHAIN_SLOT, &[request, response]);
        }
        Value::Boolean(false) => {}
        _ => return Err(heap.throw("java.lang.VerifyError")),
    }
    if filtered {
        return heap.invoke_virtual(chain, CHAIN_SLOT, &[request, response]);
    }
    state::<Request>(heap, request)?
        .filtering
        .insert(name.clone());
    let result = heap.invoke_virtual(receiver, INTERNAL_SLOT, args);
    state::<Request>(heap, request)?.filtering.remove(&name);
    result
}

fn chain_step(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [request, response] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let current = state::<Chain>(heap, receiver)?;
    if current.request != request || current.response != response {
        return Err(heap.throw_with_message(
            EXCEPTION,
            "Translated servlet request and response wrappers are unsupported",
        ));
    }
    if let Some(&filter) = current.filters.get(current.cursor) {
        current.cursor += 1;
        heap.invoke_virtual(filter, FILTER_SLOT, &[request, response, receiver])?;
    } else {
        let (terminate, binding) = (current.terminate, current.binding);
        terminate(heap, request, response, binding)?;
    }
    Ok(Value::Void)
}

/// Execute one ordinary Servlet REQUEST dispatch synchronously. The host owns
/// the actual HTTP input/output; Java receives references valid only for this
/// request. The filters may short-circuit before calling the terminal.
pub fn dispatch_filters(
    heap: &mut Heap,
    filters: &[Value],
    headers: impl IntoIterator<Item = (String, String)>,
    binding: Value,
    terminate: Terminal,
) -> JavaResult<i32> {
    request_type(heap);
    response_type(heap);
    chain_type(heap);
    exception_type(heap);
    let request = heap.object(HOST_REQUEST, &[]);
    let response = heap.object(HOST_RESPONSE, &[]);
    let chain = heap.object(HOST_CHAIN, &[]);
    // The request owns header text and filter names, not Java handles.
    heap.set_native_leaf(
        request,
        Request {
            headers: headers.into_iter().collect(),
            filtering: BTreeSet::new(),
        },
    )?;
    // The response tracks only status and the commit flag.
    heap.set_native_leaf(
        response,
        ResponseState {
            status: 200,
            committed: false,
        },
    )?;
    heap.set_native_traced(
        chain,
        Chain {
            request,
            response,
            filters: filters.to_vec(),
            cursor: 0,
            terminate,
            binding,
        },
        |state, visit| {
            visit(state.binding);
            visit(state.request);
            visit(state.response);
            state.filters.iter().copied().for_each(visit);
        },
    )?;
    let result = super::authentication::with_request_context(heap, |heap| {
        chain_step(heap, chain, &[request, response])?;
        response_status(heap, response)
    });
    // Invalidate request-scope state with leaf sentinels that hold no handles.
    heap.set_native_leaf(request, ())?;
    heap.set_native_leaf(response, ())?;
    heap.set_native_leaf(chain, ())?;
    result
}
