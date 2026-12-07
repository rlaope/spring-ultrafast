//! Entity tags. Spring: `org.springframework.http.ETag` (RFC 9110 parsing and comparison).

/// One entity tag. Spring: `ETag` (record of `tag` and `weak`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ETag {
    tag: String,
    weak: bool,
    wildcard: bool,
}

impl ETag {
    /// The `*` tag.
    pub fn wildcard() -> ETag {
        ETag {
            tag: "*".to_string(),
            weak: false,
            wildcard: true,
        }
    }

    /// Spring: `ETag#tag` (unquoted).
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Spring: `ETag#weak`.
    pub fn is_weak(&self) -> bool {
        self.weak
    }

    /// Spring: `isWildcard`.
    pub fn is_wildcard(&self) -> bool {
        self.wildcard
    }

    /// Spring: `compare(other, strong)`: strong comparison fails for weak tags.
    pub fn compare(&self, other: &ETag, strong: bool) -> bool {
        if self.tag.is_empty() || other.tag.is_empty() {
            return false;
        }
        if strong && (self.weak || other.weak) {
            return false;
        }
        self.tag == other.tag
    }

    /// Spring: `formattedTag`.
    pub fn formatted_tag(&self) -> String {
        if self.wildcard {
            return "*".to_string();
        }
        format!("{}\"{}\"", if self.weak { "W/" } else { "" }, self.tag)
    }

    /// Spring: `ETag.create(rawValue)`.
    pub fn create(raw: &str) -> ETag {
        let mut raw = raw;
        let weak = raw.starts_with("W/");
        if weak {
            raw = &raw[2..];
        }
        if raw.len() > 2 && raw.starts_with('"') && raw.ends_with('"') {
            raw = &raw[1..raw.len() - 1];
        }
        ETag {
            tag: raw.to_string(),
            weak,
            wildcard: false,
        }
    }

    /// Spring: `ETag.parse(source)` (a comma-separated header value; malformed parts skipped).
    pub fn parse(source: &str) -> Vec<ETag> {
        #[derive(PartialEq)]
        enum State {
            Before,
            In,
            After,
        }
        let chars: Vec<char> = source.chars().collect();
        let mut out = Vec::new();
        let mut state = State::Before;
        let mut start = 0usize;
        let mut weak = false;
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if state == State::In {
                if c == '"' {
                    let tag: String = chars[start..i].iter().collect();
                    if !tag.trim().is_empty() {
                        out.push(ETag {
                            tag,
                            weak,
                            wildcard: false,
                        });
                    }
                    state = State::After;
                    weak = false;
                }
                i += 1;
                continue;
            }
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == ',' {
                state = State::Before;
                i += 1;
                continue;
            }
            if state == State::Before {
                if c == '*' {
                    out.push(ETag::wildcard());
                    state = State::After;
                    i += 1;
                    continue;
                }
                if c == '"' {
                    state = State::In;
                    start = i + 1;
                    i += 1;
                    continue;
                }
                if c == 'W' && chars.len() > i + 2 && chars[i + 1] == '/' && chars[i + 2] == '"' {
                    state = State::In;
                    i += 2;
                    start = i + 1;
                    weak = true;
                    i += 1;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    /// Spring: `ETag.quoteETagIfNecessary`.
    pub fn quote_etag_if_necessary(tag: &str) -> String {
        if tag.starts_with("W/\"") {
            if tag.len() > 3 && tag.ends_with('"') {
                return tag.to_string();
            }
        } else if tag.starts_with('"') && tag.len() > 1 && tag.ends_with('"') {
            return tag.to_string();
        }
        format!("\"{tag}\"")
    }
}
