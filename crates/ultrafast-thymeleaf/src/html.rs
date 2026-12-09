use crate::{Error, Result, expr};

#[derive(Debug)]
pub(crate) struct Template {
    pub source: String,
    pub nodes: Vec<Node>,
}
#[derive(Debug)]
pub(crate) enum Node {
    Text { value: String, line: usize },
    Raw(String),
    Tag(Tag),
}
#[derive(Debug)]
pub(crate) struct Tag {
    pub name: String,
    pub line: usize,
    pub attrs: Vec<Attr>,
    pub tail: String,
    pub end: String,
    pub children: Vec<Node>,
}
#[derive(Debug, Clone)]
pub(crate) struct Attr {
    pub space: String,
    pub name: String,
    pub raw: String,
    pub value: Option<String>,
    pub line: usize,
}
impl Attr {
    pub fn directive(&self) -> Option<&str> {
        self.name
            .strip_prefix("th:")
            .or_else(|| self.name.strip_prefix("data-th-"))
    }
}
impl Tag {
    pub fn directive(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.directive() == Some(name))
            .and_then(|a| a.value.as_deref())
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .and_then(|a| a.value.as_deref())
    }
    pub fn self_closed(&self) -> bool {
        self.tail.ends_with("/>")
    }
    pub fn is_void(&self) -> bool {
        matches!(
            self.name.to_ascii_lowercase().as_str(),
            "area"
                | "base"
                | "br"
                | "col"
                | "embed"
                | "hr"
                | "img"
                | "input"
                | "link"
                | "meta"
                | "param"
                | "source"
                | "track"
                | "wbr"
        )
    }
}
pub(crate) const DIRECT_ATTRIBUTES: &[&str] = &[
    "action",
    "alt",
    "class",
    "for",
    "href",
    "id",
    "max",
    "min",
    "name",
    "placeholder",
    "src",
    "style",
    "title",
    "type",
    "value",
    "method",
    "role",
];
pub(crate) fn unsupported(source: &str, line: usize, what: impl Into<String>) -> Error {
    Error::Unsupported {
        source: source.into(),
        line,
        what: what.into(),
    }
}
impl Template {
    pub fn parse(source: &str, html: &str) -> Result<Self> {
        let mut scanner = Scanner {
            html,
            offset: 0,
            line: 1,
        };
        let mut nodes = Vec::new();
        let mut stack: Vec<Tag> = Vec::new();
        while !scanner.rest().is_empty() {
            let start = scanner.offset;
            let line = scanner.line;
            let rest = scanner.rest();
            if rest.starts_with("<!--") {
                let len = rest
                    .find("-->")
                    .ok_or_else(|| unsupported(source, line, "unclosed HTML comment"))?
                    + 3;
                if rest.starts_with("<!--/*") {
                    return Err(unsupported(
                        source,
                        line,
                        "Thymeleaf prototype/parser comments",
                    ));
                }
                push(&mut nodes, &mut stack, Node::Raw(rest[..len].into()));
                scanner.advance(len);
            } else if rest.starts_with("<!") || rest.starts_with("<?") {
                let len = tag_end(rest)
                    .ok_or_else(|| unsupported(source, line, "unclosed markup declaration"))?;
                push(&mut nodes, &mut stack, Node::Raw(rest[..len].into()));
                scanner.advance(len);
            } else if let Some(close) = rest.strip_prefix("</")
                && starts_tag(close)
            {
                let len = tag_end(rest)
                    .ok_or_else(|| unsupported(source, line, "unclosed HTML end tag"))?;
                let end = &rest[..len];
                let name = end[2..len - 1].trim();
                if let Some(at) = stack
                    .iter()
                    .rposition(|t| t.name.eq_ignore_ascii_case(name))
                {
                    while stack.len() > at + 1 {
                        close_one(&mut nodes, &mut stack, "");
                    }
                    close_one(&mut nodes, &mut stack, end);
                } else {
                    push(&mut nodes, &mut stack, Node::Raw(end.into()));
                }
                scanner.advance(len);
            } else if rest.strip_prefix('<').is_some_and(starts_tag) {
                let len =
                    tag_end(rest).ok_or_else(|| unsupported(source, line, "unclosed HTML tag"))?;
                let tag = parse_tag(source, line, &rest[..len])?;
                scanner.advance(len);
                while stack
                    .last()
                    .is_some_and(|open| implicitly_closes(&open.name, &tag.name))
                {
                    close_one(&mut nodes, &mut stack, "");
                }
                if tag.is_void() || tag.self_closed() {
                    push(&mut nodes, &mut stack, Node::Tag(tag));
                } else if matches!(tag.name.to_ascii_lowercase().as_str(), "script" | "style") {
                    let mut tag = tag;
                    let rest = scanner.rest();
                    let close = format!("</{}", tag.name.to_ascii_lowercase());
                    let pos = rest
                        .to_ascii_lowercase()
                        .match_indices(&close)
                        .find(|(at, _)| {
                            rest.as_bytes()
                                .get(*at + close.len())
                                .is_some_and(|b| *b == b'>' || b.is_ascii_whitespace())
                        })
                        .map(|(at, _)| at)
                        .unwrap_or(rest.len());
                    let body = &rest[..pos];
                    tag.children.push(Node::Raw(body.into()));
                    let end_len = if pos == rest.len() {
                        0
                    } else {
                        tag_end(&rest[pos..]).ok_or_else(|| {
                            unsupported(source, line, "unclosed raw element end tag")
                        })?
                    };
                    tag.end = rest[pos..pos + end_len].into();
                    scanner.advance(pos + end_len);
                    push(&mut nodes, &mut stack, Node::Tag(tag));
                } else {
                    if stack.len() >= 256 {
                        return Err(unsupported(
                            source,
                            line,
                            "HTML nesting deeper than 256 elements",
                        ));
                    }
                    stack.push(tag);
                }
            } else {
                let next = rest[rest.chars().next().map_or(0, char::len_utf8)..]
                    .find('<')
                    .map_or(html.len(), |at| {
                        start + rest.chars().next().map_or(0, char::len_utf8) + at
                    });
                let value = &html[start..next];
                expr::validate_inline(value).map_err(|what| unsupported(source, line, what))?;
                push(
                    &mut nodes,
                    &mut stack,
                    Node::Text {
                        value: value.into(),
                        line,
                    },
                );
                scanner.advance(next - start);
            }
        }
        while !stack.is_empty() {
            close_one(&mut nodes, &mut stack, "");
        }
        Ok(Self {
            source: source.into(),
            nodes,
        })
    }
}

fn implicitly_closes(open: &str, next: &str) -> bool {
    match open.to_ascii_lowercase().as_str() {
        "li" => next.eq_ignore_ascii_case("li"),
        "option" => next.eq_ignore_ascii_case("option") || next.eq_ignore_ascii_case("optgroup"),
        "td" | "th" => matches!(next.to_ascii_lowercase().as_str(), "td" | "th" | "tr"),
        "dt" | "dd" => next.eq_ignore_ascii_case("dt") || next.eq_ignore_ascii_case("dd"),
        "tr" => next.eq_ignore_ascii_case("tr"),
        "p" => matches!(
            next.to_ascii_lowercase().as_str(),
            "p" | "div"
                | "ul"
                | "ol"
                | "section"
                | "article"
                | "table"
                | "form"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
        ),
        _ => false,
    }
}
fn starts_tag(text: &str) -> bool {
    text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
}
fn push(nodes: &mut Vec<Node>, stack: &mut [Tag], node: Node) {
    if let Some(tag) = stack.last_mut() {
        tag.children.push(node);
    } else {
        nodes.push(node);
    }
}
fn close_one(nodes: &mut Vec<Node>, stack: &mut Vec<Tag>, end: &str) {
    if let Some(mut tag) = stack.pop() {
        tag.end = end.into();
        push(nodes, stack, Node::Tag(tag));
    }
}
struct Scanner<'a> {
    html: &'a str,
    offset: usize,
    line: usize,
}
impl<'a> Scanner<'a> {
    fn rest(&self) -> &'a str {
        &self.html[self.offset..]
    }
    fn advance(&mut self, len: usize) {
        self.line += self.rest()[..len].bytes().filter(|b| *b == b'\n').count();
        self.offset += len;
    }
}
fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in rest.bytes().enumerate().skip(1) {
        if let Some(q) = quote {
            if q == b {
                quote = None;
            }
        } else if matches!(b, b'\'' | b'"') {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
    }
    None
}
fn parse_tag(source: &str, line: usize, raw: &str) -> Result<Tag> {
    let bytes = raw.as_bytes();
    let mut end = 1;
    while end < bytes.len()
        && !matches!(bytes[end], b'>' | b'/')
        && !bytes[end].is_ascii_whitespace()
    {
        end += 1;
    }
    let name = &raw[1..end];
    let lower = name.to_ascii_lowercase();
    if (lower.starts_with("th:") && lower != "th:block")
        || lower.starts_with("layout:")
        || lower.starts_with("sec:")
    {
        return Err(unsupported(source, line, name));
    }
    let mut attrs = Vec::new();
    let mut cursor = end;
    loop {
        let whitespace = cursor;
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        if cursor >= raw.len() || matches!(bytes[cursor], b'>' | b'/') {
            let tag = Tag {
                name: name.into(),
                line,
                attrs,
                tail: raw[whitespace..].into(),
                end: String::new(),
                children: Vec::new(),
            };
            if tag.directive("field").is_some() {
                let field_line = tag
                    .attrs
                    .iter()
                    .find(|a| a.directive() == Some("field"))
                    .map_or(line, |a| a.line);
                if !matches!(lower.as_str(), "input" | "select" | "textarea") {
                    return Err(unsupported(
                        source,
                        field_line,
                        format!("th:field on {name}"),
                    ));
                }
                let input_type = tag.attr("type").unwrap_or("text").to_ascii_lowercase();
                if lower == "input" && matches!(input_type.as_str(), "checkbox" | "radio" | "file")
                {
                    return Err(unsupported(
                        source,
                        field_line,
                        format!("th:field input type {input_type}"),
                    ));
                }
            }
            return Ok(tag);
        }
        let start = cursor;
        while cursor < bytes.len()
            && !bytes[cursor].is_ascii_whitespace()
            && !matches!(bytes[cursor], b'=' | b'/' | b'>')
        {
            cursor += 1;
        }
        if start == cursor {
            return Err(unsupported(source, line, "malformed HTML attribute"));
        }
        let attr_name = &raw[start..cursor];
        let key_end = cursor;
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        let mut value = None;
        if bytes.get(cursor) == Some(&b'=') {
            cursor += 1;
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            if let Some(&q @ (b'\'' | b'"')) = bytes.get(cursor) {
                cursor += 1;
                let value_start = cursor;
                while bytes.get(cursor).is_some_and(|b| *b != q) {
                    cursor += 1;
                }
                if cursor >= bytes.len() {
                    return Err(unsupported(source, line, "unclosed attribute value"));
                }
                value = Some(decode(&raw[value_start..cursor]));
                cursor += 1;
            } else {
                let value_start = cursor;
                while cursor < bytes.len()
                    && !bytes[cursor].is_ascii_whitespace()
                    && bytes[cursor] != b'>'
                {
                    cursor += 1;
                }
                value = Some(decode(&raw[value_start..cursor]));
            }
        } else {
            cursor = key_end;
        }
        let attr_line = line + raw[..start].bytes().filter(|b| *b == b'\n').count();
        let attr = Attr {
            space: raw[whitespace..start].into(),
            name: attr_name.into(),
            raw: raw[start..cursor].into(),
            value,
            line: attr_line,
        };
        if let Some(directive) = attr.directive() {
            let value = attr
                .value
                .as_deref()
                .ok_or_else(|| unsupported(source, attr_line, attr_name))?;
            expr::validate_directive(directive, value)
                .map_err(|what| unsupported(source, attr_line, what))?;
        } else if [
            "th:",
            "data-th-",
            "sec:",
            "data-sec-",
            "layout:",
            "data-layout-",
        ]
        .iter()
        .any(|p| attr_name.to_ascii_lowercase().starts_with(p))
        {
            return Err(unsupported(source, attr_line, attr_name));
        }
        attrs.push(attr);
    }
}

pub(crate) fn decode(raw: &str) -> String {
    let mut tail = raw;
    let mut out = String::with_capacity(raw.len());
    while let Some((before, rest)) = tail.split_once('&') {
        out.push_str(before);
        if let Some((code, after)) = rest.split_once(';') {
            let decoded = match code {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ if code.starts_with("#x") || code.starts_with("#X") => {
                    u32::from_str_radix(&code[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if code.starts_with('#') => code[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                tail = after;
                continue;
            }
        }
        out.push('&');
        tail = rest;
    }
    out.push_str(tail);
    out
}
