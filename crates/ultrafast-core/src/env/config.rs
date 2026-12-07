//! Config file loading. Spring Boot: `YamlPropertySourceLoader` (flattens YAML into dotted keys,
//! lists as `key[0]`) and `PropertiesPropertySourceLoader` (`java.util.Properties` syntax).

use yaml_rust2::{Yaml, YamlLoader};

use super::{EnvError, MapPropertySource};

/// Loads `content` as YAML or `.properties` based on the file extension of `file`.
pub(crate) fn load(name: &str, file: &str, content: &str) -> Result<MapPropertySource, EnvError> {
    let pairs = if file.ends_with(".properties") {
        parse_properties(content)
    } else {
        parse_yaml(content).map_err(|e| {
            EnvError::IllegalState(format!("Failed to load property source from '{file}': {e}"))
        })?
    };
    Ok(MapPropertySource::from_pairs(name, pairs))
}

/// Flattens a YAML document (or several `---` documents; later ones win) into
/// `(dotted.key, value)` pairs. Spring Boot: `YamlProcessor#getFlattenedMap`.
pub fn parse_yaml(content: &str) -> Result<Vec<(String, String)>, String> {
    let docs = YamlLoader::load_from_str(content).map_err(|e| e.to_string())?;
    let mut out: Vec<(String, String)> = Vec::new();
    for doc in &docs {
        flatten("", doc, &mut out);
    }
    Ok(out)
}

fn scalar(y: &Yaml) -> Option<String> {
    Some(match y {
        Yaml::Real(s) | Yaml::String(s) => s.clone(),
        Yaml::Integer(i) => i.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        Yaml::Null => String::new(),
        _ => return None,
    })
}

fn push(out: &mut Vec<(String, String)>, key: String, value: String) {
    match out.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => out.push((key, value)),
    }
}

fn flatten(prefix: &str, y: &Yaml, out: &mut Vec<(String, String)>) {
    match y {
        Yaml::Hash(h) => {
            if h.is_empty() && !prefix.is_empty() {
                push(out, prefix.to_string(), String::new());
            }
            for (k, v) in h {
                let Some(k) = scalar(k) else { continue };
                let key = if prefix.is_empty() {
                    k
                } else if k.starts_with('[') {
                    format!("{prefix}{k}")
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&key, v, out);
            }
        }
        Yaml::Array(a) => {
            if a.is_empty() {
                push(out, prefix.to_string(), String::new());
            }
            for (i, v) in a.iter().enumerate() {
                flatten(&format!("{prefix}[{i}]"), v, out);
            }
        }
        other => {
            if let Some(v) = scalar(other) {
                if !prefix.is_empty() {
                    push(out, prefix.to_string(), v);
                }
            }
        }
    }
}

/// Parses `java.util.Properties` text: `key=value`, `key: value`, `key value`, `#`/`!` comments,
/// backslash line continuation and escapes (`\t`, `\n`, `\uXXXX`, ...). Later keys win.
pub fn parse_properties(content: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut logical = String::new();
    let mut continuing = false;
    for raw in content.lines() {
        let line = if continuing {
            raw.trim_start()
        } else {
            let t = raw.trim_start();
            if t.is_empty() || t.starts_with('#') || t.starts_with('!') {
                continue;
            }
            t
        };
        let trailing = line.chars().rev().take_while(|c| *c == '\\').count();
        if trailing % 2 == 1 {
            logical.push_str(&line[..line.len() - 1]);
            continuing = true;
            continue;
        }
        logical.push_str(line);
        continuing = false;
        let (k, v) = split_entry(&logical);
        push(&mut out, unescape(&k), unescape(&v));
        logical.clear();
    }
    if !logical.is_empty() {
        let (k, v) = split_entry(&logical);
        push(&mut out, unescape(&k), unescape(&v));
    }
    out
}

fn split_entry(line: &str) -> (String, String) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut key = String::new();
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            key.push(c);
            key.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '=' || c == ':' || c.is_whitespace() {
            break;
        }
        key.push(c);
        i += 1;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i < chars.len() && (chars[i] == '=' || chars[i] == ':') {
        i += 1;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    (key, chars[i..].iter().collect())
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = (0..4).filter_map(|_| it.next()).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push_str("\\u");
                        out.push_str(&hex);
                    }
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}
