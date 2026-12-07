//! Placeholder parsing (`${key:default}`).
//!
//! Spring: `org.springframework.util.PlaceholderParser`, `PropertyPlaceholderHelper` and
//! `PlaceholderResolutionException`. Same grammar: nested placeholders in keys and defaults,
//! an optional default separator (`:`), an optional escape character (`\`), recursive
//! resolution of resolved values with circular reference detection.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;

/// Spring: `org.springframework.util.PlaceholderResolutionException` (an
/// `IllegalArgumentException`). `Display` is Spring's message, e.g.
/// `Could not resolve placeholder 'x' in value "${x}"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderResolutionError {
    reason: String,
    placeholder: String,
    values: Vec<String>,
}

impl PlaceholderResolutionError {
    fn new(reason: String, placeholder: &str, value: Option<String>) -> Self {
        PlaceholderResolutionError {
            reason,
            placeholder: placeholder.to_string(),
            values: value.into_iter().collect(),
        }
    }

    fn with_value(mut self, value: &str) -> Self {
        self.values.push(value.to_string());
        self
    }

    /// Spring: `getPlaceholder`.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Spring: `getValues` (innermost value first).
    pub fn values(&self) -> &[String] {
        &self.values
    }

    /// The Spring exception class this error mirrors.
    pub const SPRING_NAME: &'static str = "IllegalArgumentException";
}

impl fmt::Display for PlaceholderResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)?;
        if !self.values.is_empty() {
            f.write_str(" in value ")?;
            for (i, v) in self.values.iter().enumerate() {
                if i > 0 {
                    f.write_str(" <-- ")?;
                }
                write!(f, "\"{v}\"")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for PlaceholderResolutionError {}

/// Spring: `org.springframework.util.PlaceholderParser`.
#[derive(Debug, Clone)]
pub struct PlaceholderParser {
    prefix: String,
    suffix: String,
    simple_prefix: String,
    separator: Option<String>,
    escape: Option<char>,
    ignore_unresolvable: bool,
}

#[derive(Debug, Clone)]
enum Part {
    Text(String),
    Simple {
        text: String,
        key: String,
        fallback: Option<String>,
    },
    Nested {
        text: String,
        key_parts: Vec<Part>,
        default_parts: Option<Vec<Part>>,
    },
}

impl Part {
    fn text(&self) -> &str {
        match self {
            Part::Text(t) => t,
            Part::Simple { text, .. } | Part::Nested { text, .. } => text,
        }
    }
}

type Res<T> = Result<T, PlaceholderResolutionError>;

struct Ctx<'a> {
    parser: &'a PlaceholderParser,
    resolver: &'a dyn Fn(&str) -> Option<String>,
    visited: RefCell<HashSet<String>>,
}

impl Ctx<'_> {
    fn unresolvable(&self, key: &str, text: &str) -> Res<String> {
        let p = self.parser;
        if p.ignore_unresolvable {
            return Ok(format!("{}{key}{}", p.prefix, p.suffix));
        }
        let original = (key != text).then(|| format!("{}{text}{}", p.prefix, p.suffix));
        Err(PlaceholderResolutionError::new(
            format!("Could not resolve placeholder '{key}'"),
            key,
            original,
        ))
    }

    fn resolve_recursively(&self, key: &str) -> Res<Option<String>> {
        let Some(resolved) = (self.resolver)(key) else {
            return Ok(None);
        };
        let Some(parts) = self.parser.parse(&resolved, false) else {
            return Ok(Some(resolved));
        };
        if !self.visited.borrow_mut().insert(key.to_string()) {
            return Err(PlaceholderResolutionError::new(
                format!("Circular placeholder reference '{key}'"),
                key,
                None,
            ));
        }
        let v = resolve_value(&resolved, &parts, self)?;
        self.visited.borrow_mut().remove(key);
        Ok(Some(v))
    }

    fn resolve_part(&self, part: &Part) -> Res<String> {
        match part {
            Part::Text(t) => Ok(t.clone()),
            Part::Simple {
                text,
                key,
                fallback,
            } => {
                if text != key {
                    if let Some(v) = self.resolve_recursively(text)? {
                        return Ok(v);
                    }
                }
                if let Some(v) = self.resolve_recursively(key)? {
                    return Ok(v);
                }
                match fallback {
                    Some(f) => Ok(f.clone()),
                    None => self.unresolvable(key, text),
                }
            }
            Part::Nested {
                text,
                key_parts,
                default_parts,
            } => {
                let key = self.resolve_all(key_parts)?;
                if let Some(v) = self.resolve_recursively(&key)? {
                    return Ok(v);
                }
                match default_parts {
                    Some(d) => self.resolve_all(d),
                    None => self.unresolvable(&key, text),
                }
            }
        }
    }

    fn resolve_all(&self, parts: &[Part]) -> Res<String> {
        let mut s = String::new();
        for p in parts {
            s.push_str(&self.resolve_part(p)?);
        }
        Ok(s)
    }
}

fn resolve_value(text: &str, parts: &[Part], cx: &Ctx<'_>) -> Res<String> {
    cx.resolve_all(parts).map_err(|e| e.with_value(text))
}

fn add_text(value: &str, start: usize, end: usize, parts: &mut Vec<Part>) {
    if start >= end {
        return;
    }
    let text = &value[start..end];
    if let Some(Part::Text(last)) = parts.last_mut() {
        last.push_str(text);
    } else {
        parts.push(Part::Text(text.to_string()));
    }
}

impl PlaceholderParser {
    /// Spring: `new PlaceholderParser(prefix, suffix, separator, escape, ignoreUnresolvable)`.
    pub fn new(
        prefix: &str,
        suffix: &str,
        separator: Option<&str>,
        escape: Option<char>,
        ignore_unresolvable: bool,
    ) -> Self {
        let simple = match suffix {
            "}" => Some("{"),
            "]" => Some("["),
            ")" => Some("("),
            _ => None,
        };
        let simple_prefix = match simple {
            Some(s) if prefix.ends_with(s) => s.to_string(),
            _ => prefix.to_string(),
        };
        PlaceholderParser {
            prefix: prefix.to_string(),
            suffix: suffix.to_string(),
            simple_prefix,
            separator: separator.map(str::to_string),
            escape,
            ignore_unresolvable,
        }
    }

    /// The parser Spring's `Environment` uses: `${`, `}`, `:` and `\`.
    pub fn standard(ignore_unresolvable: bool) -> Self {
        Self::new("${", "}", Some(":"), Some('\\'), ignore_unresolvable)
    }

    /// Spring: `replacePlaceholders(value, resolver)`.
    pub fn replace_placeholders(
        &self,
        value: &str,
        resolver: &dyn Fn(&str) -> Option<String>,
    ) -> Result<String, PlaceholderResolutionError> {
        let Some(parts) = self.parse(value, false) else {
            return Ok(value.to_string());
        };
        let cx = Ctx {
            parser: self,
            resolver,
            visited: RefCell::new(HashSet::new()),
        };
        resolve_value(value, &parts, &cx)
    }

    fn parse(&self, value: &str, in_placeholder: bool) -> Option<Vec<Part>> {
        let mut start = value.find(&self.prefix)?;
        let mut parts = Vec::with_capacity(4);
        let mut position = 0;
        loop {
            match self.next_valid_end(value, start) {
                None => {
                    add_text(value, position, start + self.prefix.len(), &mut parts);
                    position = start + self.prefix.len();
                }
                Some(_) if self.is_escaped(value, start) => {
                    let esc = self.escape.map_or(0, char::len_utf8);
                    add_text(value, position, start - esc, &mut parts);
                    add_text(value, start, start + self.prefix.len(), &mut parts);
                    position = start + self.prefix.len();
                }
                Some(end) => {
                    add_text(value, position, start, &mut parts);
                    let placeholder = &value[start + self.prefix.len()..end];
                    match self.parse(placeholder, true) {
                        None => parts.push(self.simple_part(placeholder)),
                        Some(p) => parts.extend(p),
                    }
                    position = end + self.suffix.len();
                }
            }
            match value[position..].find(&self.prefix) {
                Some(i) => start = position + i,
                None => break,
            }
        }
        add_text(value, position, value.len(), &mut parts);
        Some(if in_placeholder {
            vec![self.nested_part(value, parts)]
        } else {
            parts
        })
    }

    fn simple_part(&self, text: &str) -> Part {
        let (key, fallback) = self.parse_section(text);
        Part::Simple {
            text: text.to_string(),
            key,
            fallback,
        }
    }

    fn nested_part(&self, text: &str, parts: Vec<Part>) -> Part {
        if self.separator.is_none() {
            return Part::Nested {
                text: text.to_string(),
                key_parts: parts,
                default_parts: None,
            };
        }
        let mut key_parts = Vec::new();
        let mut iter = parts.into_iter();
        while let Some(part) = iter.next() {
            if !matches!(part, Part::Text(_)) {
                key_parts.push(part);
                continue;
            }
            let (key, fallback) = self.parse_section(part.text());
            key_parts.push(Part::Text(key));
            if let Some(f) = fallback {
                let mut default_parts = vec![Part::Text(f)];
                default_parts.extend(iter);
                return Part::Nested {
                    text: text.to_string(),
                    key_parts,
                    default_parts: Some(default_parts),
                };
            }
        }
        Part::Nested {
            text: text.to_string(),
            key_parts,
            default_parts: None,
        }
    }

    /// Splits `key:fallback` at the first unescaped separator.
    fn parse_section(&self, value: &str) -> (String, Option<String>) {
        let Some(sep) = self.separator.as_deref().filter(|s| value.contains(*s)) else {
            return (value.to_string(), None);
        };
        let mut position = 0;
        let mut buffer = String::new();
        while let Some(i) = value[position..].find(sep) {
            let index = position + i;
            if self.is_escaped(value, index) {
                let esc = self.escape.map_or(0, char::len_utf8);
                buffer.push_str(&value[position..index - esc]);
                buffer.push_str(&value[index..index + sep.len()]);
                position = index + sep.len();
            } else {
                buffer.push_str(&value[position..index]);
                return (buffer, Some(value[index + sep.len()..].to_string()));
            }
        }
        buffer.push_str(&value[position..]);
        (buffer, None)
    }

    fn next_valid_end(&self, value: &str, start: usize) -> Option<usize> {
        let bytes = value.as_bytes();
        let mut index = start + self.prefix.len();
        let mut nested = 0usize;
        while index < bytes.len() {
            if bytes[index..].starts_with(self.suffix.as_bytes()) {
                if nested > 0 {
                    nested -= 1;
                    index += self.suffix.len();
                } else {
                    return Some(index);
                }
            } else if bytes[index..].starts_with(self.simple_prefix.as_bytes()) {
                nested += 1;
                index += self.simple_prefix.len();
            } else {
                index += 1;
            }
        }
        None
    }

    fn is_escaped(&self, value: &str, index: usize) -> bool {
        match self.escape {
            Some(e) if index > 0 => value[..index].ends_with(e),
            _ => false,
        }
    }
}

/// Spring: `org.springframework.util.PropertyPlaceholderHelper`.
#[derive(Debug, Clone)]
pub struct PropertyPlaceholderHelper {
    parser: PlaceholderParser,
}

impl PropertyPlaceholderHelper {
    /// Spring: `new PropertyPlaceholderHelper(prefix, suffix)` (no separator, no escape, ignore
    /// unresolvable placeholders).
    pub fn new(prefix: &str, suffix: &str) -> Self {
        Self::with(prefix, suffix, None, None, true)
    }

    /// Spring: `new PropertyPlaceholderHelper(prefix, suffix, separator, escape, ignore)`.
    pub fn with(
        prefix: &str,
        suffix: &str,
        separator: Option<&str>,
        escape: Option<char>,
        ignore_unresolvable: bool,
    ) -> Self {
        PropertyPlaceholderHelper {
            parser: PlaceholderParser::new(prefix, suffix, separator, escape, ignore_unresolvable),
        }
    }

    /// Spring: `replacePlaceholders(String, Properties)`.
    pub fn replace_placeholders_map(
        &self,
        value: &str,
        props: &std::collections::HashMap<String, String>,
    ) -> Result<String, PlaceholderResolutionError> {
        self.parser
            .replace_placeholders(value, &|k| props.get(k).cloned())
    }

    /// Spring: `replacePlaceholders(String, PlaceholderResolver)`.
    pub fn replace_placeholders(
        &self,
        value: &str,
        resolver: &dyn Fn(&str) -> Option<String>,
    ) -> Result<String, PlaceholderResolutionError> {
        self.parser.replace_placeholders(value, resolver)
    }
}
