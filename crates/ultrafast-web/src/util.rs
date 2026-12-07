//! Small shared helpers. Spring: `org.springframework.util.MultiValueMap` /
//! `LinkedMultiValueMap`, `StringUtils#uriDecode`.

/// An insertion-ordered multi-value map. Spring: `org.springframework.util.LinkedMultiValueMap`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MultiValueMap {
    entries: Vec<(String, Vec<String>)>,
}

impl MultiValueMap {
    /// An empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `MultiValueMap#add`.
    pub fn add(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(value),
            None => self.entries.push((key, vec![value])),
        }
    }

    /// Spring: `MultiValueMap#addAll(MultiValueMap)`.
    pub fn add_all(&mut self, other: &MultiValueMap) {
        for (k, vs) in &other.entries {
            for v in vs {
                self.add(k.clone(), v.clone());
            }
        }
    }

    /// Spring: `MultiValueMap#set` (replaces all values).
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        self.entries.retain(|(k, _)| *k != key);
        self.entries.push((key, vec![value.into()]));
    }

    /// Spring: `MultiValueMap#getFirst`.
    pub fn get_first(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(|v| v.first()).map(String::as_str)
    }

    /// Spring: `Map#get`.
    pub fn get(&self, key: &str) -> Option<&Vec<String>> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Spring: `Map#containsKey`.
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Spring: `Map#remove`.
    pub fn remove(&mut self, key: &str) -> Option<Vec<String>> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(i).1)
    }

    /// Number of keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when there are no keys.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Keys and values in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Vec<String>)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
}

/// Spring: `StringUtils#uriDecode` (UTF-8). A bad escape is an error (Spring's
/// `IllegalArgumentException`); invalid UTF-8 after decoding becomes U+FFFD, as Java's
/// `new String(bytes, UTF_8)` does.
pub fn uri_decode(source: &str) -> Result<String, String> {
    if !source.contains('%') {
        return Ok(source.to_string());
    }
    let bytes = source.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("Incomplete trailing escape (%) pattern".to_string());
            }
            let hex = |b: u8| (b as char).to_digit(16);
            match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(h), Some(l)) => out.push((h * 16 + l) as u8),
                _ => {
                    return Err(format!(
                        "Invalid encoded sequence \"{}\"",
                        String::from_utf8_lossy(&bytes[i..])
                    ));
                }
            }
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Parses a raw query string (`a=1&b=x+y&c`) into decoded parameters, like the Servlet API's
/// `getParameterMap` (`+` is a space, `%xx` is decoded, a name without `=` has an empty value).
pub fn parse_query_string(query: &str) -> MultiValueMap {
    let mut out = MultiValueMap::new();
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        out.add(k.into_owned(), v.into_owned());
    }
    out
}

/// Parses a `Cookie` request header (`a=1; b=2`) into name/value pairs (RFC 6265, values
/// unquoted). Malformed pairs are skipped.
pub fn parse_cookie_header(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            let k = k.trim();
            if k.is_empty() {
                return None;
            }
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .unwrap_or(v);
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}
