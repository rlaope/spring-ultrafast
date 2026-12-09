//! Locale-independent simple case comparison using the build JDK's Unicode data.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::string_units;

const FOLD: &[(u32, u32)] = include!(concat!(env!("OUT_DIR"), "/case_table.rs"));

fn fold(cp: u32) -> u32 {
    if cp < 0x80 {
        return (cp as u8).to_ascii_lowercase().into();
    }
    FOLD.binary_search_by_key(&cp, |&(from, _)| from)
        .map_or(cp, |index| FOLD[index].1)
}

fn around(units: &[u16], i: &mut usize) -> u32 {
    let u = units[*i];
    let high = 0xd800..=0xdbff;
    let low = 0xdc00..=0xdfff;
    let pair = if high.contains(&u) {
        units.get(*i + 1).filter(|l| low.contains(*l)).map(|&l| {
            *i += 1;
            (u, l)
        })
    } else if low.contains(&u) && *i > 0 && high.contains(&units[*i - 1]) {
        Some((units[*i - 1], u))
    } else {
        None
    };
    pair.map_or(u.into(), |(h, l)| {
        0x10000 + ((u32::from(h) - 0xd800) << 10) + (u32::from(l) - 0xdc00)
    })
}

fn equal(a: &[u16], b: &[u16]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    // OpenJDK checks code units first (the usual case) and expands surrogate
    // pairs around a mismatch. Unpaired surrogates keep their original value.
    let (mut i, mut j) = (0, 0);
    while let (Some(&x), Some(&y)) = (a.get(i), b.get(j)) {
        if x != y
            && fold(x.into()) != fold(y.into())
            && fold(around(a, &mut i)) != fold(around(b, &mut j))
        {
            return false;
        }
        i += 1;
        j += 1;
    }
    true
}

pub fn equals_ignore_case(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    string_units(heap, receiver)?;
    if other == Value::Null {
        return Ok(Value::Boolean(false));
    }
    string_units(heap, other)?;
    Ok(Value::Boolean(
        heap.string_units(receiver)
            .zip(heap.string_units(other))
            .is_some_and(|(a, b)| equal(a, b)),
    ))
}
