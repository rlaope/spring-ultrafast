//! Locale values and heap-local default locale selection.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

#[cfg(feature = "jdk-full-case")]
use crate::full_case::{CONCAT_LOCALE_HASH, LEGACY_ISO, LOCALE_DEFAULTS};
#[cfg(feature = "jdk-full-case")]
use crate::string_units;

const LOCALE: &str = "java.util.Locale";
const ENGLISH: &str = "java.util.Locale#ENGLISH";
#[cfg(feature = "jdk-full-case")]
const ROOT: &str = "java.util.Locale#ROOT";
#[cfg(feature = "jdk-full-case")]
const DEFAULTS: [&str; 3] = [
    "java.util.Locale:<default>",
    "java.util.Locale:<display>",
    "java.util.Locale:<format>",
];

#[derive(PartialEq, Eq, Clone)]
struct Locale {
    lang: Vec<u16>,
    script: Vec<u16>,
    region: Vec<u16>,
    variant: Vec<u16>,
    extension: Vec<u16>,
}

impl Locale {
    fn from_units([lang, script, region, variant, extension]: [&[u16]; 5]) -> Self {
        Self {
            lang: lang.to_vec(),
            script: script.to_vec(),
            region: region.to_vec(),
            variant: variant.to_vec(),
            extension: extension.to_vec(),
        }
    }
}

pub fn locale_type(heap: &mut Heap) {
    heap.set_parents(
        LOCALE,
        &[
            "java.lang.Object",
            "java.lang.Cloneable",
            "java.io.Serializable",
        ],
    );
}

pub fn english(heap: &mut Heap) -> JavaResult {
    constant(heap, ENGLISH, &[101, 110])
}

#[cfg(feature = "jdk-full-case")]
pub fn root(heap: &mut Heap) -> JavaResult {
    constant(heap, ROOT, &[])
}

fn constant(heap: &mut Heap, slot: &str, language: &[u16]) -> JavaResult {
    if let Ok(value) = heap.get_static(slot) {
        return Ok(value);
    }
    let value = heap.object(LOCALE, &[]);
    // The locale owns copies of its UTF-16 components.
    heap.set_native_leaf(value, Locale::from_units([language, &[], &[], &[], &[]]))?;
    heap.set_static(slot, value);
    Ok(value)
}

#[cfg(feature = "jdk-full-case")]
pub fn initialize(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let (language, country) = match *args {
        [language] => (language, None),
        [language, country] => (language, Some(country)),
        _ => return Err(heap.throw("java.lang.VerifyError")),
    };
    let mut lang: Vec<u16> = string_units(heap, language)?
        .iter()
        .copied()
        .map(lower_ascii)
        .collect();
    let region: Vec<u16> = match country {
        None => Vec::new(),
        Some(country) => string_units(heap, country)?
            .iter()
            .copied()
            .map(upper_ascii)
            .collect(),
    };
    let code = String::from_utf16_lossy(&lang);
    let replacement = match (code.as_str(), LEGACY_ISO) {
        ("he", true) => Some("iw"),
        ("id", true) => Some("in"),
        ("yi", true) => Some("ji"),
        ("iw", false) => Some("he"),
        ("in", false) => Some("id"),
        ("ji", false) => Some("yi"),
        _ => None,
    };
    if let Some(replacement) = replacement {
        lang = replacement.encode_utf16().collect();
    }
    // The locale owns copies of its UTF-16 components.
    heap.set_native_leaf(
        receiver,
        Locale::from_units([&lang, &[], &region, &[], &[]]),
    )?;
    Ok(Value::Void)
}

#[cfg(feature = "jdk-full-case")]
pub fn get_default(heap: &mut Heap, _: &[Value]) -> JavaResult {
    default_for(heap, 0)
}

#[cfg(feature = "jdk-formatter-data")]
pub(crate) fn formatting_default(heap: &mut Heap) -> JavaResult {
    default_for(heap, 2)
}

#[cfg(feature = "jdk-formatter-data")]
pub(crate) fn formatting_locale(heap: &mut Heap, value: Value) -> JavaResult<[String; 5]> {
    let locale = heap.native_mut::<Locale>(value)?;
    Ok([
        &locale.lang,
        &locale.script,
        &locale.region,
        &locale.variant,
        &locale.extension,
    ]
    .map(|part| String::from_utf16_lossy(part)))
}

#[cfg(feature = "jdk-full-case")]
fn default_for(heap: &mut Heap, category: usize) -> JavaResult {
    let slot = DEFAULTS[category];
    if let Ok(value) = heap.get_static(slot) {
        return Ok(value);
    }
    let locale = LOCALE_DEFAULTS[category];
    let value = match locale {
        [[], [], [], [], []] => root(heap)?,
        [[101, 110], [], [], [], []] => english(heap)?,
        _ => {
            let other = (0..category).find(|&other| LOCALE_DEFAULTS[other] == locale);
            if let Some(other) = other {
                default_for(heap, other)?
            } else {
                let value = heap.object(LOCALE, &[]);
                // The locale owns copies of its UTF-16 components.
                heap.set_native_leaf(value, Locale::from_units(locale))?;
                value
            }
        }
    };
    heap.set_static(slot, value);
    Ok(value)
}

#[cfg(feature = "jdk-full-case")]
pub fn set_default(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [locale] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if locale == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.NullPointerException",
            "Can't set default locale to NULL",
        ));
    }
    heap.native_mut::<Locale>(locale)?;
    for slot in DEFAULTS {
        heap.set_static(slot, locale);
    }
    Ok(Value::Void)
}

#[cfg(feature = "jdk-full-case")]
pub(crate) fn language(heap: &mut Heap, value: Value) -> JavaResult<String> {
    Ok(String::from_utf16_lossy(
        &heap.native_mut::<Locale>(value)?.lang,
    ))
}

pub fn equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(other) != Some(LOCALE) {
        return Ok(Value::Boolean(false));
    }
    let locale = heap.native_mut::<Locale>(receiver)?.clone();
    Ok(Value::Boolean(locale == *heap.native_mut::<Locale>(other)?))
}

fn lower_ascii(c: u16) -> u16 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

#[cfg(feature = "jdk-full-case")]
fn upper_ascii(c: u16) -> u16 {
    if (97..=122).contains(&c) { c - 32 } else { c }
}

fn hash_units(units: impl IntoIterator<Item = u16>) -> i32 {
    units
        .into_iter()
        .fold(0_i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

pub fn hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let locale = heap.native_mut::<Locale>(receiver)?;
    #[cfg(not(feature = "jdk-full-case"))]
    const CONCAT_LOCALE_HASH: bool = true;
    let base = if CONCAT_LOCALE_HASH {
        hash_units(
            locale
                .lang
                .iter()
                .chain(&locale.script)
                .chain(&locale.region)
                .copied()
                .map(lower_ascii)
                .chain(locale.variant.iter().copied()),
        )
    } else {
        [
            &locale.lang,
            &locale.script,
            &locale.region,
            &locale.variant,
        ]
        .into_iter()
        .fold(0_i32, |hash, part| {
            hash.wrapping_mul(31)
                .wrapping_add(hash_units(part.iter().copied()))
        })
    };
    Ok(Value::Int(
        base ^ hash_units(locale.extension.iter().copied()),
    ))
}

pub fn text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let locale = heap.native_mut::<Locale>(receiver)?;
    let mut units = locale.lang.clone();
    let has_base = !locale.lang.is_empty() || !locale.region.is_empty();
    if !locale.region.is_empty()
        || (!locale.lang.is_empty()
            && (!locale.variant.is_empty()
                || !locale.script.is_empty()
                || !locale.extension.is_empty()))
    {
        units.push(95);
        units.extend_from_slice(&locale.region);
    }
    if has_base && !locale.variant.is_empty() {
        units.push(95);
        units.extend_from_slice(&locale.variant);
    }
    if has_base && !locale.script.is_empty() {
        units.extend([95, 35]);
        units.extend_from_slice(&locale.script);
    }
    if has_base && !locale.extension.is_empty() {
        units.push(95);
        if locale.script.is_empty() {
            units.push(35);
        }
        units.extend_from_slice(&locale.extension);
    }
    Ok(heap.string(units))
}
