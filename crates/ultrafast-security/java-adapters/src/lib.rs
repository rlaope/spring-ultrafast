//! Heap-backed Spring Security adapters.
#![forbid(unsafe_code)]

pub mod authentication;
#[cfg(feature = "dsl")]
pub mod dsl;
pub mod password;
pub mod servlet;

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const AUTHORITY: &str = "org.springframework.security.core.GrantedAuthority";
const SIMPLE: &str = "org.springframework.security.core.authority.SimpleGrantedAuthority";
const CUSTOMIZER: &str = "org.springframework.security.config.Customizer";
const DEFAULTS: &str = "org.springframework.security.config.Customizer$$Lambda";
const DEFAULT_INSTANCE: &str = "org.springframework.security.config.Customizer#defaultCustomizer";
const CUSTOMIZE_SLOT: &str = "customize(java.lang.Object)";

pub fn granted_authority_type(heap: &mut Heap) {
    heap.set_parents(AUTHORITY, &["java.io.Serializable"]);
}

pub fn authority_type(heap: &mut Heap) {
    granted_authority_type(heap);
    heap.set_parents(SIMPLE, &["java.lang.Object", AUTHORITY]);
    heap.register_virtual(SIMPLE, "getAuthority()", authority);
    heap.register_virtual(SIMPLE, "equals(java.lang.Object)", equals);
    heap.register_virtual(SIMPLE, "hashCode()", hash);
    heap.register_virtual(SIMPLE, "toString()", authority);
}

fn java_is_whitespace(unit: u16) -> bool {
    matches!(unit, 0x0009..=0x000d | 0x001c..=0x0020 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200a | 0x2028 | 0x2029 | 0x205f | 0x3000)
}

pub fn initialize_authority(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [role] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if !heap
        .string_units(role)
        .is_some_and(|s| s.iter().any(|&unit| !java_is_whitespace(unit)))
    {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "A granted authority textual representation is required",
        ));
    }
    heap.set_native_traced(receiver, role, |value, visit| visit(*value))?;
    Ok(Value::Void)
}

pub fn authority(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(*heap.native_mut::<Value>(receiver)?)
}

fn equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if receiver == other {
        return Ok(Value::Boolean(true));
    }
    if !heap.is_instance(other, SIMPLE) {
        return Ok(Value::Boolean(false));
    }
    let left = authority(heap, receiver, &[])?;
    let right = authority(heap, other, &[])?;
    Ok(Value::Boolean(
        heap.string_units(left) == heap.string_units(right),
    ))
}

fn hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let role = authority(heap, receiver, &[])?;
    let Some(text) = heap.string_units(role) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Int(text.iter().fold(0i32, |value, &unit| {
        value.wrapping_mul(31).wrapping_add(i32::from(unit))
    })))
}

pub fn customizer_type(heap: &mut Heap) {
    heap.set_parents(CUSTOMIZER, &["java.lang.Object"]);
    heap.set_parents(DEFAULTS, &["java.lang.Object", CUSTOMIZER]);
    heap.register_virtual(DEFAULTS, CUSTOMIZE_SLOT, customize_default);
}

pub fn with_defaults(heap: &mut Heap, _: &[Value]) -> JavaResult {
    if let Ok(instance) = heap.get_static(DEFAULT_INSTANCE) {
        return Ok(instance);
    }
    customizer_type(heap);
    let instance = heap.object(DEFAULTS, &[]);
    heap.set_static(DEFAULT_INSTANCE, instance);
    Ok(instance)
}

fn customize_default(_: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    // Spring's actual withDefaults callback has an empty body.
    Ok(Value::Void)
}

pub fn abstract_customize(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    // Generated and native concrete implementations take dispatch priority.
    Err(heap.throw("java.lang.AbstractMethodError"))
}
