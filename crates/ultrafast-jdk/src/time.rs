//! ISO-calendar adapters for `LocalDate` and `Instant`.
use chrono::{Datelike, Local, Utc};
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub mod formatter;
#[cfg(feature = "jdk-zone-data")]
pub mod zones;

const DATE: &str = "java.time.LocalDate";
const INSTANT: &str = "java.time.Instant";
const TEMPORAL: &str = "java.time.temporal.Temporal";
const CHRONO_DATE: &str = "java.time.chrono.ChronoLocalDate";
const ACCESSOR: &str = "java.time.temporal.TemporalAccessor";
const ADJUSTER: &str = "java.time.temporal.TemporalAdjuster";
const DATE_ERROR: &str = "java.time.DateTimeException";
const INSTANT_EPOCH: &str = "java.time.Instant#EPOCH";
const SECONDS_PER_DAY: i64 = 86_400;
const NANOS_PER_SECOND: i64 = 1_000_000_000;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
struct Date {
    year: i32,
    month: u32,
    day: u32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Instant {
    seconds: i64,
    nanos: u32,
}

pub fn temporal_type(heap: &mut Heap) {
    heap.set_parents(TEMPORAL, &[ACCESSOR]);
}

pub fn local_date_type(heap: &mut Heap) {
    temporal_type(heap);
    heap.set_parents(CHRONO_DATE, &[TEMPORAL, ADJUSTER, "java.lang.Comparable"]);
    heap.set_parents(DATE, &[CHRONO_DATE, "java.io.Serializable"]);
}

pub fn instant_type(heap: &mut Heap) {
    temporal_type(heap);
    heap.set_parents(
        INSTANT,
        &[
            TEMPORAL,
            ADJUSTER,
            "java.lang.Comparable",
            "java.io.Serializable",
        ],
    );
}

pub fn error_type(heap: &mut Heap) {
    heap.set_parents(DATE_ERROR, &["java.lang.RuntimeException"]);
}

fn date_value(heap: &mut Heap, date: Date) -> JavaResult {
    let result = heap.object(DATE, &[]);
    // The date contains only numeric calendar fields.
    heap.set_native_leaf(result, date)?;
    Ok(result)
}

fn instant_value(heap: &mut Heap, seconds: i64, nanos: u32) -> JavaResult {
    if !(-31_557_014_167_219_200..=31_556_889_864_403_199).contains(&seconds) {
        error_type(heap);
        return Err(heap.throw(DATE_ERROR));
    }
    let epoch = seconds == 0 && nanos == 0;
    if epoch && let Ok(result) = heap.get_static(INSTANT_EPOCH) {
        return Ok(result);
    }
    let result = heap.object(INSTANT, &[]);
    // An instant stores only numeric seconds and nanoseconds.
    heap.set_native_leaf(result, Instant { seconds, nanos })?;
    if epoch {
        heap.set_static(INSTANT_EPOCH, result);
    }
    Ok(result)
}

fn month_length(year: i32, month: i32) -> i32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

// Use a March-based year and a 400-year cycle (146097 days) so February's
// variable length is at the *end* of the cycle. Euclidean division also works
// before year zero. The fixed offset sets day zero to 1970-01-01.
fn epoch_day(date: Date) -> i64 {
    let month = i64::from(date.month);
    let year = i64::from(date.year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let y = year.rem_euclid(400);
    let m = if month <= 2 { month + 9 } else { month - 3 };
    let d = (153 * m + 2) / 5 + i64::from(date.day) - 1;
    era * 146_097 + 365 * y + y / 4 - y / 100 + d - 719_468
}

fn date_from_epoch_day(day: i64) -> Date {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let day = d - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = y + era * 400 + i64::from(month <= 2);
    Date {
        year: year as i32,
        month: month as u32,
        day: day as u32,
    }
}

fn iso_date(date: Date) -> String {
    let Date { year, month, day } = date;
    if year < 0 {
        format!("-{:04}-{month:02}-{day:02}", year.unsigned_abs())
    } else if year >= 10_000 {
        format!("+{year}-{month:02}-{day:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02}")
    }
}

pub fn local_date_of(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Int(year), Value::Int(month), Value::Int(day)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if !(-999_999_999..=999_999_999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=month_length(year, month)).contains(&day)
    {
        error_type(heap);
        return Err(heap.throw(DATE_ERROR));
    }
    date_value(
        heap,
        Date {
            year,
            month: month as u32,
            day: day as u32,
        },
    )
}

pub fn local_date_now(heap: &mut Heap, _: &[Value]) -> JavaResult {
    let now = Local::now().date_naive();
    date_value(
        heap,
        Date {
            year: now.year(),
            month: now.month(),
            day: now.day(),
        },
    )
}

pub fn plus_days(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Long(delta)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if delta == 0 {
        return Ok(receiver);
    }
    let date = *heap.native_mut::<Date>(receiver)?;
    let result = epoch_day(date)
        .checked_add(delta)
        .ok_or_else(|| heap.throw("java.lang.ArithmeticException"))?;
    if !(-365_243_219_162..=365_241_780_471).contains(&result) {
        error_type(heap);
        return Err(heap.throw(DATE_ERROR));
    }
    date_value(heap, date_from_epoch_day(result))
}

pub fn is_after(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let date = *heap.native_mut::<Date>(receiver)?;
    // LocalDate is the only linked producer of ChronoLocalDate; general
    // chronologies require a virtual toEpochDay bridge before they can link.
    Ok(Value::Boolean(date > *heap.native_mut::<Date>(other)?))
}

pub fn date_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(other) != Some(DATE) {
        return Ok(Value::Boolean(false));
    }
    let date = *heap.native_mut::<Date>(receiver)?;
    Ok(Value::Boolean(date == *heap.native_mut::<Date>(other)?))
}

pub fn date_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Date { year, month, day } = *heap.native_mut::<Date>(receiver)?;
    Ok(Value::Int(
        (year & -2048) ^ ((year << 11) + ((month as i32) << 6) + day as i32),
    ))
}

pub fn date_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let text = iso_date(*heap.native_mut::<Date>(receiver)?);
    Ok(heap.string(text.encode_utf16().collect()))
}

pub fn instant_now(heap: &mut Heap, _: &[Value]) -> JavaResult {
    let now = Utc::now();
    instant_value(heap, now.timestamp(), now.timestamp_subsec_nanos())
}

pub fn instant_of_epoch_second(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [Value::Long(seconds), Value::Long(adjust)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let seconds = seconds
        .checked_add(adjust.div_euclid(NANOS_PER_SECOND))
        .ok_or_else(|| heap.throw("java.lang.ArithmeticException"))?;
    instant_value(heap, seconds, adjust.rem_euclid(NANOS_PER_SECOND) as u32)
}

pub fn epoch_second(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Long(heap.native_mut::<Instant>(receiver)?.seconds))
}

pub fn instant_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(other) != Some(INSTANT) {
        return Ok(Value::Boolean(false));
    }
    let instant = *heap.native_mut::<Instant>(receiver)?;
    Ok(Value::Boolean(
        instant == *heap.native_mut::<Instant>(other)?,
    ))
}

pub fn instant_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Instant { seconds, nanos } = *heap.native_mut::<Instant>(receiver)?;
    let hash = (seconds ^ ((seconds as u64 >> 32) as i64)) as i32;
    Ok(Value::Int(
        hash.wrapping_add(51_i32.wrapping_mul(nanos as i32)),
    ))
}

pub fn instant_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let Instant { seconds, nanos } = *heap.native_mut::<Instant>(receiver)?;
    let date = iso_date(date_from_epoch_day(seconds.div_euclid(SECONDS_PER_DAY)));
    let clock = seconds.rem_euclid(SECONDS_PER_DAY);
    let (h, m, s) = (clock / 3600, clock / 60 % 60, clock % 60);
    let fraction = if nanos == 0 {
        String::new()
    } else if nanos % 1_000_000 == 0 {
        format!(".{:03}", nanos / 1_000_000)
    } else if nanos % 1000 == 0 {
        format!(".{:06}", nanos / 1000)
    } else {
        format!(".{nanos:09}")
    };
    Ok(heap.string(
        format!("{date}T{h:02}:{m:02}:{s:02}{fraction}Z")
            .encode_utf16()
            .collect(),
    ))
}
