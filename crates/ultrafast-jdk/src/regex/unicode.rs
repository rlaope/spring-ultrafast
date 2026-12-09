//! Build-JDK character tables. The native executable does not load a JVM.
use super::syntax::{CASE_INSENSITIVE, UNICODE_CASE, UNICODE_CLASSES};
use std::{collections::HashMap, sync::OnceLock};

include!(concat!(env!("OUT_DIR"), "/regex_table.rs"));

pub(super) fn grapheme(cp: u32) -> u8 {
    GRAPHEME
        .get(GRAPHEME.partition_point(|&(_, hi, _)| hi < cp))
        .filter(|&&(lo, _, _)| lo <= cp)
        .map_or(0, |&(_, _, value)| value)
}

pub(super) fn combining(cp: u32) -> u8 {
    COMBINING
        .binary_search_by_key(&cp, |row| row.0)
        .map_or(0, |index| COMBINING[index].1)
}

pub(super) fn decomposition(cp: u32) -> Option<&'static [u32]> {
    DECOMPOSE
        .binary_search_by_key(&cp, |row| row.0)
        .ok()
        .map(|index| DECOMPOSE[index].1)
}

pub(super) fn composition(left: u32, right: u32) -> Option<u32> {
    let key = (u64::from(left) << 21) | u64::from(right);
    COMPOSE
        .binary_search_by_key(&key, |row| row.0)
        .ok()
        .map(|index| COMPOSE[index].1)
}

pub(super) fn dialect() -> super::syntax::Dialect {
    super::syntax::Dialect::from_jdk_feature(JDK_FEATURE)
        .with_build_data(LEGACY_CLASS_RANGE, LEGACY_CANONICAL_CLASS)
}

fn in_table(id: i32, cp: u32) -> bool {
    id >= 0
        && RANGES[id as usize]
            .get(RANGES[id as usize].partition_point(|&(_, last)| last < cp))
            .is_some_and(|&(first, _)| first <= cp)
}

fn property(name: &str, flags: i32) -> Option<i32> {
    let index = match (flags & UNICODE_CLASSES != 0, flags & CASE_INSENSITIVE != 0) {
        (true, true) => 4,
        (true, false) => 3,
        (false, true) if flags & UNICODE_CASE != 0 => 2,
        (false, true) => 1,
        (false, false) => 0,
    };
    let id = PROPERTIES[PROPERTIES.binary_search_by_key(&name, |row| row.0).ok()?].1[index];
    (id >= 0).then_some(id)
}

fn alias(table: &[(&str, i32)], name: &str) -> Option<i32> {
    let upper = name.to_ascii_uppercase();
    table
        .binary_search_by_key(&upper.as_str(), |row| row.0)
        .ok()
        .map(|index| table[index].1)
}

pub(super) fn property_id(name: &str, flags: i32) -> Option<i32> {
    if let Some((kind, value)) = name.split_once('=') {
        return match kind.to_ascii_lowercase().as_str() {
            "sc" | "script" => alias(SCRIPTS, value),
            "blk" | "block" => alias(BLOCKS, value),
            "gc" | "general_category" => property(value, flags & !UNICODE_CLASSES),
            _ => None,
        };
    }
    if let Some(name) = name.strip_prefix("In") {
        return alias(BLOCKS, name);
    }
    if let Some(name) = name.strip_prefix("Is") {
        return property(&format!("Is{}", name.to_ascii_uppercase()), flags)
            .or_else(|| property(name, flags & !UNICODE_CLASSES))
            .or_else(|| alias(SCRIPTS, name));
    }
    property(name, flags)
}

pub(super) fn non_bmp(id: i32) -> bool {
    id >= 0
        && RANGES[id as usize]
            .iter()
            .any(|&(low, high)| high > 0xffff || low <= 0xdfff && high >= 0xd800)
}

pub(super) fn contains(id: i32, cp: u32) -> bool {
    in_table(id, cp)
}

pub(super) fn builtin(kind: char, flags: i32, cp: u32) -> bool {
    let name = match kind {
        'd' => "@d",
        's' => "@s",
        'w' => "@w",
        _ => return false,
    };
    property(name, flags).is_some_and(|id| in_table(id, cp))
}

pub(super) fn legacy_base(cp: u32) -> bool {
    property("@legacy", 0).is_some_and(|id| in_table(id, cp))
}

pub(super) fn nonspacing_mark(cp: u32) -> bool {
    property("Mn", 0).is_some_and(|id| in_table(id, cp))
}

pub(super) fn character_name(name: &str) -> Option<u32> {
    static NAMES: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        include_str!(concat!(env!("OUT_DIR"), "/regex_names.tsv"))
            .lines()
            .map(|line| {
                let (name, cp) = line.split_once('\t').expect("exported Unicode name");
                (name, cp.parse().expect("exported Unicode code point"))
            })
            .collect()
    });
    names
        .get(name.trim().to_ascii_uppercase().as_str())
        .copied()
}

pub(super) fn fold(cp: u32) -> u32 {
    CASE_FOLD
        .binary_search_by_key(&cp, |row| row.0)
        .map_or(cp, |index| CASE_FOLD[index].1)
}

fn peers(table: &[(u32, &'static [u32])], cp: u32) -> &'static [u32] {
    table
        .binary_search_by_key(&cp, |row| row.0)
        .map_or(&[], |index| table[index].1)
}

pub(super) fn literal_peer(expected: u32, input: u32) -> bool {
    peers(SINGLE_PEERS, expected).binary_search(&input).is_ok()
}

pub(super) fn range_peers(input: u32) -> &'static [u32] {
    peers(RANGE_PEERS, input)
}
