//! Structured URL paths. Spring: `org.springframework.http.server.PathContainer` and
//! `DefaultPathContainer`.

use crate::util::{MultiValueMap, uri_decode};

/// Spring: `PathContainer.Options` (separator and whether segments are decoded and parsed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathOptions {
    separator: char,
    decode_and_parse_segments: bool,
}

impl PathOptions {
    /// Spring: `Options.HTTP_PATH` (`/`, decode `%xx` and parse `;` matrix parameters).
    pub const HTTP_PATH: PathOptions = PathOptions {
        separator: '/',
        decode_and_parse_segments: true,
    };
    /// Spring: `Options.MESSAGE_ROUTE` (`.`, no decoding).
    pub const MESSAGE_ROUTE: PathOptions = PathOptions {
        separator: '.',
        decode_and_parse_segments: false,
    };

    /// Spring: `Options.create(separator, decodeAndParseSegments)`.
    pub fn create(separator: char, decode_and_parse_segments: bool) -> Self {
        PathOptions {
            separator,
            decode_and_parse_segments,
        }
    }

    /// The separator character.
    pub fn separator(&self) -> char {
        self.separator
    }

    /// Whether `%xx` is decoded and `;` parameters are parsed.
    pub fn should_decode_and_parse_segments(&self) -> bool {
        self.decode_and_parse_segments
    }
}

/// One element of a [`PathContainer`]. Spring: `PathContainer.Element` (`Separator` or
/// `PathSegment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathElement {
    /// Spring: `PathContainer.Separator`.
    Separator(char),
    /// Spring: `PathContainer.PathSegment`.
    Segment {
        /// The raw segment (`value()`).
        value: String,
        /// The decoded value without parameters (`valueToMatch()`).
        value_to_match: String,
        /// Matrix parameters (`;a=b`).
        parameters: MultiValueMap,
    },
}

impl PathElement {
    /// Spring: `Element#value`.
    pub fn value(&self) -> String {
        match self {
            PathElement::Separator(c) => c.to_string(),
            PathElement::Segment { value, .. } => value.clone(),
        }
    }

    /// `true` for a separator.
    pub fn is_separator(&self) -> bool {
        matches!(self, PathElement::Separator(_))
    }
}

/// A parsed path. Spring: `org.springframework.http.server.PathContainer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathContainer {
    path: String,
    elements: Vec<PathElement>,
}

impl PathContainer {
    /// Spring: `PathContainer.parsePath(path)` with HTTP options.
    pub fn parse_path(path: &str) -> PathContainer {
        Self::parse_path_with(path, PathOptions::HTTP_PATH)
    }

    /// Spring: `PathContainer.parsePath(path, options)`.
    pub fn parse_path_with(path: &str, options: PathOptions) -> PathContainer {
        if path.is_empty() {
            return PathContainer::empty();
        }
        let sep = options.separator;
        let encoded = match sep {
            '/' => "%2F",
            '.' => "%2E",
            _ => "",
        };
        let mut elements = Vec::new();
        let mut rest = path;
        if let Some(r) = rest.strip_prefix(sep) {
            elements.push(PathElement::Separator(sep));
            rest = r;
        }
        loop {
            if rest.is_empty() {
                break;
            }
            let (segment, next) = match rest.find(sep) {
                Some(i) => (&rest[..i], Some(&rest[i + sep.len_utf8()..])),
                None => (rest, None),
            };
            if !segment.is_empty() {
                elements.push(if options.decode_and_parse_segments {
                    decode_and_parse_segment(segment)
                } else {
                    let to_match = if !encoded.is_empty() && segment.contains(encoded) {
                        segment.replace(encoded, &sep.to_string())
                    } else {
                        segment.to_string()
                    };
                    PathElement::Segment {
                        value: segment.to_string(),
                        value_to_match: to_match,
                        parameters: MultiValueMap::new(),
                    }
                });
            }
            match next {
                Some(n) => {
                    elements.push(PathElement::Separator(sep));
                    rest = n;
                }
                None => break,
            }
        }
        PathContainer {
            path: path.to_string(),
            elements,
        }
    }

    /// The empty path.
    pub fn empty() -> PathContainer {
        PathContainer {
            path: String::new(),
            elements: Vec::new(),
        }
    }

    /// Spring: `PathContainer#value`.
    pub fn value(&self) -> &str {
        &self.path
    }

    /// Spring: `PathContainer#elements`.
    pub fn elements(&self) -> &[PathElement] {
        &self.elements
    }

    /// Spring: `PathContainer#subPath(from)`.
    pub fn sub_path(&self, from: usize) -> PathContainer {
        self.sub_path_range(from, self.elements.len())
    }

    /// Spring: `PathContainer#subPath(from, to)`.
    pub fn sub_path_range(&self, from: usize, to: usize) -> PathContainer {
        // Java's `subList` throws for an index past the end; a request path must never panic
        // here (a regex segment that also matches the empty text can report a remaining index
        // one past the last element), so out-of-range bounds are clamped.
        let len = self.elements.len();
        let (from, to) = (from.min(len), to.min(len));
        if from == 0 && to == len {
            return self.clone();
        }
        if from >= to {
            return PathContainer::empty();
        }
        let elements: Vec<PathElement> = self.elements[from..to].to_vec();
        let path = elements.iter().map(PathElement::value).collect::<String>();
        PathContainer { path, elements }
    }
}

impl std::fmt::Display for PathContainer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.path)
    }
}

fn decode(s: &str) -> String {
    // A malformed escape is matched literally rather than failing the whole request.
    uri_decode(s).unwrap_or_else(|_| s.to_string())
}

fn decode_and_parse_segment(segment: &str) -> PathElement {
    match segment.find(';') {
        None => PathElement::Segment {
            value: segment.to_string(),
            value_to_match: decode(segment),
            parameters: MultiValueMap::new(),
        },
        Some(i) => PathElement::Segment {
            value: segment.to_string(),
            value_to_match: decode(&segment[..i]),
            parameters: parse_path_params(&segment[i..]),
        },
    }
}

fn parse_path_params(input: &str) -> MultiValueMap {
    let mut out = MultiValueMap::new();
    for param in input[1..].split(';') {
        if param.trim().is_empty() {
            continue;
        }
        match param.find('=') {
            Some(i) => {
                let name = decode(&param[..i]);
                if !name.trim().is_empty() {
                    for v in param[i + 1..].split(',') {
                        out.add(name.clone(), decode(v));
                    }
                }
            }
            None => {
                let name = decode(param);
                if !name.trim().is_empty() {
                    out.add(param, "");
                }
            }
        }
    }
    out
}
