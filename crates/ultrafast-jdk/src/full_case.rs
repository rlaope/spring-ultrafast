//! Full String case conversion over the build JDK's Unicode data.
mod word;

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use crate::{locale, string_units};
use word::{Dictionary, WordRules};

type CaseMap = (u32, &'static [u16], &'static [u16]);
include!(concat!(env!("OUT_DIR"), "/full_case_table.rs"));

pub fn lower(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    convert(heap, receiver, args, false)
}

pub fn upper(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    convert(heap, receiver, args, true)
}

fn convert(heap: &mut Heap, receiver: Value, args: &[Value], upper: bool) -> JavaResult {
    string_units(heap, receiver)?;
    let locale = match *args {
        [] => locale::get_default(heap, &[])?,
        [locale] => locale,
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    let language = locale::language(heap, locale)?;
    let source = string_units(heap, receiver)?;
    Ok(match transform(source, &language, upper) {
        Some(result) => heap.string(result),
        None => receiver,
    })
}

pub(super) fn transform(source: &[u16], language: &str, upper: bool) -> Option<Vec<u16>> {
    // The JDK checks the prefix using the ordinary mappings (and enters
    // the full UTF-16 loop at a surrogate, even if it ultimately stays
    // unchanged). Consequently equality of the result is not an identity test.
    let start = source.iter().position(|&c| {
        let cp = u32::from(c);
        (0xd800..=0xdfff).contains(&c)
            || if upper {
                flags(cp) & 16 != 0
            } else {
                !ordinary(cp, false).is_empty()
            }
    })?;
    let mut out = Vec::with_capacity(source.len());
    out.extend_from_slice(&source[..start]);
    let mut at = start;
    while at < source.len() {
        let (cp, width) = code_point(source, at);
        let end = at + width;
        if let Some(mapped) = special(source, at, end, cp, language, upper) {
            out.extend_from_slice(mapped);
        } else {
            let mapped = ordinary(cp, upper);
            out.extend_from_slice(if mapped.is_empty() {
                &source[at..end]
            } else {
                mapped
            });
        }
        at = end;
    }
    Some(out)
}

fn ordinary(cp: u32, up: bool) -> &'static [u16] {
    CASE_MAP
        .binary_search_by_key(&cp, |&(key, _, _)| key)
        .map_or(&[], |i| {
            let (_, lower, upper) = CASE_MAP[i];
            if up { upper } else { lower }
        })
}

fn special(
    source: &[u16],
    at: usize,
    end: usize,
    cp: u32,
    lang: &str,
    up: bool,
) -> Option<&'static [u16]> {
    match (lang, cp, up) {
        ("tr" | "az", 0x0069, true) => Some(&[0x0130]),
        ("tr" | "az", 0x0130, false) => Some(&[0x0069]),
        ("tr" | "az", 0x0307, false) if preceding(source, at, |c| c == 0x0049) => Some(&[]),
        ("tr" | "az", 0x0049, false) if !following(source, end, |c| c == 0x0307, false) => {
            Some(&[0x0131])
        }
        ("lt", 0x00cc, false) => Some(&[0x0069, 0x0307, 0x0300]),
        ("lt", 0x00cd, false) => Some(&[0x0069, 0x0307, 0x0301]),
        ("lt", 0x0128, false) => Some(&[0x0069, 0x0307, 0x0303]),
        ("lt", 0x0049 | 0x004a | 0x012e, false)
            if following(source, end, |c| flags(c) & 3 == 1, true) =>
        {
            Some(match cp {
                0x0049 => &[0x0069, 0x0307],
                0x004a => &[0x006a, 0x0307],
                _ => &[0x012f, 0x0307],
            })
        }
        ("lt", 0x0307, true) if preceding(source, at, |c| flags(c) & 8 != 0) => Some(&[]),
        (_, 0x03a3, false) if final_sigma(source, at, end, lang) => Some(&[0x03c2]),
        _ => None,
    }
}

fn flags(cp: u32) -> u8 {
    CASE_CONTEXT[CASE_CONTEXT.partition_point(|&(start, _)| start <= cp) - 1].1
}

fn preceding(source: &[u16], mut at: usize, predicate: impl Fn(u32) -> bool) -> bool {
    while at > 0 {
        let (cp, start) = before(source, at);
        if predicate(cp) {
            return true;
        }
        if flags(cp) & 3 != 2 {
            return false;
        }
        at = start;
    }
    false
}

fn following(
    source: &[u16],
    mut at: usize,
    predicate: impl Fn(u32) -> bool,
    more_above: bool,
) -> bool {
    while at < source.len() {
        let (cp, width) = code_point(source, at);
        if predicate(cp) {
            return true;
        }
        if flags(cp) & 3 != 2 && !more_above || flags(cp) & 3 == 0 {
            return false;
        }
        at += width;
    }
    false
}

fn final_sigma(source: &[u16], at: usize, end: usize, lang: &str) -> bool {
    let rule = WORD_LANGS
        .binary_search_by_key(&lang, |&(tag, _)| tag)
        .map_or(0, |i| WORD_LANGS[i].1);
    let mut words = WORD_RULES[rule].boundaries(source);
    let mut cursor = at;
    while cursor > 0 && !words.is_boundary(cursor) {
        let (cp, start) = before(source, cursor);
        if flags(cp) & 4 != 0 {
            let mut cursor = end;
            while cursor < source.len() && !words.is_boundary(cursor) {
                let (cp, width) = code_point(source, cursor);
                if flags(cp) & 4 != 0 {
                    return false;
                }
                cursor += width;
            }
            return true;
        }
        cursor = start;
    }
    false
}

fn code_point(source: &[u16], at: usize) -> (u32, usize) {
    let hi = source[at];
    if (0xd800..=0xdbff).contains(&hi)
        && let Some(&lo) = source
            .get(at + 1)
            .filter(|lo| (0xdc00..=0xdfff).contains(*lo))
    {
        (
            0x10000 + ((u32::from(hi) - 0xd800) << 10) + u32::from(lo) - 0xdc00,
            2,
        )
    } else {
        (u32::from(hi), 1)
    }
}

fn before(source: &[u16], at: usize) -> (u32, usize) {
    let prev = at - 1;
    if prev > 0
        && (0xdc00..=0xdfff).contains(&source[prev])
        && (0xd800..=0xdbff).contains(&source[prev - 1])
    {
        (code_point(source, prev - 1).0, prev - 1)
    } else {
        (u32::from(source[prev]), prev)
    }
}
