//! Spring Data Commons PartTree: parse repository method names against the domain model.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Asc,
    Desc,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IgnoreCase {
    Never,
    Always,
    WhenPossible,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Select,
    Count,
    Exists,
    Delete,
}

macro_rules! operators {
    ($($variant:ident : $arity:literal => [$($suffix:literal),*]),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Operator { $($variant),+ }
        impl Operator {
            pub const fn argument_count(self) -> usize {
                match self { $(Self::$variant => $arity),+ }
            }
            const SUFFIXES: &'static [(Self, &'static [&'static str])] = &[
                $((Self::$variant, &[$($suffix),*])),+
            ];
        }
    };
}

// Preserve Part.Type.ALL precedence, which is not declaration order.
operators! {
    IsNotNull: 0 => ["IsNotNull", "NotNull"],
    IsNull: 0 => ["IsNull", "Null"],
    Between: 2 => ["IsBetween", "Between"],
    LessThan: 1 => ["IsLessThan", "LessThan"],
    LessThanEqual: 1 => ["IsLessThanEqual", "LessThanEqual"],
    GreaterThan: 1 => ["IsGreaterThan", "GreaterThan"],
    GreaterThanEqual: 1 => ["IsGreaterThanEqual", "GreaterThanEqual"],
    Before: 1 => ["IsBefore", "Before"],
    After: 1 => ["IsAfter", "After"],
    NotLike: 1 => ["IsNotLike", "NotLike"],
    Like: 1 => ["IsLike", "Like"],
    StartingWith: 1 => ["IsStartingWith", "StartingWith", "StartsWith"],
    EndingWith: 1 => ["IsEndingWith", "EndingWith", "EndsWith"],
    IsNotEmpty: 0 => ["IsNotEmpty", "NotEmpty"],
    IsEmpty: 0 => ["IsEmpty", "Empty"],
    NotContaining: 1 => ["IsNotContaining", "NotContaining", "NotContains"],
    Containing: 1 => ["IsContaining", "Containing", "Contains"],
    NotIn: 1 => ["IsNotIn", "NotIn"],
    In: 1 => ["IsIn", "In"],
    Near: 1 => ["IsNear", "Near"],
    Within: 1 => ["IsWithin", "Within"],
    Regex: 1 => ["MatchesRegex", "Matches", "Regex"],
    Exists: 0 => ["Exists"],
    True: 0 => ["IsTrue", "True"],
    False: 0 => ["IsFalse", "False"],
    Not: 1 => ["IsNot", "Not"],
    Equals: 1 => ["Is", "Equals"],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    /// A resolved, case-sensitive Java property path. Dots separate segments.
    pub property: String,
    pub operator: Operator,
    pub ignore_case: IgnoreCase,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Order {
    pub property: String,
    pub direction: Direction,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PartTree {
    pub kind: Kind,
    pub distinct: bool,
    pub limit: Option<u32>,
    /// The disjunction of conjunctions, preserving method argument order.
    pub groups: Vec<Vec<Part>>,
    pub sort: Vec<Order>,
}

#[derive(Debug)]
pub struct Error(String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

impl PartTree {
    /// `properties` is the generated model, including nested paths visible to Spring Data.
    /// Parsing is separate from deciding which operators can be executed by a store.
    pub fn parse(method: &str, properties: &[&str]) -> Result<Self, Error> {
        let method = method.split_once('-').map_or(method, |(head, _)| head);
        if method.len() > 1024 {
            return Err(Error("PartTree method exceeds 1024 bytes".into()));
        }
        let (kind, subject, predicate) = subject(method);
        let distinct = subject.contains("Distinct");
        let limit = if kind == Kind::Select {
            parse_limit(subject)?
        } else {
            None
        };
        let all_case = remove_flag(predicate, &["AllIgnoreCase", "AllIgnoringCase"]);
        let ignore_case = if all_case.is_some() {
            IgnoreCase::WhenPossible
        } else {
            IgnoreCase::Never
        };
        let predicate = all_case.as_deref().unwrap_or(predicate);
        let clauses = split_keyword(predicate, "OrderBy");
        if clauses.len() > 2 {
            return Err(Error(
                "OrderBy must not be used twice in a method name".into(),
            ));
        }
        let mut groups = Vec::new();
        for group in split_keyword(clauses[0], "Or")
            .into_iter()
            .filter(|s| !s.is_empty())
        {
            let mut parts = Vec::new();
            for part in split_keyword(group, "And")
                .into_iter()
                .filter(|s| !s.is_empty())
            {
                let specific = remove_flag(part, &["IgnoreCase", "IgnoringCase"]);
                let case = if specific.is_some() {
                    IgnoreCase::Always
                } else {
                    ignore_case
                };
                let part = specific.as_deref().unwrap_or(part);
                let (operator, path) = Operator::SUFFIXES
                    .iter()
                    .find_map(|(op, suffices)| {
                        suffices.iter().find_map(|suffix| {
                            part.strip_suffix(suffix)
                                .filter(|s| !s.is_empty())
                                .map(|s| (*op, s))
                        })
                    })
                    .unwrap_or((Operator::Equals, part));
                parts.push(Part {
                    property: resolve_path(path, properties)?,
                    operator,
                    ignore_case: case,
                });
            }
            groups.push(parts);
        }
        let sort = clauses
            .get(1)
            .map(|clause| parse_sort(clause, properties))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            kind,
            distinct,
            limit,
            groups,
            sort,
        })
    }
    pub fn is_limiting(&self) -> bool {
        self.limit.is_some()
    }
    pub fn argument_count(&self) -> usize {
        self.groups
            .iter()
            .flatten()
            .map(|part| part.operator.argument_count())
            .sum()
    }
}

fn subject(method: &str) -> (Kind, &str, &str) {
    let prefixes = [
        (
            Kind::Select,
            &["find", "read", "get", "query", "search", "stream"][..],
        ),
        (Kind::Count, &["count"][..]),
        (Kind::Exists, &["exists"][..]),
        (Kind::Delete, &["delete", "remove"][..]),
    ];
    for (kind, prefixes) in prefixes {
        for prefix in prefixes {
            if let Some(rest) = method.strip_prefix(prefix)
                && let Some((subject, predicate)) = rest.split_once("By")
                && (subject.is_empty() || subject.starts_with(char::is_uppercase))
            {
                return (kind, subject, predicate);
            }
        }
    }
    (Kind::Select, "", method)
}

fn parse_limit(subject: &str) -> Result<Option<u32>, Error> {
    let subject = subject.strip_prefix("Distinct").unwrap_or(subject);
    let Some(rest) = subject
        .strip_prefix("Top")
        .or_else(|| subject.strip_prefix("First"))
    else {
        return Ok(None);
    };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if !rest[digits..].is_empty() && !rest[digits..].starts_with(char::is_uppercase) {
        return Ok(None);
    }
    if digits == 0 {
        return Ok(Some(1));
    }
    rest[..digits]
        .parse::<i32>()
        .map(|limit| Some(limit as u32))
        .map_err(|_| Error("PartTree result limit is out of range".into()))
}

fn split_keyword<'a>(source: &'a str, word: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (pos, _) in source.match_indices(word) {
        let after = pos + word.len();
        if source[after..].starts_with(|c: char| c.is_uppercase() || !c.is_ascii()) {
            parts.push(&source[start..pos]);
            start = after;
        }
    }
    parts.push(&source[start..]);
    parts
}

fn remove_flag(source: &str, flags: &[&str]) -> Option<String> {
    let (pos, flag) = flags
        .iter()
        .filter_map(|flag| source.find(flag).map(|pos| (pos, flag)))
        .min_by_key(|&(pos, _)| pos)?;
    Some(format!("{}{}", &source[..pos], &source[pos + flag.len()..]))
}

fn matches_property(source: &str, property: &str) -> bool {
    if source == property {
        return true;
    }
    let mut chars = source.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    // PropertyPath tries JavaBeans uncapitalization, then Spring's uncapitalize fallback.
    let mut lowered: String = first.to_lowercase().collect();
    lowered.push_str(chars.as_str());
    lowered == property
}

fn match_path(source: &str, mut path: std::str::Split<'_, char>) -> Option<Vec<usize>> {
    let property = path.next()?;
    if path.clone().next().is_none() {
        return matches_property(source, property).then(|| vec![source.len()]);
    }
    // PropertyPath first tries complete names, then splits CamelCase right-to-left.
    for (cut, ch) in source.char_indices().rev() {
        if cut == 0 {
            break;
        }
        if ch == '_' || ch == '.' || ch.is_uppercase() {
            let delimiter = ch == '_' || ch == '.';
            let next = cut + usize::from(delimiter);
            if matches_property(&source[..cut], property)
                && let Some(tail) = match_path(&source[next..], path.clone())
            {
                let mut rank = vec![cut];
                rank.extend(tail);
                return Some(rank);
            }
        }
    }
    None
}

fn resolve_path(source: &str, properties: &[&str]) -> Result<String, Error> {
    // Underscores force traversal (except leading underscores in property names).
    // Prefer the candidate with the longest first component, then longest next, etc.
    properties
        .iter()
        .filter_map(|&path| {
            let segments = path.split('.');
            if segments.clone().any(str::is_empty) {
                return None;
            }
            match_path(source, segments).map(|rank| (rank, path))
        })
        .max_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| (a.1 == source).cmp(&(b.1 == source)))
        })
        .map(|(_, path)| path.to_owned())
        .ok_or_else(|| Error(format!("unknown PartTree property {source}")))
}

fn parse_sort(source: &str, properties: &[&str]) -> Result<Vec<Order>, Error> {
    let mut start = 0;
    let mut fragments = Vec::new();
    for (index, c) in source.char_indices() {
        if c.is_uppercase()
            && (source[start..index].ends_with("Asc") || source[start..index].ends_with("Desc"))
        {
            fragments.push(&source[start..index]);
            start = index;
        }
    }
    fragments.push(&source[start..]);
    fragments
        .into_iter()
        .map(|fragment| {
            if ["Asc", "Desc"].contains(&fragment) {
                return Err(Error("OrderBy needs a property before direction".into()));
            }
            let (name, direction) = if let Some(property) = fragment.strip_suffix("Desc") {
                (property, Direction::Desc)
            } else {
                (
                    fragment.strip_suffix("Asc").unwrap_or(fragment),
                    Direction::Asc,
                )
            };
            Ok(Order {
                property: resolve_path(name, properties)?,
                direction,
            })
        })
        .collect()
}
