//! Heap adapters for attributed Spring Framework symbols.

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub mod aot;
pub mod core;
pub mod format;
pub mod http;
pub mod mvc_locale;
pub mod style;

/// Registers the Spring Core utility class's direct superclass.
pub fn string_utils(heap: &mut Heap) {
    heap.set_parents(
        "org.springframework.util.StringUtils",
        &["java.lang.Object"],
    );
}

/// `StringUtils.hasText(String)`: `null` is false; otherwise use Java `String.isBlank`.
pub fn has_text(heap: &mut Heap, arguments: &[Value]) -> JavaResult {
    match arguments {
        [Value::Null] => Ok(Value::Boolean(false)),
        [value] => match heap.string_units(*value) {
            Some(units) => Ok(Value::Boolean(units.iter().any(|&c| !java_whitespace(c)))),
            None => Err(heap.throw("java.lang.VerifyError")),
        },
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn java_whitespace(c: u16) -> bool {
    // All Java whitespace code points are in the BMP. In particular, NEL,
    // NBSP and the other non-breaking spaces are not Java whitespace.
    matches!(c, 0x09..=0x0d | 0x1c..=0x20 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200a | 0x2028..=0x2029 | 0x205f | 0x3000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_text_uses_java_whitespace_and_preserves_utf16() {
        let mut heap = Heap::default();
        for (units, expected) in [
            (&[][..], false),
            (&[0x9, 0x1c, 0x2029, 0x3000][..], false),
            (&[0x85][..], true),
            (&[0xa0][..], true),
            (&[0x2007][..], true),
            (&[0x202f][..], true),
            (&[0xd800][..], true),
            (&[0xd83d, 0xde00][..], true),
        ] {
            let string = heap.string(units.to_vec());
            assert_eq!(has_text(&mut heap, &[string]), Ok(Value::Boolean(expected)));
        }
        assert_eq!(
            has_text(&mut heap, &[Value::Null]),
            Ok(Value::Boolean(false))
        );
        let thrown = has_text(&mut heap, &[Value::Char(32)]).unwrap_err();
        assert_eq!(heap.class(thrown.0), Some("java.lang.VerifyError"));
    }
}
