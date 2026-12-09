//! Selected Guava string, integer and precondition utilities.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

macro_rules! type_registration {
    ($name:ident, $class:literal) => {
        pub fn $name(heap: &mut Heap) {
            heap.set_parents($class, &["java.lang.Object"]);
        }
    };
}
type_registration!(strings_type, "com.google.common.base.Strings");
type_registration!(preconditions_type, "com.google.common.base.Preconditions");
type_registration!(more_objects_type, "com.google.common.base.MoreObjects");
type_registration!(ints_type, "com.google.common.primitives.Ints");

fn unary(heap: &mut Heap, args: &[Value]) -> JavaResult<Value> {
    match args {
        &[value] => Ok(value),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

pub fn is_null_or_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(Value::Boolean(
        value == Value::Null || heap.string_units(value).is_some_and(<[u16]>::is_empty),
    ))
}

pub fn null_to_empty(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(if value == Value::Null {
        heap.intern(&[])
    } else {
        value
    })
}

pub fn empty_to_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    Ok(if heap.string_units(value).is_some_and(<[u16]>::is_empty) {
        Value::Null
    } else {
        value
    })
}

pub fn repeat(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [value, Value::Int(count)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if value == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    if count == 0 {
        return Ok(heap.intern(&[]));
    }
    if count == 1 {
        return Ok(value);
    }
    if count < 0 {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            &format!("invalid count: {count}"),
        ));
    }
    let Some(units) = heap.string_units(value) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let size = units.len() as u64 * count as u64;
    if size > i32::MAX as u64 {
        return Err(heap.throw_with_message(
            "java.lang.ArrayIndexOutOfBoundsException",
            &format!("Required array size too large: {size}"),
        ));
    }
    let mut output = Vec::new();
    if output.try_reserve_exact(size as usize).is_err() {
        return Err(heap.throw("java.lang.OutOfMemoryError"));
    }
    if !units.is_empty() {
        for _ in 0..count {
            output.extend_from_slice(units);
        }
    }
    Ok(heap.string(output))
}

fn surrogate_pair_at(value: &[u16], index: usize) -> bool {
    matches!(value.get(index), Some(0xd800..=0xdbff))
        && matches!(value.get(index.saturating_add(1)), Some(0xdc00..=0xdfff))
}

fn common(heap: &mut Heap, args: &[Value], suffix: bool) -> JavaResult {
    let [a, b] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if a == Value::Null || b == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let Some((a_units, b_units)) = heap.string_units(a).zip(heap.string_units(b)) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let range = if suffix {
        let run = a_units
            .iter()
            .rev()
            .zip(b_units.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let (ia, ib) = (a_units.len() - run, b_units.len() - run);
        let trim = run > 0
            && (ia
                .checked_sub(1)
                .is_some_and(|i| surrogate_pair_at(a_units, i))
                || ib
                    .checked_sub(1)
                    .is_some_and(|i| surrogate_pair_at(b_units, i)));
        ia + usize::from(trim)..a_units.len()
    } else {
        let run = a_units
            .iter()
            .zip(b_units)
            .take_while(|(a, b)| a == b)
            .count();
        let trim = run
            .checked_sub(1)
            .is_some_and(|i| surrogate_pair_at(a_units, i) || surrogate_pair_at(b_units, i));
        0..run - usize::from(trim)
    };
    if range.len() == a_units.len() {
        return Ok(a);
    }
    if range.is_empty() {
        return Ok(heap.intern(&[]));
    }
    let result = a_units[range].to_vec();
    Ok(heap.string(result))
}

pub fn common_prefix(heap: &mut Heap, args: &[Value]) -> JavaResult {
    common(heap, args, false)
}
pub fn common_suffix(heap: &mut Heap, args: &[Value]) -> JavaResult {
    common(heap, args, true)
}

pub fn first_non_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [first, second] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if first != Value::Null {
        Ok(first)
    } else if second != Value::Null {
        Ok(second)
    } else {
        Err(heap.throw_with_message("java.lang.NullPointerException", "Both parameters are null"))
    }
}

fn check(heap: &mut Heap, args: &[Value], kind: &str) -> JavaResult {
    let [Value::Boolean(predicate), message] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if predicate {
        return Ok(Value::Void);
    }
    let message = if message == Value::Null {
        heap.intern(&[110, 117, 108, 108])
    } else {
        heap.invoke_virtual(message, "toString()", &[])?
    };
    let thrown = heap.throw(kind);
    heap.initialize_throwable(thrown.0, message, None)?;
    Err(thrown)
}

pub fn check_argument(heap: &mut Heap, args: &[Value]) -> JavaResult {
    check(heap, args, "java.lang.IllegalArgumentException")
}

pub fn check_state(heap: &mut Heap, args: &[Value]) -> JavaResult {
    check(heap, args, "java.lang.IllegalStateException")
}

pub fn check_not_null(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let value = unary(heap, args)?;
    if value == Value::Null {
        Err(heap.throw("java.lang.NullPointerException"))
    } else {
        Ok(value)
    }
}

pub fn checked_cast(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(value)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    i32::try_from(value).map(Value::Int).map_err(|_| {
        heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            &format!("Out of range: {value}"),
        )
    })
}

pub fn saturated_cast(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(value)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Int(
        value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    ))
}
