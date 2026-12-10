//! Guarded DateTimeFormatter pattern used by PetClinic's ISO calendar dates.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

use super::Date;
use crate::string_units;

const FORMATTER: &str = "java.time.format.DateTimeFormatter";

#[derive(Clone, Copy)]
enum Pattern {
    YearOfEraMonthDay,
}

pub fn formatter_type(heap: &mut Heap) {
    heap.set_parents(FORMATTER, &["java.lang.Object"]);
    heap.register_virtual(FORMATTER, "toString()", formatter_text);
}

pub fn of_pattern(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [pattern] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let units = string_units(heap, pattern)?;
    // The registry's compile-time guard proves this exact pattern before a
    // native application is emitted. Reject a direct ABI call that violates it.
    if !units.iter().copied().eq("yyyy-MM-dd".encode_utf16()) {
        return Err(heap.throw("java.lang.VerifyError"));
    }
    let formatter = heap.object(FORMATTER, &[]);
    // The pattern enum describes a fixed field layout, not a Java object.
    heap.set_native_leaf(formatter, Pattern::YearOfEraMonthDay)?;
    Ok(formatter)
}

pub fn format_local_date(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [formatter] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Date { year, month, day } = *heap.native_mut::<Date>(receiver)?;
    let text = match heap.native_mut::<Pattern>(formatter)? {
        Pattern::YearOfEraMonthDay => {
            let year = if year > 0 { year } else { 1 - year };
            // yyyy uses YearOfEra and the EXCEEDS_PAD sign rule, not YEAR.
            if year >= 10_000 {
                format!("+{year}-{month:02}-{day:02}")
            } else {
                format!("{year:04}-{month:02}-{day:02}")
            }
        }
    };
    Ok(heap.string(text.encode_utf16().collect()))
}

pub fn formatter_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let description = match heap.native_mut::<Pattern>(receiver)? {
        Pattern::YearOfEraMonthDay => {
            "Value(YearOfEra,4,19,EXCEEDS_PAD)'-'Value(MonthOfYear,2)'-'Value(DayOfMonth,2)"
        }
    };
    Ok(heap.string(description.encode_utf16().collect()))
}
