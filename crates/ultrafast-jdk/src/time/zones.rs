//! Zone IDs and instant-to-local conversion using the build JDK's IANA tzdb.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::{
    DATE_ERROR, Date, Instant, NANOS_PER_SECOND, SECONDS_PER_DAY, date_from_epoch_day, epoch_day,
    error_type, instant_value, iso_date, month_length, temporal_type,
};
use crate::string_units;

const ZONE_ID: &str = "java.time.ZoneId";
const REGION: &str = "java.time.ZoneRegion";
const OFFSET: &str = "java.time.ZoneOffset";
const ZONED: &str = "java.time.ZonedDateTime";
const CHRONO_ZONED: &str = "java.time.chrono.ChronoZonedDateTime";
const RULES_ERROR: &str = "java.time.zone.ZoneRulesException";
const MIN_DAY: i64 = -365_243_219_162;
const MAX_DAY: i64 = 365_241_780_471;

#[derive(Clone, Copy)]
enum OffsetRule {
    Fixed(i32),
    Region(usize),
}

struct Zone {
    id: Value,
    rule: OffsetRule,
}

#[derive(Clone, Copy)]
struct Zoned {
    instant: Instant,
    zone: Value,
    offset: i32,
}

struct ZoneRules {
    initial: i32,
    historical: &'static [(i64, i32)],
    recurring: &'static [Rule],
}

struct Rule {
    month: i32,
    day: i32,
    weekday: i32,
    second: i64,
    before: i32,
    after: i32,
    adjustment: i32,
}

// Exported from public OpenJDK ZoneRules APIs. The version is the IANA tzdb
// version reported by the build JDK; the native binary never calls a JVM.
include!(concat!(env!("OUT_DIR"), "/zone_table.rs"));

impl Rule {
    fn epoch_second(&self, year: i32) -> i64 {
        let day = if self.day < 0 {
            month_length(year, self.month) + 1 + self.day
        } else {
            self.day
        };
        let day = epoch_day(Date {
            year,
            month: self.month as u32,
            day: day as u32,
        });
        let day = if self.weekday == 0 {
            day
        } else {
            // Epoch day zero (1970-01-01) is Thursday. ISO Monday = 1.
            let current = ((day + 3).rem_euclid(7) + 1) as i32;
            let desired = self.weekday;
            if self.day < 0 {
                day - i64::from((current - desired).rem_euclid(7))
            } else {
                day + i64::from((desired - current).rem_euclid(7))
            }
        };
        day * SECONDS_PER_DAY + self.second - i64::from(self.adjustment)
    }
}

fn offset_for(rules: OffsetRule, epoch: i64) -> i32 {
    let rules = match rules {
        OffsetRule::Fixed(seconds) => return seconds,
        OffsetRule::Region(index) => &RULES[index],
    };
    if let (Some(&(last, offset)), Some(final_rule)) =
        (rules.historical.last(), rules.recurring.last())
        && epoch > last
    {
        let day = (epoch + i64::from(offset)).div_euclid(SECONDS_PER_DAY);
        let year = date_from_epoch_day(day.min(MAX_DAY)).year;
        for rule in rules.recurring {
            if epoch < rule.epoch_second(year) {
                return rule.before;
            }
        }
        return final_rule.after;
    }
    let i = rules.historical.partition_point(|&(at, _)| at <= epoch);
    if i == 0 {
        rules.initial
    } else {
        rules.historical[i - 1].1
    }
}

pub fn zone_type(heap: &mut Heap) {
    rules_error_type(heap);
    heap.set_parents(ZONE_ID, &["java.io.Serializable"]);
    heap.set_parents(REGION, &[ZONE_ID]);
    heap.set_parents(OFFSET, &[ZONE_ID, "java.lang.Comparable"]);
    for class in [REGION, OFFSET] {
        heap.register_virtual(class, "getId()", zone_id);
        heap.register_virtual(class, "toString()", zone_id);
        heap.register_virtual(class, "equals(java.lang.Object)", zone_equals);
        heap.register_virtual(class, "hashCode()", zone_hash);
    }
}

pub fn zoned_type(heap: &mut Heap) {
    zone_type(heap);
    temporal_type(heap);
    heap.set_parents(
        CHRONO_ZONED,
        &["java.time.temporal.Temporal", "java.lang.Comparable"],
    );
    heap.set_parents(
        ZONED,
        &[
            CHRONO_ZONED,
            "java.time.temporal.TemporalAdjuster",
            "java.io.Serializable",
        ],
    );
    heap.register_virtual(ZONED, "toInstant()", to_instant);
    heap.register_virtual(ZONED, "getZone()", get_zone);
    heap.register_virtual(ZONED, "toString()", zoned_text);
    heap.register_virtual(ZONED, "equals(java.lang.Object)", zoned_equals);
    heap.register_virtual(ZONED, "hashCode()", zoned_hash);
}

pub fn rules_error_type(heap: &mut Heap) {
    error_type(heap);
    heap.set_parents(RULES_ERROR, &[DATE_ERROR]);
}

fn offset_text(seconds: i32) -> String {
    if seconds == 0 {
        return "Z".to_owned();
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let seconds = seconds.abs();
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if second == 0 {
        format!("{sign}{hour:02}:{minute:02}")
    } else {
        format!("{sign}{hour:02}:{minute:02}:{second:02}")
    }
}

fn parse_offset(id: &[u8]) -> Option<i32> {
    fn number(digits: &[u8]) -> Option<i32> {
        digits.iter().try_fold(0, |n, &d| {
            d.is_ascii_digit().then(|| 10 * n + i32::from(d - b'0'))
        })
    }
    if id == b"Z" {
        return Some(0);
    }
    let (sign, rest) = id.split_first()?;
    let sign = match sign {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (h, m, s) = match rest {
        [h] => (number(&[*h])?, 0, 0),
        [a, b] => (number(&[*a, *b])?, 0, 0),
        [a, b, c, d] | [a, b, b':', c, d] => (number(&[*a, *b])?, number(&[*c, *d])?, 0),
        [a, b, c, d, e, f] | [a, b, b':', c, d, b':', e, f] => {
            (number(&[*a, *b])?, number(&[*c, *d])?, number(&[*e, *f])?)
        }
        _ => return None,
    };
    let seconds = h * 3600 + m * 60 + s;
    (seconds <= 18 * 3600 && m < 60 && s < 60).then_some(seconds * sign)
}

fn zone_value(heap: &mut Heap, class: &str, id: Value, rule: OffsetRule) -> JavaResult {
    let value = heap.object(class, &[]);
    heap.set_native_traced(value, Zone { id, rule }, |state, visit| visit(state.id))?;
    Ok(value)
}

fn fixed_offset(heap: &mut Heap, seconds: i32) -> JavaResult {
    let cached = seconds % 900 == 0;
    let key = format!("{OFFSET}#offset:{seconds}");
    if cached && let Ok(value) = heap.get_static(&key) {
        return Ok(value);
    }
    let id = if seconds == 0 {
        heap.intern(&[u16::from(b'Z')])
    } else {
        heap.string(offset_text(seconds).encode_utf16().collect())
    };
    let zone = zone_value(heap, OFFSET, id, OffsetRule::Fixed(seconds))?;
    if cached {
        heap.set_static(&key, zone);
    }
    Ok(zone)
}

pub fn zone_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [original] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let id =
        String::from_utf16(string_units(heap, original)?).map_err(|_| heap.throw(DATE_ERROR))?;
    if id.len() <= 1 || id.starts_with(['+', '-']) {
        let offset = parse_offset(id.as_bytes()).ok_or_else(|| heap.throw(DATE_ERROR))?;
        return fixed_offset(heap, offset);
    }
    for prefix in ["UTC", "GMT", "UT"] {
        if let Some(suffix) = id.strip_prefix(prefix) {
            if suffix.is_empty() {
                return zone_value(heap, REGION, original, OffsetRule::Fixed(0));
            }
            if suffix.starts_with(['+', '-']) {
                let offset =
                    parse_offset(suffix.as_bytes()).ok_or_else(|| heap.throw(DATE_ERROR))?;
                let text = if offset == 0 {
                    prefix.to_owned()
                } else {
                    format!("{prefix}{}", offset_text(offset))
                };
                let canonical = heap.string(text.encode_utf16().collect());
                return zone_value(heap, REGION, canonical, OffsetRule::Fixed(offset));
            }
            // A UTC/GMT spelling is longer than UT; never retry as UT.
            break;
        }
    }
    if !id.as_bytes()[0].is_ascii_alphabetic()
        || !id.as_bytes()[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"~/._+-".contains(byte))
    {
        return Err(heap.throw(DATE_ERROR));
    }
    let index = ZONES
        .binary_search_by_key(&id.as_str(), |(zone, _)| zone)
        .map_err(|_| heap.throw(RULES_ERROR))?;
    zone_value(heap, REGION, original, OffsetRule::Region(ZONES[index].1))
}

pub fn zone_id(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Zone>(receiver)?.id)
}

fn same_zone(heap: &mut Heap, a: Value, b: Value) -> JavaResult<bool> {
    if a == b {
        return Ok(true);
    }
    if !matches!(heap.class(b), Some(REGION | OFFSET)) {
        return Ok(false);
    }
    let a = zone_id(heap, a, &[])?;
    let b = zone_id(heap, b, &[])?;
    Ok(heap.string_units(a) == heap.string_units(b))
}

pub fn zone_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Ok(Value::Boolean(same_zone(heap, receiver, other)?))
}

fn zone_hash_code(heap: &mut Heap, receiver: Value) -> JavaResult<i32> {
    if heap.class(receiver) == Some(OFFSET) {
        let OffsetRule::Fixed(seconds) = heap.native_mut::<Zone>(receiver)?.rule else {
            unreachable!()
        };
        return Ok(seconds);
    }
    let id = zone_id(heap, receiver, &[])?;
    Ok(string_units(heap, id)?.iter().fold(0_i32, |hash, &u| {
        hash.wrapping_mul(31).wrapping_add(i32::from(u))
    }))
}

pub fn zone_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Int(zone_hash_code(heap, receiver)?))
}

pub fn at_zone(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [zone] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let instant = *heap.native_mut::<Instant>(receiver)?;
    let rule = heap.native_mut::<Zone>(zone)?.rule;
    let offset = offset_for(rule, instant.seconds);
    let day = (instant.seconds + i64::from(offset)).div_euclid(SECONDS_PER_DAY);
    if !(MIN_DAY..=MAX_DAY).contains(&day) {
        return Err(heap.throw(DATE_ERROR));
    }
    let value = heap.object(ZONED, &[]);
    heap.set_native_traced(
        value,
        Zoned {
            instant,
            zone,
            offset,
        },
        |state, visit| visit(state.zone),
    )?;
    Ok(value)
}

pub fn get_zone(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<Zoned>(receiver)?.zone)
}

pub fn to_instant(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Instant { seconds, nanos } = heap.native_mut::<Zoned>(receiver)?.instant;
    instant_value(heap, seconds, nanos)
}

pub fn zoned_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(other) != Some(ZONED) {
        return Ok(Value::Boolean(false));
    }
    let a = *heap.native_mut::<Zoned>(receiver)?;
    let b = *heap.native_mut::<Zoned>(other)?;
    Ok(Value::Boolean(
        a.instant == b.instant && a.offset == b.offset && same_zone(heap, a.zone, b.zone)?,
    ))
}

fn local_parts(time: Zoned) -> (Date, i64, u32) {
    let s = time.instant.seconds + i64::from(time.offset);
    (
        date_from_epoch_day(s.div_euclid(SECONDS_PER_DAY)),
        s.rem_euclid(SECONDS_PER_DAY),
        time.instant.nanos,
    )
}

pub fn zoned_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let time = *heap.native_mut::<Zoned>(receiver)?;
    let (Date { year, month, day }, seconds, nanos) = local_parts(time);
    let date_hash = (year & -2048) ^ ((year << 11) + ((month as i32) << 6) + day as i32);
    let nanos = seconds * NANOS_PER_SECOND + i64::from(nanos);
    let time_hash = (nanos ^ (nanos >> 32)) as i32;
    Ok(Value::Int(
        date_hash ^ time_hash ^ time.offset ^ zone_hash_code(heap, time.zone)?.rotate_left(3),
    ))
}

pub fn zoned_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    use std::fmt::Write as _;
    let time = *heap.native_mut::<Zoned>(receiver)?;
    let (date, seconds, nanos) = local_parts(time);
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let mut text = format!("{}T{h:02}:{m:02}", iso_date(date));
    if s != 0 || nanos != 0 {
        let _ = write!(text, ":{s:02}");
    }
    if nanos != 0 {
        if nanos % 1_000_000 == 0 {
            let _ = write!(text, ".{:03}", nanos / 1_000_000);
        } else if nanos % 1000 == 0 {
            let _ = write!(text, ".{:06}", nanos / 1000);
        } else {
            let _ = write!(text, ".{nanos:09}");
        }
    }
    text.push_str(&offset_text(time.offset));
    if heap.class(time.zone) != Some(OFFSET) {
        let id = zone_id(heap, time.zone, &[])?;
        // Every stored zone ID is an ASCII region or canonical offset ID.
        text.push('[');
        text.extend(string_units(heap, id)?.iter().map(|&u| char::from(u as u8)));
        text.push(']');
    }
    Ok(heap.string(text.encode_utf16().collect()))
}
