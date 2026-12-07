//! URL path patterns. Spring: `org.springframework.web.util.pattern` (`PathPattern`,
//! `PathPatternParser`, `PatternParseException` and the `PathElement` chain).
//!
//! This is a port of Spring's element-chain matcher: a pattern is parsed into a list of
//! elements (separator, literal, `*`, `?`, `**`, `{var}`, `{var:regex}`, `{*rest}`, mixed regex)
//! and matched left to right against the elements of a [`PathContainer`].
//!
//! Differences from Spring: constraint regexes use the `regex` crate (linear time, so Spring's
//! "too many character access attempts" backtracking guard is not needed and does not exist).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use regex::Regex;

use crate::path::{PathContainer, PathElement, PathOptions};
use crate::util::MultiValueMap;

const WILDCARD_WEIGHT: i32 = 100;
const CAPTURE_VARIABLE_WEIGHT: i32 = 1;

/// Spring: `PatternParseException.PatternMessage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternMessage {
    /// `MISSING_CLOSE_CAPTURE`
    MissingCloseCapture,
    /// `MISSING_OPEN_CAPTURE`
    MissingOpenCapture,
    /// `ILLEGAL_NESTED_CAPTURE`
    IllegalNestedCapture,
    /// `ILLEGAL_CHARACTER_AT_START_OF_CAPTURE_DESCRIPTOR`
    IllegalCharacterAtStartOfCaptureDescriptor,
    /// `ILLEGAL_CHARACTER_IN_CAPTURE_DESCRIPTOR`
    IllegalCharacterInCaptureDescriptor,
    /// `CANNOT_HAVE_MANY_MULTISEGMENT_PATHELEMENTS`
    CannotHaveManyMultisegmentPathelements,
    /// `INVALID_LOCATION_FOR_MULTISEGMENT_PATHELEMENT`
    InvalidLocationForMultisegmentPathelement,
    /// `MISSING_REGEX_CONSTRAINT`
    MissingRegexConstraint,
    /// `ILLEGAL_DOUBLE_CAPTURE`
    IllegalDoubleCapture,
    /// `REGEX_PATTERN_SYNTAX_EXCEPTION`
    RegexPatternSyntaxException,
    /// `CAPTURE_ALL_IS_STANDALONE_CONSTRUCT`
    CaptureAllIsStandaloneConstruct,
}

impl PatternMessage {
    fn format(&self, inserts: &[String]) -> String {
        let a = inserts.first().map(String::as_str).unwrap_or("");
        match self {
            PatternMessage::MissingCloseCapture => {
                "Expected close capture character after variable name '}'".into()
            }
            PatternMessage::MissingOpenCapture => {
                "Missing preceding open capture character before variable name'{'".into()
            }
            PatternMessage::IllegalNestedCapture => "Not allowed to nest variable captures".into(),
            PatternMessage::IllegalCharacterAtStartOfCaptureDescriptor => {
                format!("Char '{a}' not allowed at start of captured variable name")
            }
            PatternMessage::IllegalCharacterInCaptureDescriptor => {
                format!("Char '{a}' is not allowed in a captured variable name")
            }
            PatternMessage::CannotHaveManyMultisegmentPathelements => {
                "Multiple '{*...}' or '**' pattern elements are not allowed".into()
            }
            PatternMessage::InvalidLocationForMultisegmentPathelement => {
                "'{*...}' or '**' pattern elements should be placed at the start or end of the pattern".into()
            }
            PatternMessage::MissingRegexConstraint => "Missing regex constraint on capture".into(),
            PatternMessage::IllegalDoubleCapture => {
                format!("Not allowed to capture '{a}' twice in the same pattern")
            }
            PatternMessage::RegexPatternSyntaxException => {
                "Exception occurred in regex pattern compilation".into()
            }
            PatternMessage::CaptureAllIsStandaloneConstruct => {
                "'{*...}' cannot be mixed with other path elements in the same path segment".into()
            }
        }
    }
}

/// Spring: `org.springframework.web.util.pattern.PatternParseException`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternParseException {
    position: usize,
    pattern: String,
    message_type: PatternMessage,
    inserts: Vec<String>,
}

impl PatternParseException {
    fn new(position: usize, pattern: &[char], message_type: PatternMessage) -> Self {
        Self::with(position, pattern, message_type, Vec::new())
    }

    fn with(
        position: usize,
        pattern: &[char],
        message_type: PatternMessage,
        inserts: Vec<String>,
    ) -> Self {
        PatternParseException {
            position,
            pattern: pattern.iter().collect(),
            message_type,
            inserts,
        }
    }

    /// Spring: `getPosition`.
    pub fn get_position(&self) -> usize {
        self.position
    }

    /// Spring: `getMessageType`.
    pub fn get_message_type(&self) -> PatternMessage {
        self.message_type
    }

    /// Spring: `getInserts`.
    pub fn get_inserts(&self) -> &[String] {
        &self.inserts
    }

    /// Spring: `toDetailedString` (pattern, caret line, message).
    pub fn to_detailed_string(&self) -> String {
        format!(
            "{}\n{}^\n{}",
            self.pattern,
            " ".repeat(self.position),
            self.message_type.format(&self.inserts)
        )
    }
}

impl fmt::Display for PatternParseException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message_type.format(&self.inserts))
    }
}

impl std::error::Error for PatternParseException {}

/// An error raised while matching (Spring throws `IllegalArgumentException` from `matches` when
/// a constraint regex declares capturing groups).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternMatchError(pub String);

impl fmt::Display for PatternMatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PatternMatchError {}

#[derive(Clone, Debug)]
enum Elem {
    Separator,
    Literal(String),
    Wildcard,
    SingleChar {
        text: Vec<char>,
        question_marks: i32,
    },
    WildcardSegments,
    CaptureSegments(String),
    CaptureVariable {
        name: String,
        constraint: Option<(Regex, String)>,
    },
    Regex {
        raw: String,
        regex: Regex,
        names: Vec<String>,
        wildcards: i32,
    },
}

impl Elem {
    fn is_literal(&self) -> bool {
        matches!(self, Elem::Separator | Elem::Literal(_))
    }

    fn normalized_length(&self) -> i32 {
        match self {
            Elem::Literal(t) => t.chars().count() as i32,
            Elem::SingleChar { text, .. } => text.len() as i32,
            Elem::Regex { raw, names, .. } => {
                let vars: usize = names.iter().map(|n| n.chars().count()).sum();
                (raw.chars().count() - vars - names.len()) as i32
            }
            _ => 1,
        }
    }

    fn capture_count(&self) -> i32 {
        match self {
            Elem::CaptureSegments(_) | Elem::CaptureVariable { .. } => 1,
            Elem::Regex { names, .. } => names.len() as i32,
            _ => 0,
        }
    }

    fn wildcard_count(&self) -> i32 {
        match self {
            Elem::Wildcard | Elem::WildcardSegments => 1,
            Elem::SingleChar { question_marks, .. } => *question_marks,
            Elem::Regex { wildcards, .. } => *wildcards,
            _ => 0,
        }
    }

    fn score(&self) -> i32 {
        match self {
            Elem::Wildcard => WILDCARD_WEIGHT,
            Elem::CaptureVariable { .. } => CAPTURE_VARIABLE_WEIGHT,
            Elem::Regex { .. } => {
                self.capture_count() * CAPTURE_VARIABLE_WEIGHT
                    + self.wildcard_count() * WILDCARD_WEIGHT
            }
            _ => 0,
        }
    }

    fn chars(&self, sep: char) -> String {
        match self {
            Elem::Separator => sep.to_string(),
            Elem::Literal(t) => t.clone(),
            Elem::Wildcard => "*".into(),
            Elem::SingleChar { text, .. } => text.iter().collect(),
            Elem::WildcardSegments => format!("{sep}**"),
            Elem::CaptureSegments(n) => format!("/{{*{n}}}"),
            Elem::CaptureVariable { name, constraint } => match constraint {
                Some((_, p)) => format!("{{{name}:{p}}}"),
                None => format!("{{{name}}}"),
            },
            Elem::Regex { raw, .. } => raw.clone(),
        }
    }

    fn describe(&self, sep: char) -> String {
        match self {
            Elem::Separator => format!("Separator({sep})"),
            Elem::Literal(t) => format!("Literal({t})"),
            Elem::Wildcard => "Wildcard(*)".into(),
            Elem::SingleChar { text, .. } => {
                format!("SingleCharWildcarded({})", text.iter().collect::<String>())
            }
            Elem::WildcardSegments => format!("WildcardSegments({sep}**)"),
            Elem::CaptureSegments(n) => format!("CaptureSegments(/{{*{n}}})"),
            Elem::CaptureVariable { .. } => format!("CaptureVariable({})", self.chars(sep)),
            Elem::Regex { raw, .. } => format!("Regex({raw})"),
        }
    }

    fn class_name(&self) -> &'static str {
        match self {
            Elem::Separator => "SeparatorPathElement",
            Elem::Literal(_) => "LiteralPathElement",
            Elem::Wildcard => "WildcardPathElement",
            Elem::SingleChar { .. } => "SingleCharWildcardedPathElement",
            Elem::WildcardSegments => "WildcardSegmentsPathElement",
            Elem::CaptureSegments(_) => "CaptureSegmentsPathElement",
            Elem::CaptureVariable { .. } => "CaptureVariablePathElement",
            Elem::Regex { .. } => "RegexPathElement",
        }
    }
}

/// Spring: `PathPattern.PathMatchInfo`: URI variables and matrix variables of a match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathMatchInfo {
    uri_variables: HashMap<String, String>,
    matrix_variables: HashMap<String, MultiValueMap>,
}

impl PathMatchInfo {
    /// Spring: `getUriVariables`.
    pub fn get_uri_variables(&self) -> &HashMap<String, String> {
        &self.uri_variables
    }

    /// Spring: `getMatrixVariables`.
    pub fn get_matrix_variables(&self) -> &HashMap<String, MultiValueMap> {
        &self.matrix_variables
    }
}

/// Spring: `PathPattern.PathRemainingMatchInfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRemainingMatchInfo {
    path_matched: PathContainer,
    path_remaining: PathContainer,
    info: PathMatchInfo,
}

impl PathRemainingMatchInfo {
    /// Spring: `getPathMatched`.
    pub fn get_path_matched(&self) -> &PathContainer {
        &self.path_matched
    }

    /// Spring: `getPathRemaining`.
    pub fn get_path_remaining(&self) -> &PathContainer {
        &self.path_remaining
    }

    /// Spring: `getUriVariables`.
    pub fn get_uri_variables(&self) -> &HashMap<String, String> {
        &self.info.uri_variables
    }

    /// Spring: `getMatrixVariables`.
    pub fn get_matrix_variables(&self) -> &HashMap<String, MultiValueMap> {
        &self.info.matrix_variables
    }
}

struct Ctx<'a> {
    elements: &'a [PathElement],
    len: usize,
    extracting: bool,
    determine_remaining: bool,
    remaining_index: usize,
    info: PathMatchInfo,
}

impl Ctx<'_> {
    fn is_separator(&self, i: usize) -> bool {
        self.elements[i].is_separator()
    }

    fn segment(&self, i: usize) -> Option<&str> {
        match self.elements.get(i) {
            Some(PathElement::Segment { value_to_match, .. }) => Some(value_to_match),
            _ => None,
        }
    }

    fn element_value(&self, i: usize) -> &str {
        if i < self.len {
            self.segment(i).unwrap_or("")
        } else {
            ""
        }
    }

    fn params(&self, i: usize) -> MultiValueMap {
        match self.elements.get(i) {
            Some(PathElement::Segment { parameters, .. }) => parameters.clone(),
            _ => MultiValueMap::new(),
        }
    }

    fn set(&mut self, key: &str, value: String, params: MultiValueMap) {
        self.info.uri_variables.insert(key.to_string(), value);
        if !params.is_empty() {
            self.info.matrix_variables.insert(key.to_string(), params);
        }
    }
}

/// A parsed path pattern. Spring: `org.springframework.web.util.pattern.PathPattern`.
#[derive(Clone)]
pub struct PathPattern {
    pattern: String,
    options: PathOptions,
    case_sensitive: bool,
    elems: Vec<Elem>,
    captured_variable_count: i32,
    normalized_length: i32,
    ends_with_separator_wildcard: bool,
    score: i32,
    catch_all: bool,
}

impl fmt::Debug for PathPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PathPattern({})", self.pattern)
    }
}

impl fmt::Display for PathPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.pattern)
    }
}

impl PartialEq for PathPattern {
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern
            && self.options.separator() == other.options.separator()
            && self.case_sensitive == other.case_sensitive
    }
}

impl Eq for PathPattern {}

impl PathPattern {
    fn new(pattern: String, parser: &PathPatternParser, elems: Vec<Elem>) -> Self {
        let mut p = PathPattern {
            pattern,
            options: parser.path_options,
            case_sensitive: parser.case_sensitive,
            elems,
            captured_variable_count: 0,
            normalized_length: 0,
            ends_with_separator_wildcard: false,
            score: 0,
            catch_all: false,
        };
        for (i, e) in p.elems.iter().enumerate() {
            p.captured_variable_count += e.capture_count();
            p.normalized_length += e.normalized_length();
            p.score += e.score();
            if matches!(e, Elem::CaptureSegments(_) | Elem::WildcardSegments) {
                p.catch_all = true;
            }
            if matches!(e, Elem::Separator)
                && matches!(p.elems.get(i + 1), Some(Elem::Wildcard))
                && i + 2 == p.elems.len()
            {
                p.ends_with_separator_wildcard = true;
            }
        }
        p
    }

    fn parser(&self) -> PathPatternParser {
        PathPatternParser {
            case_sensitive: self.case_sensitive,
            path_options: self.options,
        }
    }

    /// Spring: `getPatternString`.
    pub fn get_pattern_string(&self) -> &str {
        &self.pattern
    }

    /// Spring: `hasPatternSyntax`.
    pub fn has_pattern_syntax(&self) -> bool {
        self.score > 0 || self.catch_all || self.pattern.contains('?')
    }

    /// Spring: `isCatchAll` (contains `**` or `{*var}`).
    pub fn is_catch_all(&self) -> bool {
        self.catch_all
    }

    /// Spring: `getScore`.
    pub fn get_score(&self) -> i32 {
        self.score
    }

    /// Spring: `getNormalizedLength`.
    pub fn get_normalized_length(&self) -> i32 {
        self.normalized_length
    }

    /// Spring: `getCapturedVariableCount`.
    pub fn get_captured_variable_count(&self) -> i32 {
        self.captured_variable_count
    }

    /// Spring: `toChainString` (test support).
    pub fn to_chain_string(&self) -> String {
        let sep = self.options.separator();
        self.elems
            .iter()
            .map(|e| e.describe(sep))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Spring: `computePatternString` (test support).
    pub fn compute_pattern_string(&self) -> String {
        let sep = self.options.separator();
        self.elems.iter().map(|e| e.chars(sep)).collect()
    }

    /// The Spring class names of the element chain (test support for `PathPatternParserTests`).
    pub fn element_class_names(&self) -> Vec<&'static str> {
        self.elems.iter().map(Elem::class_name).collect()
    }

    fn head_is_catch_all(&self) -> bool {
        matches!(
            self.elems.first(),
            Some(Elem::WildcardSegments | Elem::CaptureSegments(_))
        )
    }

    /// Spring: `matches(PathContainer)`. A constraint regex with capturing groups never matches
    /// (Spring throws; use [`PathPattern::try_matches`] to see that error).
    pub fn matches(&self, path: &PathContainer) -> bool {
        self.try_matches(path).unwrap_or(false)
    }

    /// `matches` that reports Spring's `IllegalArgumentException` cases as errors.
    pub fn try_matches(&self, path: &PathContainer) -> Result<bool, PatternMatchError> {
        if self.elems.is_empty() {
            return Ok(path.elements().is_empty());
        }
        if path.elements().is_empty() && !self.head_is_catch_all() {
            return Ok(false);
        }
        let mut ctx = self.ctx(path, false);
        self.m(0, 0, &mut ctx)
    }

    /// Spring: `matchAndExtract`.
    pub fn match_and_extract(&self, path: &PathContainer) -> Option<PathMatchInfo> {
        self.try_match_and_extract(path).ok().flatten()
    }

    /// `matchAndExtract` that reports Spring's `IllegalArgumentException` cases as errors.
    pub fn try_match_and_extract(
        &self,
        path: &PathContainer,
    ) -> Result<Option<PathMatchInfo>, PatternMatchError> {
        if self.elems.is_empty() {
            let just_sep =
                path.value().len() == 1 && path.value().starts_with(self.options.separator());
            return Ok(if !path.elements().is_empty() && !just_sep {
                None
            } else {
                Some(PathMatchInfo::default())
            });
        }
        if path.elements().is_empty() && !self.head_is_catch_all() {
            return Ok(None);
        }
        let mut ctx = self.ctx(path, true);
        Ok(if self.m(0, 0, &mut ctx)? {
            Some(ctx.info)
        } else {
            None
        })
    }

    /// Spring: `matchStartOfPath`.
    pub fn match_start_of_path(&self, path: &PathContainer) -> Option<PathRemainingMatchInfo> {
        if self.elems.is_empty() {
            return Some(PathRemainingMatchInfo {
                path_matched: PathContainer::empty(),
                path_remaining: path.clone(),
                info: PathMatchInfo::default(),
            });
        }
        if path.elements().is_empty() {
            return None;
        }
        let mut ctx = self.ctx(path, true);
        ctx.determine_remaining = true;
        if !self.m(0, 0, &mut ctx).unwrap_or(false) {
            return None;
        }
        let (matched, remaining) = if ctx.remaining_index == path.elements().len() {
            (path.clone(), PathContainer::empty())
        } else {
            (
                path.sub_path_range(0, ctx.remaining_index),
                path.sub_path(ctx.remaining_index),
            )
        };
        Some(PathRemainingMatchInfo {
            path_matched: matched,
            path_remaining: remaining,
            info: ctx.info,
        })
    }

    /// Spring: `extractPathWithinPattern`.
    pub fn extract_path_within_pattern(&self, path: &PathContainer) -> PathContainer {
        let elements = path.elements();
        let count = elements.len();
        let mut start = 0;
        let mut first_non_literal = None;
        for (i, e) in self.elems.iter().enumerate() {
            if !e.is_literal() {
                first_non_literal = Some(i);
                break;
            }
            start += 1;
        }
        if first_non_literal.is_none() {
            return PathContainer::empty();
        }
        while start < count && elements[start].is_separator() {
            start += 1;
        }
        let mut end = count;
        while end > 0 && elements[end - 1].is_separator() {
            end -= 1;
        }
        let mut multiple = false;
        let mut i = start;
        while i + 1 < end {
            if elements[i].is_separator() && elements[i + 1].is_separator() {
                multiple = true;
                break;
            }
            i += 1;
        }
        if multiple {
            let mut sb = String::new();
            let mut i = start;
            while i < end {
                let e = &elements[i];
                i += 1;
                sb.push_str(&e.value());
                if e.is_separator() {
                    while i < end && elements[i].is_separator() {
                        i += 1;
                    }
                }
            }
            PathContainer::parse_path_with(&sb, self.options)
        } else if start >= end {
            PathContainer::empty()
        } else {
            path.sub_path_range(start, end)
        }
    }

    /// Spring: `combine`: combines a type-level and a method-level pattern
    /// (`/hotels` + `/{hotel}` = `/hotels/{hotel}`).
    pub fn combine(&self, other: &PathPattern) -> Result<PathPattern, String> {
        let parser = self.parser();
        if self.pattern.is_empty() {
            if other.pattern.is_empty() {
                return parser.parse("").map_err(|e| e.to_string());
            }
            return Ok(other.clone());
        }
        if other.pattern.is_empty() {
            return Ok(self.clone());
        }
        let sep = self.options.separator();
        if self.pattern != other.pattern
            && self.captured_variable_count == 0
            && self.matches(&PathContainer::parse_path(&other.pattern))
        {
            return Ok(other.clone());
        }
        if self.ends_with_separator_wildcard {
            let prefix = if self.pattern.len() > 2 {
                self.pattern[..self.pattern.len() - 2].to_string()
            } else {
                sep.to_string()
            };
            return parser
                .parse(&concat(&prefix, &other.pattern, sep))
                .map_err(|e| e.to_string());
        }
        if self.catch_all {
            return parser
                .parse(&concat(
                    &java_drop_last_units(&self.pattern, 3),
                    &other.pattern,
                    sep,
                ))
                .map_err(|e| e.to_string());
        }
        let first_star_dot = self.pattern.find("*.");
        let Some(first_star_dot) =
            first_star_dot.filter(|_| self.captured_variable_count == 0 && sep != '.')
        else {
            return parser
                .parse(&concat(&self.pattern, &other.pattern, sep))
                .map_err(|e| e.to_string());
        };
        let second_dot = other.pattern.find('.');
        let first_ext = &self.pattern[first_star_dot + 1..];
        let second_ext = match second_dot {
            Some(i) => &other.pattern[i..],
            None => "",
        };
        let first_wild = first_ext == ".*" || first_ext.is_empty();
        let second_wild = second_ext == ".*" || second_ext.is_empty();
        let cannot = || {
            format!(
                "Cannot combine patterns: {} and {}",
                self.pattern, other.pattern
            )
        };
        if !first_wild && !second_wild {
            return Err(cannot());
        }
        let first_path = &self.pattern[..self.pattern.rfind(sep).unwrap_or(0)];
        let second_path = &other.pattern[..other.pattern.rfind(sep).unwrap_or(0)];
        let fp = parser.parse(first_path).map_err(|e| e.to_string())?;
        if !fp.matches(&PathContainer::parse_path(second_path)) {
            return Err(cannot());
        }
        let second_file = match second_dot {
            Some(i) => &other.pattern[..i],
            None => &other.pattern,
        };
        let ext = if first_wild { second_ext } else { first_ext };
        parser
            .parse(&format!("{second_file}{ext}"))
            .map_err(|e| e.to_string())
    }

    /// Spring: `PathPattern.SPECIFICITY_COMPARATOR` (more specific first).
    pub fn specificity_cmp(a: &PathPattern, b: &PathPattern) -> Ordering {
        let catch = |p: &PathPattern| i32::from(p.catch_all);
        let by_len = |p: &PathPattern| -p.normalized_length;
        catch(a)
            .cmp(&catch(b))
            .then_with(|| {
                let x = if a.catch_all { by_len(a) } else { 0 };
                let y = if b.catch_all { by_len(b) } else { 0 };
                x.cmp(&y)
            })
            .then_with(|| a.score.cmp(&b.score))
            .then_with(|| by_len(a).cmp(&by_len(b)))
    }

    /// [`PathPattern::specificity_cmp`] with `None` last (Spring's `nullsLast`).
    pub fn specificity_cmp_opt(a: Option<&PathPattern>, b: Option<&PathPattern>) -> Ordering {
        match (a, b) {
            (None, None) => Ordering::Equal,
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (Some(a), Some(b)) => Self::specificity_cmp(a, b),
        }
    }

    fn ctx<'a>(&self, path: &'a PathContainer, extracting: bool) -> Ctx<'a> {
        Ctx {
            elements: path.elements(),
            len: path.elements().len(),
            extracting,
            determine_remaining: false,
            remaining_index: 0,
            info: PathMatchInfo::default(),
        }
    }

    fn lower(c: char) -> char {
        c.to_lowercase().next().unwrap_or(c)
    }

    fn eq_text(&self, a: &str, b: &str) -> bool {
        if self.case_sensitive {
            a == b
        } else {
            a.chars().count() == b.chars().count()
                && a.chars()
                    .zip(b.chars())
                    .all(|(x, y)| Self::lower(x) == Self::lower(y))
        }
    }

    /// Finishes an element that consumed up to `pi`: end of pattern or continue with `i + 1`.
    fn tail(&self, i: usize, pi: usize, ctx: &mut Ctx<'_>) -> Result<bool, PatternMatchError> {
        if i + 1 == self.elems.len() {
            if ctx.determine_remaining {
                ctx.remaining_index = pi;
                Ok(true)
            } else {
                Ok(pi == ctx.len)
            }
        } else {
            self.m(i + 1, pi, ctx)
        }
    }

    fn m(&self, i: usize, pi: usize, ctx: &mut Ctx<'_>) -> Result<bool, PatternMatchError> {
        let has_next = i + 1 < self.elems.len();
        match &self.elems[i] {
            Elem::Separator => {
                if pi < ctx.len && ctx.is_separator(pi) {
                    if !has_next {
                        if ctx.determine_remaining {
                            ctx.remaining_index = pi + 1;
                            return Ok(true);
                        }
                        return Ok(pi + 1 == ctx.len);
                    }
                    return self.m(i + 1, pi + 1, ctx);
                }
                Ok(false)
            }
            Elem::Literal(text) => {
                if pi >= ctx.len {
                    return Ok(false);
                }
                let Some(v) = ctx.segment(pi) else {
                    return Ok(false);
                };
                if !self.eq_text(text, v) {
                    return Ok(false);
                }
                self.tail(i, pi + 1, ctx)
            }
            Elem::Wildcard => {
                let mut data: Option<bool> = None;
                let mut pi = pi;
                if pi < ctx.len {
                    let Some(v) = ctx.segment(pi) else {
                        return Ok(false);
                    };
                    data = Some(!v.is_empty());
                    pi += 1;
                }
                if !has_next {
                    if ctx.determine_remaining {
                        ctx.remaining_index = pi;
                        return Ok(true);
                    }
                    return Ok(pi == ctx.len);
                }
                if data != Some(true) {
                    return Ok(false);
                }
                self.m(i + 1, pi, ctx)
            }
            Elem::SingleChar { text, .. } => {
                if pi >= ctx.len {
                    return Ok(false);
                }
                let Some(v) = ctx.segment(pi) else {
                    return Ok(false);
                };
                let value: Vec<char> = v.chars().collect();
                if value.len() != text.len() {
                    return Ok(false);
                }
                for (ch, vc) in text.iter().zip(value.iter()) {
                    if *ch == '?' || ch == vc {
                        continue;
                    }
                    if self.case_sensitive || *ch != Self::lower(*vc) {
                        return Ok(false);
                    }
                }
                self.tail(i, pi + 1, ctx)
            }
            Elem::WildcardSegments => {
                if pi == 0 && has_next {
                    let mut end = pi;
                    while end < ctx.len {
                        if self.m(i + 1, end, ctx)? {
                            return Ok(true);
                        }
                        end += 1;
                    }
                    return Ok(false);
                } else if pi < ctx.len && !ctx.is_separator(pi) {
                    return Ok(false);
                }
                if ctx.determine_remaining {
                    ctx.remaining_index = ctx.len;
                }
                Ok(true)
            }
            Elem::CaptureSegments(name) => {
                if pi == 0 && has_next {
                    let mut end = pi;
                    while end < ctx.len {
                        if self.m(i + 1, end, ctx)? {
                            Self::collect(name, ctx, pi, end);
                            return Ok(true);
                        }
                        end += 1;
                    }
                    return Ok(false);
                } else if pi < ctx.len && !ctx.is_separator(pi) {
                    return Ok(false);
                }
                if ctx.determine_remaining {
                    ctx.remaining_index = ctx.len;
                }
                let len = ctx.len;
                Self::collect(name, ctx, pi, len);
                Ok(true)
            }
            Elem::CaptureVariable { name, constraint } => {
                if pi >= ctx.len {
                    return Ok(false);
                }
                let candidate = ctx.element_value(pi).to_string();
                if candidate.is_empty() {
                    return Ok(false);
                }
                if let Some((re, raw)) = constraint {
                    if re.captures_len() > 1 {
                        return Err(PatternMatchError(format!(
                            "No capture groups allowed in the constraint regex: {raw}"
                        )));
                    }
                    if !re.is_match(&candidate) {
                        return Ok(false);
                    }
                }
                let matched = self.tail(i, pi + 1, ctx)?;
                if matched && ctx.extracting {
                    let params = ctx.params(pi);
                    ctx.set(name, candidate, params);
                }
                Ok(matched)
            }
            Elem::Regex { regex, names, .. } => {
                let text = ctx.element_value(pi).to_string();
                let caps = regex.captures(&text);
                let mut matched = caps.is_some();
                if matched {
                    if !has_next {
                        let ok_text = names.is_empty() || !text.is_empty();
                        if ctx.determine_remaining && ok_text {
                            ctx.remaining_index = pi + 1;
                            matched = true;
                        } else {
                            matched = pi + 1 >= ctx.len && ok_text;
                        }
                    } else {
                        matched = self.m(i + 1, pi + 1, ctx)?;
                    }
                }
                if matched && ctx.extracting {
                    let caps = caps.expect("matched");
                    let groups = caps.len() - 1;
                    if names.len() != groups {
                        return Err(PatternMatchError(format!(
                            "The number of capturing groups in the pattern segment {} does not match the number of URI template variables it defines, which can occur if capturing groups are used in a URI template regex. Use non-capturing groups instead.",
                            regex.as_str()
                        )));
                    }
                    for g in 1..=groups {
                        let value = caps.get(g).map_or("", |m| m.as_str()).to_string();
                        let params = if g == names.len() {
                            ctx.params(pi)
                        } else {
                            MultiValueMap::new()
                        };
                        ctx.set(&names[g - 1], value, params);
                    }
                }
                Ok(matched)
            }
        }
    }

    fn collect(name: &str, ctx: &mut Ctx<'_>, from: usize, to: usize) {
        if !ctx.extracting {
            return;
        }
        let mut params = MultiValueMap::new();
        let mut s = String::new();
        for e in &ctx.elements[from..to] {
            match e {
                PathElement::Segment {
                    value_to_match,
                    parameters,
                    ..
                } => {
                    params.add_all(parameters);
                    s.push_str(value_to_match);
                }
                other => s.push_str(&other.value()),
            }
        }
        ctx.set(name, s, params);
    }
}

impl PartialOrd for PathPattern {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PathPattern {
    /// Spring: `PathPattern#compareTo` (specificity, then pattern string).
    fn cmp(&self, other: &Self) -> Ordering {
        PathPattern::specificity_cmp(self, other).then_with(|| self.pattern.cmp(&other.pattern))
    }
}

fn concat(p1: &str, p2: &str, sep: char) -> String {
    let e1 = p1.ends_with(sep);
    let s2 = p2.starts_with(sep);
    if e1 && s2 {
        format!("{p1}{}", &p2[sep.len_utf8()..])
    } else if e1 || s2 {
        format!("{p1}{p2}")
    } else {
        format!("{p1}{sep}{p2}")
    }
}

/// Parses URI path patterns. Spring: `org.springframework.web.util.pattern.PathPatternParser`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathPatternParser {
    case_sensitive: bool,
    path_options: PathOptions,
}

impl Default for PathPatternParser {
    fn default() -> Self {
        PathPatternParser {
            case_sensitive: true,
            path_options: PathOptions::HTTP_PATH,
        }
    }
}

impl PathPatternParser {
    /// Spring: `new PathPatternParser()` (case sensitive, HTTP path options).
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setCaseSensitive`.
    pub fn set_case_sensitive(&mut self, v: bool) {
        self.case_sensitive = v;
    }

    /// Spring: `isCaseSensitive`.
    pub fn is_case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Spring: `setPathOptions`.
    pub fn set_path_options(&mut self, o: PathOptions) {
        self.path_options = o;
    }

    /// Spring: `getPathOptions`.
    pub fn get_path_options(&self) -> PathOptions {
        self.path_options
    }

    /// Spring: `initFullPathPattern` (prepends `/` to a non-empty pattern without one).
    pub fn init_full_path_pattern(&self, pattern: &str) -> String {
        if !pattern.is_empty() && !pattern.starts_with('/') {
            format!("/{pattern}")
        } else {
            pattern.to_string()
        }
    }

    /// Spring: `parse`.
    pub fn parse(&self, pattern: &str) -> Result<PathPattern, PatternParseException> {
        let elems = Internal::new(self, pattern).parse()?;
        Ok(PathPattern::new(pattern.to_string(), self, elems))
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn is_ident_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Spring: `InternalPathPatternParser`.
struct Internal<'p> {
    parser: &'p PathPatternParser,
    data: Vec<char>,
    pos: usize,
    single_char_wildcards: i32,
    wildcard: bool,
    capture_segments_variable: bool,
    inside_capture: bool,
    capture_count: usize,
    element_start: Option<usize>,
    capture_start: Option<usize>,
    has_multi_segment: bool,
    captured_names: Vec<String>,
    elems: Vec<Elem>,
}

impl<'p> Internal<'p> {
    fn new(parser: &'p PathPatternParser, pattern: &str) -> Self {
        Internal {
            parser,
            data: pattern.chars().collect(),
            pos: 0,
            single_char_wildcards: 0,
            wildcard: false,
            capture_segments_variable: false,
            inside_capture: false,
            capture_count: 0,
            element_start: None,
            capture_start: None,
            has_multi_segment: false,
            captured_names: Vec::new(),
            elems: Vec::new(),
        }
    }

    fn err(&self, pos: usize, m: PatternMessage) -> PatternParseException {
        PatternParseException::new(pos, &self.data, m)
    }

    fn err_with(&self, pos: usize, m: PatternMessage, insert: String) -> PatternParseException {
        PatternParseException::with(pos, &self.data, m, vec![insert])
    }

    fn parse(mut self) -> Result<Vec<Elem>, PatternParseException> {
        let sep = self.parser.path_options.separator();
        let len = self.data.len();
        while self.pos < len {
            let ch = self.data[self.pos];
            if ch == sep {
                if self.element_start.is_some() {
                    let e = self.create_element()?;
                    self.push(e)?;
                }
                self.push(Elem::Separator)?;
            } else {
                if self.element_start.is_none() {
                    self.element_start = Some(self.pos);
                }
                if ch == '?' {
                    self.single_char_wildcards += 1;
                } else if ch == '{' {
                    if self.inside_capture {
                        return Err(self.err(self.pos, PatternMessage::IllegalNestedCapture));
                    }
                    self.inside_capture = true;
                    self.capture_start = Some(self.pos);
                } else if ch == '}' {
                    if !self.inside_capture {
                        return Err(self.err(self.pos, PatternMessage::MissingOpenCapture));
                    }
                    self.inside_capture = false;
                    self.capture_count += 1;
                } else if ch == ':' {
                    if self.inside_capture && !self.capture_segments_variable {
                        self.skip_capture_regex()?;
                        self.inside_capture = false;
                        self.capture_count += 1;
                    }
                } else if self.is_double_wildcard(sep) {
                    self.check_valid_multiple_segments(self.pos, self.pos + 1)?;
                    self.push(Elem::WildcardSegments)?;
                    self.has_multi_segment = true;
                    self.pos += 1;
                } else if ch == '*' {
                    if self.inside_capture && self.capture_start == Some(self.pos.wrapping_sub(1)) {
                        self.capture_segments_variable = true;
                    }
                    self.wildcard = true;
                }
                if self.inside_capture {
                    let cs = self.capture_start.unwrap_or(0);
                    let first = cs + 1 + usize::from(self.capture_segments_variable);
                    if first == self.pos && !is_ident_start(ch) {
                        return Err(self.err_with(
                            self.pos,
                            PatternMessage::IllegalCharacterAtStartOfCaptureDescriptor,
                            ch.to_string(),
                        ));
                    } else if self.pos > first && !is_ident_part(ch) && ch != '-' {
                        return Err(self.err_with(
                            self.pos,
                            PatternMessage::IllegalCharacterInCaptureDescriptor,
                            ch.to_string(),
                        ));
                    }
                }
            }
            self.pos += 1;
        }
        if self.element_start.is_some() {
            let e = self.create_element()?;
            self.push(e)?;
        }
        Ok(self.elems)
    }

    fn skip_capture_regex(&mut self) -> Result<(), PatternParseException> {
        self.pos += 1;
        let regex_start = self.pos;
        let mut depth = 0;
        let mut prev_backslash = false;
        let sep = self.parser.path_options.separator();
        while self.pos < self.data.len() {
            let ch = self.data[self.pos];
            if ch == '\\' && !prev_backslash {
                self.pos += 1;
                prev_backslash = true;
                continue;
            }
            if ch == '{' && !prev_backslash {
                depth += 1;
            } else if ch == '}' && !prev_backslash {
                if depth == 0 {
                    if regex_start == self.pos {
                        return Err(self.err(regex_start, PatternMessage::MissingRegexConstraint));
                    }
                    return Ok(());
                }
                depth -= 1;
            }
            if ch == sep && !prev_backslash {
                return Err(self.err(self.pos, PatternMessage::MissingCloseCapture));
            }
            self.pos += 1;
            prev_backslash = false;
        }
        Err(self.err(self.pos - 1, PatternMessage::MissingCloseCapture))
    }

    fn is_double_wildcard(&self, sep: char) -> bool {
        let len = self.data.len();
        if self.pos + 1 >= len {
            return false;
        }
        if self.data[self.pos] != '*' || self.data[self.pos + 1] != '*' {
            return false;
        }
        if self.pos >= 1 && self.data[self.pos - 1] != sep {
            return false;
        }
        if self.pos + 2 < len && self.data[self.pos + 2] != sep {
            return false;
        }
        true
    }

    fn check_valid_multiple_segments(
        &self,
        start: usize,
        end: usize,
    ) -> Result<(), PatternParseException> {
        if self.has_multi_segment {
            return Err(self.err(
                self.pos,
                PatternMessage::CannotHaveManyMultisegmentPathelements,
            ));
        }
        if start > 1 && end + 1 != self.data.len() {
            return Err(self.err(
                self.pos,
                PatternMessage::InvalidLocationForMultisegmentPathelement,
            ));
        }
        Ok(())
    }

    fn push(&mut self, e: Elem) -> Result<(), PatternParseException> {
        if matches!(e, Elem::CaptureSegments(_) | Elem::WildcardSegments) {
            match self.elems.last() {
                None => {}
                Some(Elem::Separator) => {
                    self.elems.pop();
                }
                Some(_) => {
                    return Err(self.err(
                        self.pos,
                        PatternMessage::InvalidLocationForMultisegmentPathelement,
                    ));
                }
            }
        }
        self.elems.push(e);
        self.reset();
        Ok(())
    }

    fn reset(&mut self) {
        self.element_start = None;
        self.single_char_wildcards = 0;
        self.inside_capture = false;
        self.capture_count = 0;
        self.wildcard = false;
        self.capture_segments_variable = false;
        self.capture_start = None;
    }

    fn element_text(&self) -> String {
        let start = self.element_start.unwrap_or(self.pos);
        self.data[start..self.pos].iter().collect()
    }

    fn compile(&self, src: &str) -> Result<Regex, regex::Error> {
        let flags = if self.parser.case_sensitive {
            "(?s)"
        } else {
            "(?si)"
        };
        Regex::new(&format!(r"{flags}\A(?:{src})\z"))
    }

    fn record(&mut self, pos: usize, name: &str) -> Result<(), PatternParseException> {
        if self.captured_names.iter().any(|n| n == name) {
            return Err(self.err_with(pos, PatternMessage::IllegalDoubleCapture, name.to_string()));
        }
        self.captured_names.push(name.to_string());
        Ok(())
    }

    fn create_element(&mut self) -> Result<Elem, PatternParseException> {
        if self.inside_capture {
            return Err(self.err(self.pos, PatternMessage::MissingCloseCapture));
        }
        let start = self.element_start.unwrap_or(self.pos);
        let text = self.element_text();
        if self.capture_count > 0 {
            if self.capture_count == 1
                && Some(start) == self.capture_start
                && self.data[self.pos - 1] == '}'
            {
                if self.capture_segments_variable {
                    self.check_valid_multiple_segments(start, self.pos - 1)?;
                    self.has_multi_segment = true;
                    let chars: Vec<char> = text.chars().collect();
                    let name: String = chars[2..chars.len() - 1].iter().collect();
                    return Ok(Elem::CaptureSegments(name));
                }
                let chars: Vec<char> = text.chars().collect();
                let (name, constraint) = match chars.iter().position(|c| *c == ':') {
                    None => (chars[1..chars.len() - 1].iter().collect::<String>(), None),
                    Some(colon) => {
                        let name: String = chars[1..colon].iter().collect();
                        let raw: String = chars[colon + 1..chars.len() - 1].iter().collect();
                        let re = self.compile(&raw).map_err(|_| {
                            self.err(
                                start + colon + 1,
                                PatternMessage::RegexPatternSyntaxException,
                            )
                        })?;
                        (name, Some((re, raw)))
                    }
                };
                self.record(start, &name)?;
                return Ok(Elem::CaptureVariable { name, constraint });
            }
            if self.capture_segments_variable {
                return Err(self.err(start, PatternMessage::CaptureAllIsStandaloneConstruct));
            }
            return self.regex_element(start, &text);
        }
        if self.wildcard {
            if self.pos - 1 == start {
                return Ok(Elem::Wildcard);
            }
            return self.regex_element(start, &text);
        }
        if self.single_char_wildcards != 0 {
            let chars: Vec<char> = if self.parser.case_sensitive {
                text.chars().collect()
            } else {
                text.chars().map(PathPattern::lower).collect()
            };
            return Ok(Elem::SingleChar {
                text: chars,
                question_marks: self.single_char_wildcards,
            });
        }
        Ok(Elem::Literal(text))
    }

    /// Spring: `RegexPathElement#buildPattern`.
    fn regex_element(&mut self, start: usize, text: &str) -> Result<Elem, PatternParseException> {
        static GLOB: OnceLock<Regex> = OnceLock::new();
        let glob = GLOB.get_or_init(|| {
            Regex::new(r"\?|\*|\{((?:\{[^/]+?\}|[^/{}]|\\[{}])+?)\}").expect("glob regex")
        });
        let mut out = String::new();
        let mut names: Vec<String> = Vec::new();
        let mut wildcards = 0;
        let mut end = 0;
        for caps in glob.captures_iter(text) {
            let m = caps.get(0).expect("group 0");
            out.push_str(&regex::escape(&text[end..m.start()]));
            let s = m.as_str();
            if s == "?" {
                out.push('.');
            } else if s == "*" {
                out.push_str(".*");
                if m.start() < 1 || !text[..m.start()].ends_with('.') {
                    wildcards += 1;
                }
            } else {
                let (name, part) = match s.find(':') {
                    None => (
                        caps.get(1).map_or("", |g| g.as_str()).to_string(),
                        "(.*)".to_string(),
                    ),
                    Some(c) => (s[1..c].to_string(), format!("({})", &s[c + 1..s.len() - 1])),
                };
                if names.contains(&name) {
                    return Err(self.err_with(start, PatternMessage::IllegalDoubleCapture, name));
                }
                out.push_str(&part);
                names.push(name);
            }
            end = m.end();
        }
        out.push_str(&regex::escape(&text[end..]));
        let regex = self
            .compile(&out)
            .map_err(|_| self.err(start, PatternMessage::RegexPatternSyntaxException))?;
        for n in &names {
            self.record(start, n)?;
        }
        Ok(Elem::Regex {
            raw: text.to_string(),
            regex,
            names,
            wildcards,
        })
    }
}

/// Java's `s.substring(0, s.length() - n)`: drops `n` UTF-16 code units (not bytes) from the
/// end. A cut inside a surrogate pair drops the whole character (Java would keep a lone
/// surrogate, which a Rust string cannot hold).
fn java_drop_last_units(s: &str, n: usize) -> String {
    let total: usize = s.chars().map(char::len_utf16).sum();
    let keep = total.saturating_sub(n);
    let mut units = 0;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        units += c.len_utf16();
        if units > keep {
            break;
        }
        out.push(c);
    }
    out
}
