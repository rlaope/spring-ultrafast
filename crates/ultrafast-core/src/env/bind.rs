//! Typed binding of properties into serde types. Spring Boot:
//! `org.springframework.boot.context.properties.bind.Binder` (`@ConfigurationProperties`).
//!
//! Relaxed names: `max-size`, `max_size`, `maxSize` and `MAX_SIZE` all bind to a field
//! `max_size`. Sequences bind from `list[0]`, `list[1]` keys or from a comma-separated value.

use std::fmt;

use serde::de::{
    self, DeserializeSeed, Deserializer, IntoDeserializer, MapAccess, SeqAccess, Visitor,
};

/// Spring Boot: `BindException` (`Failed to bind properties under 'prefix' to Type`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindError {
    /// Property prefix being bound.
    pub prefix: String,
    /// Target type name.
    pub target: &'static str,
    /// Cause.
    pub reason: String,
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "BindException: Failed to bind properties under '{}' to {}: {}",
            self.prefix, self.target, self.reason
        )
    }
}

impl std::error::Error for BindError {}

/// Internal serde error.
#[derive(Debug)]
pub struct DeError(String);

impl fmt::Display for DeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DeError {}

impl de::Error for DeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        DeError(msg.to_string())
    }
}

/// A tree of property values keyed by name segments (`a.b[0].c`), deserializable with serde.
#[derive(Debug, Clone, Default)]
pub struct PropertyTree {
    value: Option<String>,
    children: Vec<(String, PropertyTree)>,
}

fn split_key(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in key.split('.') {
        let mut rest = part;
        if let Some(i) = rest.find('[') {
            if i > 0 {
                out.push(rest[..i].to_string());
            }
            rest = &rest[i..];
            while let Some(stripped) = rest.strip_prefix('[') {
                match stripped.find(']') {
                    Some(j) => {
                        out.push(stripped[..j].to_string());
                        rest = &stripped[j + 1..];
                    }
                    None => {
                        out.push(stripped.to_string());
                        rest = "";
                    }
                }
            }
        } else if !part.is_empty() {
            out.push(part.to_string());
        }
    }
    out
}

impl PropertyTree {
    /// Adds `value` at the dotted/indexed `key` (first insertion wins).
    pub fn insert(&mut self, key: &str, value: String) {
        let mut node = self;
        for seg in split_key(key) {
            let i = match node.children.iter().position(|(k, _)| *k == seg) {
                Some(i) => i,
                None => {
                    node.children.push((seg, PropertyTree::default()));
                    node.children.len() - 1
                }
            };
            node = &mut node.children[i].1;
        }
        if node.value.is_none() {
            node.value = Some(value);
        }
    }

    fn is_indexed(&self) -> bool {
        !self.children.is_empty()
            && self
                .children
                .iter()
                .all(|(k, _)| k.chars().all(|c| c.is_ascii_digit()))
    }

    fn parse<T: std::str::FromStr>(&self, what: &str) -> Result<T, DeError>
    where
        T::Err: fmt::Display,
    {
        let v = self
            .value
            .as_deref()
            .ok_or_else(|| DeError(format!("expected {what}, found a nested object")))?;
        v.trim()
            .parse::<T>()
            .map_err(|e| DeError(format!("cannot convert '{v}' to {what}: {e}")))
    }
}

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '-' && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

macro_rules! de_num {
    ($($m:ident $t:ty => $v:ident),*) => {$(
        fn $m<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
            visitor.$v(self.parse::<$t>(stringify!($t))?)
        }
    )*};
}

impl<'de> Deserializer<'de> for PropertyTree {
    type Error = DeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        if self.children.is_empty() {
            return visitor.visit_string(self.value.unwrap_or_default());
        }
        if self.is_indexed() {
            return self.deserialize_seq(visitor);
        }
        visitor.visit_map(TreeMap {
            entries: self.children.into_iter(),
            value: None,
            fields: None,
        })
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let v = self.parse::<String>("bool")?;
        match v.trim().to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => visitor.visit_bool(true),
            "false" | "off" | "no" | "0" => visitor.visit_bool(false),
            _ => Err(DeError(format!("cannot convert '{v}' to bool"))),
        }
    }

    de_num!(
        deserialize_i8 i8 => visit_i8, deserialize_i16 i16 => visit_i16,
        deserialize_i32 i32 => visit_i32, deserialize_i64 i64 => visit_i64,
        deserialize_u8 u8 => visit_u8, deserialize_u16 u16 => visit_u16,
        deserialize_u32 u32 => visit_u32, deserialize_u64 u64 => visit_u64,
        deserialize_f32 f32 => visit_f32, deserialize_f64 f64 => visit_f64,
        deserialize_char char => visit_char
    );

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_string(self.parse::<String>("string")?)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_byte_buf(self.parse::<String>("bytes")?.into_bytes())
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_some(self)
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        if self.is_indexed() {
            let mut items = self.children;
            items.sort_by_key(|(k, _)| k.parse::<usize>().unwrap_or(usize::MAX));
            return visitor.visit_seq(TreeSeq {
                items: items
                    .into_iter()
                    .map(|(_, v)| v)
                    .collect::<Vec<_>>()
                    .into_iter(),
            });
        }
        let raw = self.value.unwrap_or_default();
        let items: Vec<PropertyTree> = if raw.trim().is_empty() {
            Vec::new()
        } else {
            raw.split(',')
                .map(|s| PropertyTree {
                    value: Some(s.trim().to_string()),
                    children: Vec::new(),
                })
                .collect()
        };
        visitor.visit_seq(TreeSeq {
            items: items.into_iter(),
        })
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_map(TreeMap {
            entries: self.children.into_iter(),
            value: None,
            fields: None,
        })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        visitor.visit_map(TreeMap {
            entries: self.children.into_iter(),
            value: None,
            fields: Some(fields),
        })
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let raw = self.parse::<String>("enum")?;
        let n = normalize(&raw);
        let chosen = variants
            .iter()
            .find(|v| normalize(v) == n)
            .map(|v| v.to_string())
            .unwrap_or(raw);
        let d: de::value::StringDeserializer<DeError> = chosen.into_deserializer();
        visitor.visit_enum(d)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_unit()
    }
}

struct TreeSeq {
    items: std::vec::IntoIter<PropertyTree>,
}

impl<'de> SeqAccess<'de> for TreeSeq {
    type Error = DeError;
    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, DeError> {
        match self.items.next() {
            Some(t) => seed.deserialize(t).map(Some),
            None => Ok(None),
        }
    }
}

struct TreeMap {
    entries: std::vec::IntoIter<(String, PropertyTree)>,
    value: Option<PropertyTree>,
    fields: Option<&'static [&'static str]>,
}

impl<'de> MapAccess<'de> for TreeMap {
    type Error = DeError;
    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, DeError> {
        let Some((k, v)) = self.entries.next() else {
            return Ok(None);
        };
        self.value = Some(v);
        let key = match self.fields {
            Some(fields) => {
                let n = normalize(&k);
                fields
                    .iter()
                    .find(|f| normalize(f) == n)
                    .map(|f| f.to_string())
                    .unwrap_or(k)
            }
            None => k,
        };
        let d: de::value::StringDeserializer<DeError> = key.into_deserializer();
        seed.deserialize(d).map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, DeError> {
        let v = self
            .value
            .take()
            .ok_or_else(|| DeError("value requested before key".into()))?;
        seed.deserialize(v)
    }
}
