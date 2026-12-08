//! Internationalization. Spring: `ResourceBundleMessageSource` (`spring.messages.basename =
//! messages/messages`), Hibernate Validator's `ValidationMessages` bundles,
//! `LocaleChangeInterceptor` (`?lang=xx`) and `SessionLocaleResolver` (default English), as
//! configured by the PetClinic's `WebConfiguration`.
//!
//! The bundles are the original `.properties` files, embedded at compile time.

use std::collections::HashMap;
use std::sync::OnceLock;

/// `(language, messages_xx.properties)`. `""` is the base bundle.
const MESSAGE_BUNDLES: &[(&str, &str)] = &[
    (
        "",
        include_str!("../resources/messages/messages.properties"),
    ),
    (
        "de",
        include_str!("../resources/messages/messages_de.properties"),
    ),
    (
        "en",
        include_str!("../resources/messages/messages_en.properties"),
    ),
    (
        "es",
        include_str!("../resources/messages/messages_es.properties"),
    ),
    (
        "fa",
        include_str!("../resources/messages/messages_fa.properties"),
    ),
    (
        "hi",
        include_str!("../resources/messages/messages_hi.properties"),
    ),
    (
        "ja",
        include_str!("../resources/messages/messages_ja.properties"),
    ),
    (
        "ko",
        include_str!("../resources/messages/messages_ko.properties"),
    ),
    (
        "pt",
        include_str!("../resources/messages/messages_pt.properties"),
    ),
    (
        "ru",
        include_str!("../resources/messages/messages_ru.properties"),
    ),
    (
        "tr",
        include_str!("../resources/messages/messages_tr.properties"),
    ),
];

/// Hibernate Validator's default constraint messages, `(language, file)`.
const VALIDATION_BUNDLES: &[(&str, &str)] = &[
    (
        "",
        include_str!("../resources/validation/ValidationMessages.properties"),
    ),
    (
        "de",
        include_str!("../resources/validation/ValidationMessages_de.properties"),
    ),
    (
        "en",
        include_str!("../resources/validation/ValidationMessages_en.properties"),
    ),
    (
        "es",
        include_str!("../resources/validation/ValidationMessages_es.properties"),
    ),
    (
        "fa",
        include_str!("../resources/validation/ValidationMessages_fa.properties"),
    ),
    (
        "ja",
        include_str!("../resources/validation/ValidationMessages_ja.properties"),
    ),
    (
        "ko",
        include_str!("../resources/validation/ValidationMessages_ko.properties"),
    ),
    (
        "pt",
        include_str!("../resources/validation/ValidationMessages_pt.properties"),
    ),
    (
        "ru",
        include_str!("../resources/validation/ValidationMessages_ru.properties"),
    ),
    (
        "tr",
        include_str!("../resources/validation/ValidationMessages_tr.properties"),
    ),
];

type Bundles = HashMap<&'static str, HashMap<String, String>>;

fn load(bundles: &'static [(&'static str, &'static str)]) -> Bundles {
    bundles
        .iter()
        .map(|(lang, text)| (*lang, parse_properties(text)))
        .collect()
}

fn messages() -> &'static Bundles {
    static M: OnceLock<Bundles> = OnceLock::new();
    M.get_or_init(|| load(MESSAGE_BUNDLES))
}

fn validation() -> &'static Bundles {
    static V: OnceLock<Bundles> = OnceLock::new();
    V.get_or_init(|| load(VALIDATION_BUNDLES))
}

/// The languages with a PetClinic bundle (what `?lang=` can switch to with an effect).
pub fn is_known_language(lang: &str) -> bool {
    messages().contains_key(lang)
}

/// `java.util.Properties#load`: `key = value` / `key: value` / `key value`, `#`/`!` comments,
/// line continuations with a trailing `\`, and `\uXXXX`, `\t`, `\n`, ... escapes.
pub fn parse_properties(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut logical = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if logical.is_empty() && (trimmed.is_empty() || trimmed.starts_with(['#', '!'])) {
            continue;
        }
        // A continued line contributes its text without leading whitespace.
        logical.push_str(trimmed);
        // A line continues when it ends with an odd number of backslashes.
        let trailing = logical.chars().rev().take_while(|c| *c == '\\').count();
        if trailing % 2 == 1 {
            logical.pop();
            continue;
        }
        let entry = std::mem::take(&mut logical);
        let (k, v) = split_entry(&entry);
        out.insert(unescape(&k), unescape(&v));
    }
    out
}

fn split_entry(entry: &str) -> (String, String) {
    let mut key = String::new();
    let mut chars = entry.chars().peekable();
    let mut escaped = false;
    while let Some(&c) = chars.peek() {
        if escaped {
            key.push('\\');
            key.push(c);
            escaped = false;
            chars.next();
            continue;
        }
        if c == '\\' {
            escaped = true;
            chars.next();
            continue;
        }
        if c == '=' || c == ':' || c.is_whitespace() {
            break;
        }
        key.push(c);
        chars.next();
    }
    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        chars.next();
    }
    if chars.peek().is_some_and(|c| *c == '=' || *c == ':') {
        chars.next();
    }
    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        chars.next();
    }
    (key, chars.collect())
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    let mut pending_high: Option<u16> = None;
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('u') => {
                let hex: String = it.by_ref().take(4).collect();
                let Ok(unit) = u16::from_str_radix(&hex, 16) else {
                    continue;
                };
                if (0xD800..0xDC00).contains(&unit) {
                    pending_high = Some(unit);
                } else if let Some(high) = pending_high.take() {
                    if let Some(ch) = char::decode_utf16([high, unit]).next().and_then(Result::ok) {
                        out.push(ch);
                    }
                } else if let Some(ch) = char::from_u32(unit as u32) {
                    out.push(ch);
                }
            }
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Spring: `MessageSource#getMessage(code, args, locale)` with the fallback chain
/// `messages_<lang>` -> `messages` (`fallbackToSystemLocale=false` in Spring Boot).
pub fn message(code: &str, lang: &str) -> Option<String> {
    let m = messages();
    m.get(lang)
        .and_then(|b| b.get(code))
        .or_else(|| m.get("").and_then(|b| b.get(code)))
        .cloned()
}

/// A message, or the code itself when missing (Thymeleaf prints `??code_lang??`, which never
/// happens for the codes the templates use).
pub fn message_or_code(code: &str, lang: &str) -> String {
    message(code, lang).unwrap_or_else(|| format!("??{code}_{lang}??"))
}

/// Every message for a language, base bundle overlaid with the language bundle (for templates).
pub fn all_messages(lang: &str) -> serde_json::Map<String, serde_json::Value> {
    let m = messages();
    let mut out = serde_json::Map::new();
    for bundle in [m.get(""), m.get(lang)].into_iter().flatten() {
        for (k, v) in bundle {
            out.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
    }
    out
}

/// Hibernate Validator: the interpolated default message of a constraint, e.g.
/// `("NotBlank", &[])` -> `must not be blank`, `("Size", &[("min", "0"), ("max", "30")])`.
pub fn constraint_message(constraint: &str, params: &[(&str, &str)], lang: &str) -> String {
    let key = format!("jakarta.validation.constraints.{constraint}.message");
    let v = validation();
    let template = v
        .get(lang)
        .and_then(|b| b.get(&key))
        .or_else(|| v.get("").and_then(|b| b.get(&key)))
        .cloned()
        .unwrap_or_else(|| key.clone());
    let mut out = template;
    for (k, val) in params {
        out = out.replace(&format!("{{{k}}}"), val);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_unicode_escapes_are_decoded() {
        let p = parse_properties("a=\\u00fcber\n# c\nb : x y\nc\\\n  d=1\n");
        assert_eq!(p["a"], "über");
        assert_eq!(p["b"], "x y");
        assert_eq!(p["cd"], "1");
    }

    #[test]
    fn messages_fall_back_to_the_base_bundle() {
        assert_eq!(message("welcome", "en").as_deref(), Some("Welcome"));
        assert_eq!(message("welcome", "de").as_deref(), Some("Willkommen"));
        assert_eq!(message("welcome", "xx").as_deref(), Some("Welcome"));
        assert_eq!(
            message("telephone.invalid", "en").as_deref(),
            Some("Telephone must be a 10-digit number")
        );
    }

    #[test]
    fn constraint_messages_are_interpolated() {
        assert_eq!(
            constraint_message("NotBlank", &[], "en"),
            "must not be blank"
        );
        assert_eq!(
            constraint_message("Size", &[("min", "0"), ("max", "30")], "en"),
            "size must be between 0 and 30"
        );
        assert_eq!(
            constraint_message("NotBlank", &[], "de"),
            "darf nicht leer sein"
        );
    }
}
