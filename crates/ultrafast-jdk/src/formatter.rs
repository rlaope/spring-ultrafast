//! Java Formatter adapters over UTF-16 and the reentrant Java heap.
mod spec;

use ultrafast_translate::runtime::{Heap, JavaResult, Thrown, Value};

use self::spec::{ALT, Argument, GROUP, LEFT, PARENS, PLUS, Piece, SPACE, Spec, ZERO};
use crate::{full_case, locale, math, string_units};

const FORMATTER: &str = "java.util.Formatter";
const FORMATTABLE: &str = "java.util.Formattable";

// Limit individual formatting requests before allocations of client-supplied
// widths/precisions can exhaust the entire native process (the JVM can OOM too).
const MAX_UNITS: usize = 16 * 1024 * 1024;

struct Formatter {
    locale: Value,
    output: Vec<u16>,
}

#[derive(Clone, Copy)]
struct Symbols {
    zero: u16,
    group: u16,
    point: u16,
}

const ASCII: Symbols = Symbols {
    zero: b'0' as u16,
    group: b',' as u16,
    point: b'.' as u16,
};
include!(concat!(env!("OUT_DIR"), "/formatter_table.rs"));

fn symbols_for(parts: &[String; 5]) -> Symbols {
    let [language, script, region, variant, extensions] = parts;
    let find = |tag: &str| {
        NUMBER_SYMBOLS
            .binary_search_by_key(&tag, |row| row.0)
            .ok()
            .map(|i| NUMBER_SYMBOLS[i].1)
    };
    let first = if language.is_empty() {
        "und"
    } else {
        language.as_str()
    };
    let variants = [
        [first, script, region, variant, extensions],
        [first, script, region, variant, ""],
        [first, script, region, "", ""],
        [first, script, "", "", ""],
        [first, "", region, "", ""],
        [first, "", "", "", ""],
    ];
    variants
        .into_iter()
        .find_map(|parts| {
            let tag = parts
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            find(&tag)
        })
        .unwrap_or(ASCII)
}

pub fn formatter_type(heap: &mut Heap) {
    heap.set_parents(
        FORMATTER,
        &["java.lang.Object", "java.io.Closeable", "java.io.Flushable"],
    );
    spec::exception_types(heap);
}

pub fn formattable_type(heap: &mut Heap) {
    heap.set_parents(FORMATTABLE, &[]);
}

pub fn exception_type(heap: &mut Heap) {
    spec::exception_types(heap);
}

pub fn initialize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let locale = match *args {
        [] => locale::formatting_default(heap)?,
        [locale] => locale,
        _ => return Err(verify(heap)),
    };
    heap.set_native_traced(
        receiver,
        Formatter {
            locale,
            output: Vec::new(),
        },
        |state, visit| visit(state.locale),
    )?;
    Ok(Value::Void)
}

pub fn format_locale(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Formatter>(receiver)?.locale)
}

fn verify(heap: &mut Heap) -> Thrown {
    heap.throw("java.lang.VerifyError")
}

fn oom(heap: &mut Heap) -> Thrown {
    heap.throw("java.lang.OutOfMemoryError")
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let output = heap.native_mut::<Formatter>(receiver)?.output.clone();
    Ok(heap.string(output))
}

pub fn string_format(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let (locale_args, format_args) = match args {
        [_, _] => (&args[..0], args),
        [_, _, _] => (&args[..1], &args[1..]),
        _ => return Err(verify(heap)),
    };
    let receiver = heap.object(FORMATTER, &[]);
    initialize(heap, receiver, locale_args)?;
    format(heap, receiver, format_args)?;
    text(heap, receiver, &[])
}

fn append(heap: &mut Heap, receiver: Value, units: &[u16]) -> JavaResult<()> {
    let output = &mut heap.native_mut::<Formatter>(receiver)?.output;
    if output.len().saturating_add(units.len()) > MAX_UNITS
        || output.try_reserve(units.len()).is_err()
    {
        return Err(oom(heap));
    }
    output.extend_from_slice(units);
    Ok(())
}

pub fn format(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [format, arguments] = *args else {
        return Err(verify(heap));
    };
    if format == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Cannot invoke \"String.length()\" because \"s\" is null",
        ));
    }
    // Copy input units once so Java callbacks may reenter this heap; never keep a
    // borrow of the receiver buffer across an invoke_virtual call.
    let input = string_units(heap, format)?.to_vec();
    let pieces = spec::parse(&input).map_err(|error| error.throw(heap))?;
    let argc = match arguments {
        Value::Null => None,
        _ => match heap.array_length(arguments)? {
            Value::Int(n) => Some(n as usize),
            _ => return Err(verify(heap)),
        },
    };
    let mut ordinary = 0;
    let mut previous = None;
    for piece in pieces {
        match piece {
            Piece::Literal(units) => append(heap, receiver, units)?,
            Piece::Conversion(spec) => {
                let index = match spec.argument {
                    Argument::None => None,
                    Argument::Explicit(index) => Some(index),
                    Argument::Ordinary => {
                        let index = ordinary;
                        ordinary += 1;
                        Some(index)
                    }
                    Argument::Previous => {
                        Some(previous.ok_or_else(|| spec.missing_argument().throw(heap))?)
                    }
                };
                if let Some(index) = index {
                    let value = match argc {
                        None => Value::Null,
                        Some(n) if index < n => heap.array_get(arguments, index as i32)?,
                        Some(_) => return Err(spec.missing_argument().throw(heap)),
                    };
                    previous = Some(index);
                    render(heap, receiver, &spec, value)?;
                } else if spec.conversion == 'n' {
                    let newline: &[u16] = if cfg!(windows) { &[13, 10] } else { &[10] };
                    append(heap, receiver, newline)?;
                } else {
                    let units = padded(heap, &spec, vec![u16::from(b'%')])?;
                    append(heap, receiver, &units)?;
                }
            }
        }
    }
    Ok(receiver)
}

fn padded(heap: &mut Heap, spec: &Spec, mut text: Vec<u16>) -> JavaResult<Vec<u16>> {
    let n = spec.width.unwrap_or(0).saturating_sub(text.len());
    if n == 0 {
        return Ok(text);
    }
    if n > MAX_UNITS {
        return Err(oom(heap));
    }
    if spec.has(LEFT) {
        text.resize(text.len() + n, u16::from(b' '));
        Ok(text)
    } else {
        let mut result = vec![u16::from(b' '); n];
        result.append(&mut text);
        Ok(result)
    }
}

fn format_text(
    heap: &mut Heap,
    spec: &Spec,
    language: &str,
    mut units: Vec<u16>,
) -> JavaResult<Vec<u16>> {
    if matches!(spec.conversion, 's' | 'b' | 'h')
        && let Some(p) = spec.precision
    {
        units.truncate(p);
    }
    if spec.upper
        && let Some(upper) = full_case::transform(&units, language, true)
    {
        units = upper;
    }
    padded(heap, spec, units)
}

fn class_error(heap: &mut Heap, spec: &Spec, value: Value) -> Thrown {
    let class = heap
        .class(value)
        .map(|class| heap.java_class_name(class, false))
        .unwrap_or_default();
    spec.bad_argument(&class).throw(heap)
}

fn render(heap: &mut Heap, receiver: Value, spec: &Spec, value: Value) -> JavaResult<()> {
    if spec.conversion == 's' && heap.is_instance(value, FORMATTABLE) {
        let flags = i32::from(spec.has(LEFT))
            | (i32::from(spec.upper) << 1)
            | (i32::from(spec.has(ALT)) << 2);
        heap.invoke_virtual(
            value,
            "formatTo(java.util.Formatter,int,int,int)",
            &[
                receiver,
                Value::Int(flags),
                Value::Int(spec.width.map_or(-1, |n| n as i32)),
                Value::Int(spec.precision.map_or(-1, |n| n as i32)),
            ],
        )?;
        return Ok(());
    }
    if spec.conversion == 's' && spec.has(ALT) {
        return Err(spec.mismatch(ALT).throw(heap));
    }
    let locale_value = heap.native_mut::<Formatter>(receiver)?.locale;
    let parts = if locale_value == Value::Null {
        None
    } else {
        Some(locale::formatting_locale(heap, locale_value)?)
    };
    let global_language = if spec.upper && parts.is_none() {
        let default = locale::get_default(heap, &[])?;
        locale::language(heap, default)?
    } else {
        String::new()
    };
    let language = parts
        .as_ref()
        .map_or(global_language.as_str(), |parts| parts[0].as_str());
    let primitive = heap.boxed_value(value).unwrap_or(value);
    let units = match (spec.conversion, value) {
        ('b', _) => {
            let result = match primitive {
                Value::Boolean(b) => b,
                _ => value != Value::Null,
            };
            format_text(
                heap,
                spec,
                language,
                result.to_string().encode_utf16().collect(),
            )?
        }
        (_, Value::Null) => format_text(heap, spec, language, "null".encode_utf16().collect())?,
        ('s', _) => {
            let string = heap.invoke_virtual(value, "toString()", &[])?;
            let units = if string == Value::Null {
                "null".encode_utf16().collect()
            } else {
                string_units(heap, string)?.to_vec()
            };
            format_text(heap, spec, language, units)?
        }
        ('h', _) => {
            let Value::Int(hash) = heap.invoke_virtual(value, "hashCode()", &[])? else {
                return Err(verify(heap));
            };
            format_text(
                heap,
                spec,
                language,
                format!("{hash:x}").encode_utf16().collect(),
            )?
        }
        ('c', _) => {
            let cp = match primitive {
                Value::Char(c) => i32::from(c),
                Value::Byte(n) => i32::from(n),
                Value::Short(n) => i32::from(n),
                Value::Int(n) => n,
                _ => return Err(class_error(heap, spec, value)),
            };
            let units = match cp {
                0..=0xffff => vec![cp as u16],
                0x10000..=0x10ffff => {
                    let offset = cp - 0x10000;
                    vec![
                        0xd800 + (offset >> 10) as u16,
                        0xdc00 + (offset & 0x3ff) as u16,
                    ]
                }
                _ => return Err(Spec::bad_code_point(cp).throw(heap)),
            };
            format_text(heap, spec, language, units)?
        }
        ('d' | 'x', _) => {
            let hex = spec.conversion == 'x';
            let (negative, digits) = if let Some(parts) =
                math::formatting_integer(heap, value, if hex { 16 } else { 10 })?
            {
                parts
            } else {
                let (signed, unsigned) = match primitive {
                    Value::Byte(n) => (i64::from(n), u64::from(n as u8)),
                    Value::Short(n) => (i64::from(n), u64::from(n as u16)),
                    Value::Int(n) => (i64::from(n), u64::from(n as u32)),
                    Value::Long(n) => (n, n as u64),
                    _ => return Err(class_error(heap, spec, value)),
                };
                if hex {
                    for flag in [PARENS, SPACE, PLUS] {
                        if spec.has(flag) {
                            return Err(spec.mismatch(flag).throw(heap));
                        }
                    }
                    (false, format!("{unsigned:x}"))
                } else {
                    (signed < 0, signed.unsigned_abs().to_string())
                }
            };
            let symbols = if hex {
                ASCII
            } else {
                parts.as_ref().map_or(ASCII, symbols_for)
            };
            numeric(heap, spec, negative, &digits, "", symbols)?
        }
        ('f', _) => {
            let Some((unscaled, scale)) = math::formatting_decimal(heap, value)? else {
                return Err(class_error(heap, spec, value));
            };
            let precision = spec.precision.unwrap_or(6);
            let digits = fixed_decimal(heap, unscaled.unsigned_abs(), scale, precision)?;
            let (integer, fraction) = digits.split_at(digits.len() - precision);
            numeric(
                heap,
                spec,
                unscaled < 0,
                integer,
                fraction,
                parts.as_ref().map_or(ASCII, symbols_for),
            )?
        }
        _ => return Err(verify(heap)),
    };
    append(heap, receiver, &units)
}

fn fixed_decimal(
    heap: &mut Heap,
    coefficient: u64,
    scale: i32,
    precision: usize,
) -> JavaResult<String> {
    let mut digits = coefficient.to_string().into_bytes();
    let padding = precision as i64 - i64::from(scale);
    if precision >= MAX_UNITS || (coefficient != 0 && padding > (MAX_UNITS - digits.len()) as i64) {
        return Err(oom(heap));
    }
    if coefficient == 0 {
        digits.truncate(1);
    } else if padding >= 0 {
        digits.resize(digits.len() + padding as usize, b'0');
    } else {
        let keep = digits.len() as i64 + padding;
        let round_up = keep >= 0 && digits[keep as usize] >= b'5';
        digits.truncate(keep.max(0) as usize);
        if round_up {
            let mut carry = true;
            for digit in digits.iter_mut().rev() {
                if *digit < b'9' {
                    *digit += 1;
                    carry = false;
                    break;
                }
                *digit = b'0';
            }
            if carry {
                digits.insert(0, b'1');
            }
        }
    }
    let padding = (precision + 1).saturating_sub(digits.len());
    let mut rounded = "0".repeat(padding);
    rounded.extend(digits.into_iter().map(char::from));
    Ok(rounded)
}

fn numeric(
    heap: &mut Heap,
    spec: &Spec,
    negative: bool,
    digits: &str,
    fraction: &str,
    symbols: Symbols,
) -> JavaResult<Vec<u16>> {
    let mut text = Vec::new();
    let parens = negative && spec.has(PARENS);
    let sign = if parens {
        Some(b'(')
    } else if negative {
        Some(b'-')
    } else if spec.has(PLUS) {
        Some(b'+')
    } else if spec.has(SPACE) {
        Some(b' ')
    } else {
        None
    };
    text.extend(sign.map(u16::from));
    let hex = spec.conversion == 'x';
    if hex && spec.has(ALT) {
        text.extend([
            u16::from(b'0'),
            u16::from(if spec.upper { b'X' } else { b'x' }),
        ]);
    }
    let prefix = text.len();
    let digit = |b: u8| match b {
        b'0'..=b'9' => symbols.zero + u16::from(b - b'0'),
        _ if spec.upper => u16::from(b.to_ascii_uppercase()),
        _ => u16::from(b),
    };
    let size = digits.len();
    for (i, b) in digits.bytes().enumerate() {
        if spec.has(GROUP) && i != 0 && (size - i).is_multiple_of(3) {
            text.push(symbols.group);
        }
        text.push(digit(b));
    }
    if spec.conversion == 'f' && (!fraction.is_empty() || spec.has(ALT)) {
        text.push(symbols.point);
        text.extend(fraction.bytes().map(digit));
    }
    if parens {
        text.push(u16::from(b')'));
    }
    if spec.has(ZERO) {
        let fill = spec.width.unwrap_or(0).saturating_sub(text.len());
        if fill > MAX_UNITS {
            return Err(oom(heap));
        }
        text.splice(prefix..prefix, std::iter::repeat_n(symbols.zero, fill));
        Ok(text)
    } else {
        padded(heap, spec, text)
    }
}
