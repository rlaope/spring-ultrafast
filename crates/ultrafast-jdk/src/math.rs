//! Arbitrary-precision integers and exact scaled decimal values.
use std::cmp::Ordering;

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

mod integer;
use integer::BigInt;

const INTEGER: &str = "java.math.BigInteger";
const DECIMAL: &str = "java.math.BigDecimal";

#[derive(Clone, Copy)]
struct Decimal {
    unscaled: i64,
    scale: i32,
    text: Option<Value>,
}

pub fn integer_type(heap: &mut Heap) {
    heap.set_parents(INTEGER, &["java.lang.Number", "java.lang.Comparable"]);
    heap.register_virtual(INTEGER, "equals(java.lang.Object)", integer_equals);
    heap.register_virtual(INTEGER, "hashCode()", integer_hash);
    heap.register_virtual(INTEGER, "toString()", integer_text);
}

pub fn decimal_type(heap: &mut Heap) {
    integer_type(heap);
    heap.set_parents(DECIMAL, &["java.lang.Number", "java.lang.Comparable"]);
    heap.register_virtual(DECIMAL, "equals(java.lang.Object)", decimal_equals);
    heap.register_virtual(DECIMAL, "hashCode()", decimal_hash);
    heap.register_virtual(DECIMAL, "toString()", decimal_text);
}

fn verify(heap: &mut Heap) -> ultrafast_translate::runtime::Thrown {
    heap.throw("java.lang.VerifyError")
}

fn order(order: Ordering) -> Value {
    Value::Int(match order {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

fn integer_value(heap: &mut Heap, integer: BigInt) -> JavaResult {
    if integer.bits() > i32::MAX as u64 {
        return Err(heap.throw("java.lang.ArithmeticException"));
    }
    let value = heap.object(INTEGER, &[]);
    // The integer payload contains only the numeric value.
    heap.set_native_leaf(value, integer)?;
    Ok(value)
}

fn cached_integer(heap: &mut Heap, n: i64) -> JavaResult {
    if !(-16..=16).contains(&n) {
        return integer_value(heap, BigInt::from(n));
    }
    let key = format!("{INTEGER}#cache:{n}");
    if let Ok(value) = heap.get_static(&key) {
        return Ok(value);
    }
    let value = integer_value(heap, BigInt::from(n))?;
    heap.set_static(&key, value);
    Ok(value)
}

pub fn integer_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(n)] = *args else {
        return Err(verify(heap));
    };
    cached_integer(heap, n)
}

pub fn integer_sign(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(heap.native_mut::<BigInt>(receiver)?.sign()))
}

pub fn integer_add(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    let b = heap.native_mut::<BigInt>(other)?.clone();
    let a = heap.native_mut::<BigInt>(receiver)?;
    if b.sign() == 0 {
        return Ok(receiver);
    }
    if a.sign() == 0 {
        return Ok(other);
    }
    let result = a.add(&b);
    if result.sign() == 0 {
        cached_integer(heap, 0)
    } else {
        integer_value(heap, result)
    }
}

pub fn integer_subtract(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    let b = heap.native_mut::<BigInt>(other)?.clone();
    let a = heap.native_mut::<BigInt>(receiver)?;
    if b.sign() == 0 {
        return Ok(receiver);
    }
    let result = a.add(&b.negate());
    if result.sign() == 0 {
        cached_integer(heap, 0)
    } else {
        integer_value(heap, result)
    }
}

pub fn integer_multiply(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    let b = heap.native_mut::<BigInt>(other)?.clone();
    let a = heap.native_mut::<BigInt>(receiver)?;
    if a.sign() == 0 || b.sign() == 0 {
        return cached_integer(heap, 0);
    }
    if a.bits() + b.bits() - 1 > i32::MAX as u64 {
        return Err(heap.throw("java.lang.ArithmeticException"));
    }
    let result = a.multiply(&b);
    integer_value(heap, result)
}

pub fn integer_compare(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    let b = heap.native_mut::<BigInt>(other)?.clone();
    Ok(order(heap.native_mut::<BigInt>(receiver)?.cmp(&b)))
}

fn integer_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    if heap.class(other) != Some(INTEGER) {
        return Ok(Value::Boolean(false));
    }
    let b = heap.native_mut::<BigInt>(other)?.clone();
    Ok(Value::Boolean(*heap.native_mut::<BigInt>(receiver)? == b))
}

fn integer_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let integer = heap.native_mut::<BigInt>(receiver)?;
    let magnitude = integer.limbs().iter().rev().fold(0_i32, |hash, &limb| {
        hash.wrapping_mul(31).wrapping_add(limb as i32)
    });
    Ok(Value::Int(magnitude.wrapping_mul(integer.sign())))
}

pub fn integer_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let integer = heap.native_mut::<BigInt>(receiver)?;
    if integer.sign() == 0 {
        return Ok(heap.intern(&[u16::from(b'0')]));
    }
    let text = integer.to_string();
    Ok(heap.string(text.encode_utf16().collect()))
}

fn decimal_value(heap: &mut Heap, unscaled: i64, scale: i32) -> JavaResult {
    let key = ((scale == 0 && (0..=10).contains(&unscaled))
        || (unscaled == 0 && (0..=15).contains(&scale)))
    .then(|| format!("{DECIMAL}#cache:{unscaled}:{scale}"));
    if let Some(key) = &key
        && let Ok(value) = heap.get_static(key)
    {
        return Ok(value);
    }
    let value = heap.object(DECIMAL, &[]);
    heap.set_native_traced(
        value,
        Decimal {
            unscaled,
            scale,
            text: None,
        },
        |state, visit| state.text.into_iter().for_each(visit),
    )?;
    if let Some(key) = key {
        heap.set_static(&key, value);
    }
    Ok(value)
}

pub fn decimal_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(n)] = *args else {
        return Err(verify(heap));
    };
    decimal_value(heap, n, 0)
}

pub fn scaled_decimal(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(to_scale), Value::Int(scale)] = *args else {
        return Err(verify(heap));
    };
    decimal_value(heap, to_scale, scale)
}

#[cfg(feature = "jdk-formatter-data")]
pub(crate) fn formatting_decimal(
    heap: &mut Heap,
    receiver: Value,
) -> JavaResult<Option<(i64, i32)>> {
    if heap.class(receiver) == Some(DECIMAL) {
        let d = heap.native_mut::<Decimal>(receiver)?;
        Ok(Some((d.unscaled, d.scale)))
    } else {
        Ok(None)
    }
}

#[cfg(feature = "jdk-formatter-data")]
pub(crate) fn formatting_integer(
    heap: &mut Heap,
    receiver: Value,
    radix: u8,
) -> JavaResult<Option<(bool, String)>> {
    if heap.class(receiver) != Some(INTEGER) {
        return Ok(None);
    }
    let integer = heap.native_mut::<BigInt>(receiver)?;
    let negative = integer.sign() < 0;
    let digits = if radix == 16 {
        use std::fmt::Write as _;
        let mut out = String::new();
        if let Some((&high, low)) = integer.limbs().split_last() {
            let _ = write!(out, "{high:x}");
            for limb in low.iter().rev() {
                let _ = write!(out, "{limb:08x}");
            }
        } else {
            out.push('0');
        }
        out
    } else {
        integer.to_string().trim_start_matches('-').to_owned()
    };
    Ok(Some((negative, digits)))
}

pub fn decimal_scale(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(heap.native_mut::<Decimal>(receiver)?.scale))
}

pub fn decimal_unscaled(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let n = heap.native_mut::<Decimal>(receiver)?.unscaled;
    if n == i64::MIN {
        // OpenJDK reserves Long.MIN_VALUE as the compact-storage sentinel,
        // sharing the corresponding inflated BigInteger across these values.
        let key = "java.math.BigDecimal#inflated-long-min";
        if let Ok(value) = heap.get_static(key) {
            return Ok(value);
        }
        let value = integer_value(heap, BigInt::from(n))?;
        heap.set_static(key, value);
        Ok(value)
    } else {
        cached_integer(heap, n)
    }
}

fn compare_decimal(a: Decimal, b: Decimal) -> Ordering {
    let sign = a.unscaled.signum();
    let signs = sign.cmp(&b.unscaled.signum());
    if signs != Ordering::Equal || sign == 0 {
        return signs;
    }
    let x = a.unscaled.unsigned_abs().to_string();
    let y = b.unscaled.unsigned_abs().to_string();
    // Compare adjusted exponents first so scales near Integer.MIN_VALUE or
    // MAX_VALUE don't require constructing a huge power of ten.
    let x_exponent = x.len() as i64 - i64::from(a.scale);
    let y_exponent = y.len() as i64 - i64::from(b.scale);
    let magnitude = x_exponent.cmp(&y_exponent).then_with(|| {
        use std::iter::repeat;
        let width = x.len().max(y.len());
        x.bytes()
            .chain(repeat(b'0'))
            .take(width)
            .cmp(y.bytes().chain(repeat(b'0')).take(width))
    });
    if sign < 0 {
        magnitude.reverse()
    } else {
        magnitude
    }
}

pub fn decimal_compare(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    let a = *heap.native_mut::<Decimal>(receiver)?;
    let b = *heap.native_mut::<Decimal>(other)?;
    Ok(order(compare_decimal(a, b)))
}

pub fn decimal_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(verify(heap));
    };
    if heap.class(other) != Some(DECIMAL) {
        return Ok(Value::Boolean(false));
    }
    let a = *heap.native_mut::<Decimal>(receiver)?;
    let b = *heap.native_mut::<Decimal>(other)?;
    Ok(Value::Boolean(
        a.unscaled == b.unscaled && a.scale == b.scale,
    ))
}

fn decimal_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Decimal {
        unscaled, scale, ..
    } = *heap.native_mut::<Decimal>(receiver)?;
    let magnitude = unscaled.unsigned_abs();
    let hash = ((magnitude >> 32) as i32)
        .wrapping_mul(31)
        .wrapping_add(magnitude as i32);
    Ok(Value::Int(
        hash.wrapping_mul(unscaled.signum() as i32)
            .wrapping_mul(31)
            .wrapping_add(scale),
    ))
}

pub fn decimal_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Decimal {
        unscaled,
        scale,
        text,
    } = *heap.native_mut::<Decimal>(receiver)?;
    if let Some(text) = text {
        return Ok(text);
    }
    let sign = if unscaled < 0 { "-" } else { "" };
    let digits = unscaled.unsigned_abs().to_string();
    let adjusted = digits.len() as i64 - i64::from(scale) - 1;
    let text = if scale == 0 {
        format!("{sign}{digits}")
    } else if scale > 0 && adjusted >= -6 {
        let split = digits.len() as i64 - i64::from(scale);
        if split > 0 {
            let (integer, fraction) = digits.split_at(split as usize);
            format!("{sign}{integer}.{fraction}")
        } else {
            format!("{sign}0.{}{digits}", "0".repeat((-split) as usize))
        }
    } else {
        let (first, tail) = digits.split_at(1);
        let dot = if tail.is_empty() { "" } else { "." };
        format!("{sign}{first}{dot}{tail}E{adjusted:+}")
    };
    let text = heap.string(text.encode_utf16().collect());
    heap.native_mut::<Decimal>(receiver)?.text = Some(text);
    Ok(text)
}
