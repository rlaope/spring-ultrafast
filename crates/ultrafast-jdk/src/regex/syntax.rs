//! Structural regex reader based on the Java Pattern syntax table. Pattern
//! error indices are VM-style code-point positions, while matcher ranges use
//! UTF-16 code units. Do not use source indices as matcher offsets.

use std::collections::BTreeMap;

pub const UNIX_LINES: i32 = 1;
pub const CASE_INSENSITIVE: i32 = 2;
pub const COMMENTS: i32 = 4;
pub const MULTILINE: i32 = 8;
pub const LITERAL: i32 = 16;
pub const DOTALL: i32 = 32;
pub const UNICODE_CASE: i32 = 64;
pub const CANON_EQ: i32 = 128;
pub const UNICODE_CLASSES: i32 = 256;
const MAX_NESTING: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct Dialect {
    legacy_trailing_backslash: bool,
    legacy_word_boundary: bool,
    legacy_trailing_class_range: bool,
    #[cfg(feature = "jdk-regex-data")]
    legacy_canonical_classes: bool,
}

impl Dialect {
    pub fn from_jdk_feature(feature: u32) -> Self {
        Self {
            // The syntax diagnostic and default word boundary changed in
            // Java 19 (JDK-8276694 and JDK-8282129 respectively).
            legacy_trailing_backslash: feature < 19,
            legacy_word_boundary: feature < 19,
            legacy_trailing_class_range: feature < 26,
            #[cfg(feature = "jdk-regex-data")]
            legacy_canonical_classes: feature < 19,
        }
    }

    #[cfg(feature = "jdk-regex-data")]
    pub(super) fn with_build_data(
        mut self,
        trailing_class_range: bool,
        canonical_classes: bool,
    ) -> Self {
        self.legacy_trailing_class_range = trailing_class_range;
        self.legacy_canonical_classes = canonical_classes;
        self
    }

    #[cfg(feature = "jdk-regex-data")]
    pub(super) fn legacy_canonical_classes(self) -> bool {
        self.legacy_canonical_classes
    }

    pub(super) fn legacy_word_boundary(self) -> bool {
        self.legacy_word_boundary
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    Syntax { index: i32, description: String },
    Flags(String),
    NestingLimit,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Pattern {
    pub root: Expr,
    pub flags: i32,
    pub groups: usize,
    pub names: BTreeMap<String, usize>,
    pub(super) codepoint_starts: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Expr {
    Empty,
    Seq(Vec<Expr>),
    Alt(Vec<Expr>),
    Char(Set, i32),
    #[cfg(feature = "jdk-regex-data")]
    CanonicalClass(Set, i32),
    Dot(i32),
    LineBreak,
    Grapheme,
    Assert(Assertion, i32),
    Group {
        capture: Option<usize>,
        atomic: bool,
        body: Box<Expr>,
    },
    Look {
        ahead: bool,
        positive: bool,
        body: Box<Expr>,
    },
    BackRef {
        capture: usize,
        flags: i32,
    },
    Repeat {
        body: Box<Expr>,
        min: usize,
        max: Option<usize>,
        order: Repetition,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub enum Set {
    One(u32),
    Range(u32, u32),
    Union(Vec<Set>),
    Intersection(Vec<Set>),
    Not(Box<Set>),
    Builtin(char),
    // Resolving names requires the build JDK's Unicode tables. Syntax does
    // not claim the property or named Unicode character actually exists.
    Property(String),
    NamedChar(String),
    #[cfg(feature = "jdk-regex-data")]
    Table(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Assertion {
    BeginLine,
    EndLine,
    BeginInput,
    EndInput,
    EndOrTerminator,
    PreviousEnd,
    WordBoundary,
    NotWordBoundary,
    GraphemeBoundary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Repetition {
    Greedy,
    Lazy,
    Possessive,
}

type Parsed<T> = Result<T, Error>;

pub fn parse(units: &[u16], flags: i32, dialect: Dialect) -> Parsed<Pattern> {
    if flags & !511 != 0 {
        return Err(Error::Flags(format!("Unknown flag 0x{flags:x}")));
    }
    let flags = if flags & UNICODE_CLASSES != 0 {
        flags | UNICODE_CASE
    } else {
        flags
    };
    let codepoints: Vec<_> = char::decode_utf16(units.iter().copied())
        .map(|cp| cp.map_or_else(|err| u32::from(err.unpaired_surrogate()), u32::from))
        .collect();
    let supplementary = |cp| (0xd800..=0xdfff).contains(&cp) || cp > 0xffff;
    let codepoint_starts = codepoints.iter().copied().any(supplementary);
    if flags & LITERAL != 0 {
        let root = sequence(
            codepoints
                .into_iter()
                .map(|cp| Expr::Char(Set::One(cp), flags))
                .collect(),
        );
        return Ok(Pattern {
            root,
            flags,
            groups: 0,
            names: BTreeMap::new(),
            codepoint_starts,
        });
    }
    #[cfg(feature = "jdk-regex-data")]
    let codepoints = if flags & CANON_EQ != 0 {
        super::canonical::pattern(&codepoints)?
    } else {
        codepoints
    };
    let source = expand_quotes(&codepoints);
    let mut parser = Parser {
        source: &source,
        at: 0,
        depth: 0,
        flags,
        groups: 0,
        names: BTreeMap::new(),
        dialect,
        codepoint_starts,
    };
    let root = parser.alternative()?;
    if parser.peek().is_some() {
        return Err(parser.error_at(parser.at as i32 - 1, "Unmatched closing ')'"));
    }
    Ok(Pattern {
        root,
        flags: parser.flags,
        groups: parser.groups,
        names: parser.names,
        codepoint_starts: parser.codepoint_starts,
    })
}

// Quoted text is literal even with COMMENTS enabled. Escaping it before
// syntax analysis also makes an immediately following quantifier bind to
// the final character, not to the entire quoted sequence.
fn expand_quotes(source: &[u32]) -> Vec<u32> {
    let mut result = Vec::with_capacity(source.len());
    let mut quoted = false;
    let mut at = 0;
    while let Some(&cp) = source.get(at) {
        let next = source.get(at + 1).copied();
        if cp == 92
            && (if quoted {
                next == Some(69)
            } else {
                next == Some(81)
            })
        {
            quoted = !quoted;
            at += 2;
        } else if !quoted
            && cp == 92
            && let Some(next) = next
        {
            result.extend([cp, next]);
            at += 2;
        } else {
            if quoted && cp < 128 && !(cp as u8).is_ascii_alphanumeric() {
                result.push(92);
            }
            result.push(cp);
            at += 1;
        }
    }
    result
}

fn sequence(items: Vec<Expr>) -> Expr {
    match items.len() {
        0 => Expr::Empty,
        1 => items.into_iter().next().unwrap_or(Expr::Empty),
        _ => Expr::Seq(items),
    }
}

struct Parser<'a> {
    source: &'a [u32],
    at: usize,
    depth: usize,
    flags: i32,
    groups: usize,
    names: BTreeMap<String, usize>,
    dialect: Dialect,
    codepoint_starts: bool,
}

impl Parser<'_> {
    fn error_at(&self, at: i32, description: impl Into<String>) -> Error {
        Error::Syntax {
            index: at,
            description: description.into(),
        }
    }

    fn error(&self, description: impl Into<String>) -> Error {
        self.error_at(self.at as i32, description)
    }

    fn raw(&mut self) -> Option<u32> {
        let value = *self.source.get(self.at)?;
        self.at += 1;
        Some(value)
    }

    fn peek(&mut self) -> Option<u32> {
        if self.flags & COMMENTS != 0 {
            while let Some(&cp) = self.source.get(self.at) {
                match cp {
                    9..=13 | 32 => self.at += 1,
                    35 => {
                        self.at += 1;
                        while let Some(&cp) = self.source.get(self.at) {
                            if cp == 10
                                || (self.flags & UNIX_LINES == 0
                                    && matches!(cp, 13 | 133 | 0x2028 | 0x2029))
                            {
                                break;
                            }
                            self.at += 1;
                        }
                    }
                    _ => break,
                }
            }
        }
        self.source.get(self.at).copied()
    }

    fn next(&mut self) -> Option<u32> {
        self.peek()?;
        self.raw()
    }

    fn take(&mut self, value: u8) -> bool {
        if self.peek() != Some(u32::from(value)) {
            return false;
        }
        self.at += 1;
        true
    }

    fn alternative(&mut self) -> Parsed<Expr> {
        let first = self.concatenation()?;
        if !self.take(b'|') {
            return Ok(first);
        }
        let mut branches = vec![first];
        loop {
            branches.push(self.concatenation()?);
            if !self.take(b'|') {
                return Ok(Expr::Alt(branches));
            }
        }
    }

    fn concatenation(&mut self) -> Parsed<Expr> {
        let mut out = Vec::new();
        while let Some(cp) = self.peek() {
            if matches!(cp, 124 | 41) {
                break;
            }
            let Some(atom) = self.atom()? else {
                continue;
            };
            out.push(self.quantifier(atom)?);
        }
        Ok(sequence(out))
    }

    fn atom(&mut self) -> Parsed<Option<Expr>> {
        let at = self.at;
        let value = match self.next() {
            Some(40) => return self.group(),
            Some(91) => {
                let set = self.character_class()?;
                if self.flags & CANON_EQ == 0 {
                    self.codepoint_starts |= set.may_match_non_bmp();
                }
                self.class_expr(set)
            }
            Some(92) => self.escape(false)?,
            Some(46) => Expr::Dot(self.flags),
            Some(94) => Expr::Assert(Assertion::BeginLine, self.flags),
            Some(36) => Expr::Assert(Assertion::EndLine, self.flags),
            Some(42 | 43 | 63) => {
                let cp = char::from_u32(self.source[at]).unwrap_or_default();
                return Err(self.error_at(at as i32, format!("Dangling meta character '{cp}'")));
            }
            Some(123) => {
                self.at = at;
                return self.quantifier(Expr::Empty).map(Some);
            }
            Some(cp) => Expr::Char(Set::One(cp), self.flags),
            None => return Ok(None),
        };
        Ok(Some(value))
    }

    fn class_expr(&self, set: Set) -> Expr {
        #[cfg(feature = "jdk-regex-data")]
        if self.flags & CANON_EQ != 0 {
            return Expr::CanonicalClass(set, self.flags);
        }
        Expr::Char(set, self.flags)
    }

    fn quantifier(&mut self, body: Expr) -> Parsed<Expr> {
        let (min, max) = match self.peek() {
            Some(42) => {
                self.at += 1;
                (0, None)
            }
            Some(43) => {
                self.at += 1;
                (1, None)
            }
            Some(63) => {
                self.at += 1;
                (0, Some(1))
            }
            Some(123) => {
                self.at += 1;
                let min = self
                    .decimal()?
                    .ok_or_else(|| self.error("Illegal repetition"))?;
                let max = if self.take(b',') {
                    self.decimal()?
                } else {
                    Some(min)
                };
                if self.peek() != Some(125) {
                    return Err(self.error("Unclosed counted closure"));
                }
                if max.is_some_and(|max| max < min) {
                    return Err(self.error("Illegal repetition range"));
                }
                self.at += 1;
                (min, max)
            }
            _ => return Ok(body),
        };
        let order = if self.take(b'?') {
            Repetition::Lazy
        } else if self.take(b'+') {
            Repetition::Possessive
        } else {
            Repetition::Greedy
        };
        Ok(Expr::Repeat {
            body: Box::new(body),
            min,
            max,
            order,
        })
    }

    fn decimal(&mut self) -> Parsed<Option<usize>> {
        let mut result: Option<usize> = None;
        while let Some(cp @ 48..=57) = self.peek() {
            let number = result
                .unwrap_or(0)
                .saturating_mul(10)
                .saturating_add((cp - 48) as usize);
            if number > i32::MAX as usize {
                return Err(self.error("Illegal repetition range"));
            }
            self.at += 1;
            result = Some(number);
        }
        Ok(result)
    }

    fn group(&mut self) -> Parsed<Option<Expr>> {
        let flags = self.flags;
        let mut capture = None;
        let mut atomic = false;
        let mut look = None;
        if !self.take(b'?') {
            self.groups += 1;
            capture = Some(self.groups);
        } else {
            match self.peek() {
                Some(58) => {
                    self.at += 1;
                }
                Some(62) => {
                    self.at += 1;
                    atomic = true;
                }
                Some(cp @ (61 | 33)) => {
                    self.at += 1;
                    look = Some((true, cp == 61));
                }
                Some(60) => {
                    self.at += 1;
                    match self.peek() {
                        Some(cp @ (61 | 33)) => {
                            self.at += 1;
                            look = Some((false, cp == 61));
                        }
                        _ => {
                            let name = self.name()?;
                            if self.names.contains_key(&name) {
                                return Err(self.error_at(
                                    self.at as i32 - 1,
                                    format!("Named capturing group <{name}> is already defined"),
                                ));
                            }
                            self.groups += 1;
                            self.names.insert(name, self.groups);
                            capture = Some(self.groups);
                        }
                    }
                }
                Some(64 | 94) => return Err(self.error("Unknown group type")),
                _ => {
                    self.inline_flags();
                    if self.take(b')') {
                        return Ok(None);
                    }
                    if !self.take(b':') {
                        return Err(self.error("Unknown inline modifier"));
                    }
                }
            }
        }
        let body_at = self.at;
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(Error::NestingLimit);
        }
        let body = self.alternative()?;
        self.depth -= 1;
        if !self.take(b')') {
            return Err(self.error("Unclosed group"));
        }
        self.flags = flags;
        if let Some((ahead, positive)) = look {
            if !ahead && contains_backref(&body) {
                return Err(self.error_at(
                    body_at as i32 + 1,
                    "Look-behind group does not have an obvious maximum length",
                ));
            }
            Ok(Some(Expr::Look {
                ahead,
                positive,
                body: Box::new(body),
            }))
        } else {
            Ok(Some(Expr::Group {
                capture,
                atomic,
                body: Box::new(body),
            }))
        }
    }

    fn inline_flags(&mut self) {
        let mut on = true;
        while let Some(cp) = self.peek() {
            let f = match cp {
                100 => UNIX_LINES,
                105 => CASE_INSENSITIVE,
                120 => COMMENTS,
                109 => MULTILINE,
                115 => DOTALL,
                117 => UNICODE_CASE,
                99 => CANON_EQ,
                85 => UNICODE_CLASSES | UNICODE_CASE,
                45 if on => {
                    self.at += 1;
                    on = false;
                    continue;
                }
                _ => return,
            };
            self.at += 1;
            if on {
                self.flags |= f;
            } else {
                self.flags &= !f;
            }
        }
    }

    fn name(&mut self) -> Parsed<String> {
        if !matches!(self.peek(), Some(65..=90 | 97..=122)) {
            return Err(self.error("capturing group name does not start with a Latin letter"));
        }
        let mut name = String::new();
        while let Some(cp @ (65..=90 | 97..=122 | 48..=57)) = self.peek() {
            self.at += 1;
            name.push(char::from(cp as u8));
        }
        if !self.take(b'>') {
            return Err(self.error("named capturing group is missing trailing '>'"));
        }
        Ok(name)
    }

    fn character_class(&mut self) -> Parsed<Set> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(Error::NestingLimit);
        }
        let invert = self.take(b'^');
        let mut unions = Vec::new();
        let mut current = Vec::new();
        let mut first = true;
        loop {
            match self.peek() {
                Some(93) if !first => {
                    self.at += 1;
                    break;
                }
                None => return Err(self.error_at(self.at as i32 - 1, "Unclosed character class")),
                Some(38) if self.source.get(self.at + 1) == Some(&38) => {
                    self.at += 2;
                    if !current.is_empty() {
                        unions.push(union(std::mem::take(&mut current)));
                    }
                    first = false;
                    continue;
                }
                _ => {}
            }
            let start = self.class_atom()?;
            let start = if let Set::One(lo) = start {
                let old = self.at;
                let dash = self.take(b'-');
                let after_dash = if dash { self.peek() } else { None };
                if dash && after_dash.is_none() && !self.dialect.legacy_trailing_class_range {
                    return Err(self.error("Illegal character range"));
                }
                if dash && !matches!(after_dash, None | Some(91 | 93)) {
                    let stop = self.class_atom()?;
                    match stop {
                        Set::One(hi) if hi >= lo => Set::Range(lo, hi),
                        _ => {
                            return Err(
                                self.error_at(self.at as i32 - 1, "Illegal character range")
                            );
                        }
                    }
                } else {
                    self.at = old;
                    Set::One(lo)
                }
            } else {
                start
            };
            current.push(start);
            first = false;
        }
        self.depth -= 1;
        if !current.is_empty() {
            unions.push(union(current));
        }
        let result = if unions.len() == 1 {
            union(unions)
        } else {
            Set::Intersection(unions)
        };
        Ok(if invert {
            Set::Not(Box::new(result))
        } else {
            result
        })
    }

    fn class_atom(&mut self) -> Parsed<Set> {
        match self.next() {
            Some(91) => self.character_class(),
            Some(92) => match self.escape(true)? {
                Expr::Char(class, _) => Ok(class),
                _ => Err(self.error_at(self.at as i32 - 1, "Illegal/unsupported escape sequence")),
            },
            Some(cp) => Ok(Set::One(cp)),
            None => Err(self.error_at(self.at as i32 - 1, "Unclosed character class")),
        }
    }

    fn escape(&mut self, in_class: bool) -> Parsed<Expr> {
        let at = self.at;
        let cp = self.raw().ok_or_else(|| {
            self.error(if self.dialect.legacy_trailing_backslash {
                "Unexpected internal error"
            } else {
                "Unescaped trailing backslash"
            })
        })?;
        let kind = match cp {
            48 => Set::One(self.octal()?),
            49..=57 if !in_class => {
                let mut capture = (cp - 48) as usize;
                while let Some(digit @ 48..=57) = self.peek() {
                    let next = capture
                        .saturating_mul(10)
                        .saturating_add((digit - 48) as usize);
                    if next > self.groups {
                        break;
                    }
                    self.at += 1;
                    capture = next;
                }
                return Ok(Expr::BackRef {
                    capture,
                    flags: self.flags,
                });
            }
            97 => Set::One(7),
            101 => Set::One(27),
            102 => Set::One(12),
            110 => Set::One(10),
            114 => Set::One(13),
            116 => Set::One(9),
            99 => {
                let following = self
                    .raw()
                    .ok_or_else(|| self.error_at(at as i32, "Illegal control escape sequence"))?;
                Set::One(following ^ 64)
            }
            120 => Set::One(self.hex_escape()?),
            117 => {
                let high = self.hex_fixed(4, "Illegal Unicode escape sequence")?;
                let begin = self.at;
                let merged = if (0xd800..=0xdbff).contains(&high)
                    && self.source.get(self.at..self.at + 2) == Some(&[92, 117])
                {
                    self.at += 2;
                    let low = self.hex_fixed(4, "Illegal Unicode escape sequence")?;
                    if (0xdc00..=0xdfff).contains(&low) {
                        Some(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if merged.is_none() {
                    self.at = begin;
                }
                Set::One(merged.unwrap_or(high))
            }
            100 | 68 | 104 | 72 | 115 | 83 | 118 | 86 | 119 | 87 => {
                Set::Builtin(char::from(cp as u8))
            }
            112 | 80 => {
                let name = if self.take(b'{') {
                    let mut family = String::new();
                    while let Some(cp) = self.peek() {
                        if cp == 125 {
                            break;
                        }
                        self.at += 1;
                        family.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                    if self.peek() != Some(125) {
                        return Err(self.error("Unclosed character family"));
                    }
                    if family.is_empty() {
                        return Err(self.error("Empty character family"));
                    }
                    self.at += 1;
                    family
                } else {
                    let Some(value) = self.next() else {
                        return Err(self.error("Unknown character property name {\0}"));
                    };
                    char::from_u32(value)
                        .unwrap_or(char::REPLACEMENT_CHARACTER)
                        .to_string()
                };
                #[cfg(feature = "jdk-regex-data")]
                let atom = super::unicode::property_id(&name, self.flags)
                    .map(Set::Table)
                    .ok_or_else(|| {
                        let description = match name.split_once('=') {
                            Some((kind, value)) => format!(
                                "Unknown Unicode property {{name=<{kind}>, value=<{value}>}}"
                            ),
                            None => format!("Unknown character property name {{{name}}}"),
                        };
                        self.error_at(self.at as i32 - 1, description)
                    })?;
                #[cfg(not(feature = "jdk-regex-data"))]
                let atom = Set::Property(name);
                let set = if cp == 80 {
                    Set::Not(Box::new(atom))
                } else {
                    atom
                };
                return Ok(if in_class {
                    Expr::Char(set, self.flags)
                } else {
                    self.codepoint_starts |= set.may_match_non_bmp();
                    self.class_expr(set)
                });
            }
            78 => {
                if !self.take(b'{') {
                    return Err(self.error("Illegal character name escape sequence"));
                }
                let mut name = String::new();
                while let Some(cp) = self.raw() {
                    if cp == 125 {
                        break;
                    }
                    name.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                if self.source.get(self.at - 1) != Some(&125) {
                    return Err(self.error("Unclosed character name escape sequence"));
                }
                #[cfg(feature = "jdk-regex-data")]
                {
                    Set::One(super::unicode::character_name(&name).ok_or_else(|| {
                        self.error_at(
                            self.at as i32 - 1,
                            format!("Unknown character name [{name}]"),
                        )
                    })?)
                }
                #[cfg(not(feature = "jdk-regex-data"))]
                Set::NamedChar(name)
            }
            107 if !in_class => {
                if !self.take(b'<') {
                    return Err(self.error("\\k is not followed by '<' for named capturing group"));
                }
                let name = self.name()?;
                let capture = *self.names.get(&name).ok_or_else(|| {
                    self.error_at(
                        self.at as i32 - 1,
                        format!("named capturing group <{name}> does not exist"),
                    )
                })?;
                return Ok(Expr::BackRef {
                    capture,
                    flags: self.flags,
                });
            }
            82 if !in_class => return Ok(Expr::LineBreak),
            88 if !in_class => return Ok(Expr::Grapheme),
            65 | 90 | 122 | 71 | 98 | 66 if !in_class => {
                let assertion = match cp {
                    65 => Assertion::BeginInput,
                    90 => Assertion::EndOrTerminator,
                    122 => Assertion::EndInput,
                    71 => Assertion::PreviousEnd,
                    98 if self.source.get(self.at..self.at + 3) == Some(&[123, 103, 125]) => {
                        self.at += 3;
                        Assertion::GraphemeBoundary
                    }
                    98 => Assertion::WordBoundary,
                    _ => Assertion::NotWordBoundary,
                };
                return Ok(Expr::Assert(assertion, self.flags));
            }
            65..=90 | 97..=122 | 49..=57 => {
                return Err(self.error_at(at as i32, "Illegal/unsupported escape sequence"));
            }
            cp => Set::One(cp),
        };
        if !in_class {
            self.codepoint_starts |= kind.may_match_non_bmp();
        }
        Ok(Expr::Char(kind, self.flags))
    }

    fn octal(&mut self) -> Parsed<u32> {
        let Some(first @ 48..=55) = self.peek() else {
            return Err(self.error("Illegal octal escape sequence"));
        };
        self.at += 1;
        let mut value = first - 48;
        for _ in 0..if first <= 51 { 2 } else { 1 } {
            let Some(cp @ 48..=55) = self.peek() else {
                break;
            };
            self.at += 1;
            value = (value << 3) | (cp - 48);
        }
        Ok(value)
    }

    fn hex_fixed(&mut self, width: usize, error: &'static str) -> Parsed<u32> {
        let mut value = 0;
        for _ in 0..width {
            let at = self.at;
            let nibble = self
                .next()
                .and_then(hex_digit)
                .ok_or_else(|| self.error_at(at as i32, error))?;
            value = value * 16 + nibble;
        }
        Ok(value)
    }

    fn hex_escape(&mut self) -> Parsed<u32> {
        if !self.take(b'{') {
            return self.hex_fixed(2, "Illegal hexadecimal escape sequence");
        }
        let at = self.at - 1;
        let mut value = 0_u32;
        let mut digits = 0;
        while let Some(nibble) = self.peek().and_then(hex_digit) {
            value = value.saturating_mul(16).saturating_add(nibble);
            if value > 0x10ffff {
                return Err(self.error("Hexadecimal codepoint is too big"));
            }
            digits += 1;
            self.at += 1;
        }
        if digits == 0 {
            return Err(self.error_at(at as i32, "Illegal hexadecimal escape sequence"));
        }
        if !self.take(b'}') {
            return Err(self.error("Unclosed hexadecimal escape sequence"));
        }
        Ok(value)
    }
}

impl Set {
    fn may_match_non_bmp(&self) -> bool {
        match self {
            Self::One(cp) | Self::Range(_, cp) => *cp >= 0xd800 && (*cp <= 0xdfff || *cp > 0xffff),
            Self::Not(_) => true,
            Self::Union(sets) => sets.iter().any(Self::may_match_non_bmp),
            Self::Intersection(sets) => sets.iter().all(Self::may_match_non_bmp),
            Self::Builtin(code) => code.is_ascii_uppercase(),
            #[cfg(feature = "jdk-regex-data")]
            Self::Table(id) => super::unicode::non_bmp(*id),
            Self::Property(_) | Self::NamedChar(_) => false,
        }
    }
}

fn hex_digit(cp: u32) -> Option<u32> {
    char::from_u32(cp)?.to_digit(16)
}

fn union(items: Vec<Set>) -> Set {
    if items.len() == 1 {
        items
            .into_iter()
            .next()
            .unwrap_or_else(|| Set::Union(Vec::new()))
    } else {
        Set::Union(items)
    }
}

fn contains_backref(expr: &Expr) -> bool {
    match expr {
        Expr::BackRef { .. } => true,
        Expr::Alt(seq) | Expr::Seq(seq) => seq.iter().any(contains_backref),
        Expr::Repeat { body, .. } | Expr::Group { body, .. } => contains_backref(body),
        _ => false,
    }
}
