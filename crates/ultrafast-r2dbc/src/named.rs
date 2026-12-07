//! Spring: `org.springframework.r2dbc.core.NamedParameterUtils` / `ParsedSql` /
//! `PreparedOperation` / `BindParameterSource`.

use std::collections::{BTreeMap, HashSet};

use ultrafast_jdbc::{DataAccessError, SqlValue};

use crate::binding::{BindMarker, BindMarkers, BindMarkersFactory, BindTarget};
use crate::parameter::{ParamValue, Parameter};

const START_SKIP: [&str; 5] = ["'", "\"", "--", "/*", "`"];
const STOP_SKIP: [&str; 5] = ["'", "\"", "\n", "*/", "`"];
const PARAMETER_SEPARATORS: &str = "\"':&,;()|=+-*%/\\<>^";

fn is_parameter_separator(c: char) -> bool {
    ((c as u32) < 128 && PARAMETER_SEPARATORS.contains(c)) || c.is_whitespace()
}

/// Spring: `ParsedSql`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSql {
    original_sql: String,
    parameter_names: Vec<String>,
    parameter_indexes: Vec<(usize, usize)>,
    named_parameter_count: usize,
    total_parameter_count: usize,
}

impl ParsedSql {
    /// The SQL with `\:` escapes removed.
    pub fn original_sql(&self) -> &str {
        &self.original_sql
    }
    /// Names in order of occurrence (with repeats).
    pub fn parameter_names(&self) -> &[String] {
        &self.parameter_names
    }
    /// Distinct named parameters.
    pub fn named_parameter_count(&self) -> usize {
        self.named_parameter_count
    }
    /// All parameter occurrences.
    pub fn total_parameter_count(&self) -> usize {
        self.total_parameter_count
    }
}

fn skip_comments_and_quotes(st: &[char], position: usize) -> usize {
    for (i, start) in START_SKIP.iter().enumerate() {
        let sc: Vec<char> = start.chars().collect();
        if st[position] != sc[0] {
            continue;
        }
        if !sc
            .iter()
            .enumerate()
            .skip(1)
            .all(|(j, c)| st.get(position + j) == Some(c))
        {
            continue;
        }
        let stop: Vec<char> = STOP_SKIP[i].chars().collect();
        let mut m = position + sc.len();
        while m < st.len() {
            if st[m] == stop[0] {
                let mut end_match = true;
                for (n, c) in stop.iter().enumerate().skip(1) {
                    if m + n >= st.len() {
                        return st.len();
                    }
                    if st[m + n] != *c {
                        end_match = false;
                        break;
                    }
                }
                if end_match {
                    return m + stop.len();
                }
            }
            m += 1;
        }
        return st.len();
    }
    position
}

/// Spring: `NamedParameterUtils.parseSqlStatement`.
pub fn parse_sql_statement(sql: &str) -> Result<ParsedSql, DataAccessError> {
    let st: Vec<char> = sql.chars().collect();
    let mut sql_to_use = st.clone();
    let mut seen: HashSet<String> = HashSet::new();
    let mut params: Vec<(String, usize, usize)> = Vec::new();
    let (mut named, mut total, mut escapes) = (0usize, 0usize, 0usize);
    let mut i = 0usize;
    let substr = |a: usize, b: usize| st[a..b].iter().collect::<String>();
    while i < st.len() {
        while i < st.len() {
            let skip = skip_comments_and_quotes(&st, i);
            if i == skip {
                break;
            }
            i = skip;
        }
        if i >= st.len() {
            break;
        }
        let c = st[i];
        if c == ':' || c == '&' {
            let mut j = i + 1;
            if c == ':' && j < st.len() && st[j] == ':' {
                i += 2;
                continue;
            }
            if c == ':' && j < st.len() && st[j] == '{' {
                while st[j] != '}' {
                    j += 1;
                    if j >= st.len() {
                        return Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                            "Non-terminated named parameter declaration at position {i} in \
                             statement: {sql}"
                        )));
                    }
                    if st[j] == ':' || st[j] == '{' {
                        return Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                            "Parameter name contains invalid character '{}' at position {i} in \
                             statement: {sql}",
                            st[j]
                        )));
                    }
                }
                if j - i > 2 {
                    let p = substr(i + 2, j);
                    if seen.insert(p.clone()) {
                        named += 1;
                    }
                    params.push((p, i - escapes, j + 1 - escapes));
                    total += 1;
                }
                j += 1;
            } else {
                let mut in_brackets = false;
                while j < st.len() {
                    let c2 = st[j];
                    if is_parameter_separator(c2) {
                        break;
                    }
                    if c2 == '[' {
                        in_brackets = true;
                    } else if c2 == ']' {
                        if !in_brackets {
                            break;
                        }
                        in_brackets = false;
                    }
                    j += 1;
                }
                if j - i > 1 {
                    let p = substr(i + 1, j);
                    if seen.insert(p.clone()) {
                        named += 1;
                    }
                    params.push((p, i - escapes, j - escapes));
                    total += 1;
                }
            }
            i = j - 1;
        } else if c == '\\' && i + 1 < st.len() && st[i + 1] == ':' {
            sql_to_use.remove(i - escapes);
            escapes += 1;
            i += 2;
            continue;
        }
        i += 1;
    }
    Ok(ParsedSql {
        original_sql: sql_to_use.into_iter().collect(),
        parameter_names: params.iter().map(|p| p.0.clone()).collect(),
        parameter_indexes: params.iter().map(|p| (p.1, p.2)).collect(),
        named_parameter_count: named,
        total_parameter_count: total,
    })
}

/// Spring: `BindParameterSource` / `MapBindParameterSource` (insertion ordered).
#[derive(Clone, Debug, Default)]
pub struct MapBindParameterSource {
    entries: Vec<(String, Parameter)>,
}

impl MapBindParameterSource {
    /// An empty source.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces a value.
    pub fn add(mut self, name: &str, value: Parameter) -> Self {
        match self.entries.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value,
            None => self.entries.push((name.to_string(), value)),
        }
        self
    }

    /// Spring: `hasValue`.
    pub fn has_value(&self, name: &str) -> bool {
        self.entries.iter().any(|(n, _)| n == name)
    }

    /// Spring: `getValue`.
    pub fn get_value(&self, name: &str) -> Option<&Parameter> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, p)| p)
    }

    /// Spring: `getParameterNames`.
    pub fn parameter_names(&self) -> Vec<&str> {
        self.entries.iter().map(|(n, _)| n.as_str()).collect()
    }
}

#[derive(Clone, Debug)]
struct NamedParameter {
    placeholders: Vec<BindMarker>,
}

struct NamedParameters {
    markers: BindMarkers,
    identifiable: bool,
    references: BTreeMap<String, Vec<NamedParameter>>,
}

impl NamedParameters {
    fn new(factory: &BindMarkersFactory) -> Self {
        NamedParameters {
            markers: factory.create(),
            identifiable: factory.identifiable_placeholders(),
            references: BTreeMap::new(),
        }
    }

    /// Spring: `getOrCreate`; returns the index of the reference in the list.
    fn get_or_create(&mut self, name: &str) -> usize {
        let identifiable = self.identifiable;
        let list = self.references.entry(name.to_string()).or_default();
        if list.is_empty() || !identifiable {
            list.push(NamedParameter {
                placeholders: Vec::new(),
            });
        }
        if identifiable { 0 } else { list.len() - 1 }
    }

    /// Spring: `NamedParameter#getPlaceholder(counter)`.
    fn placeholder(&mut self, name: &str, reference: usize, counter: usize) -> String {
        loop {
            let have = self.references[name][reference].placeholders.len();
            if counter < have {
                break;
            }
            let marker = self.markers.next_hint(name);
            self.references.get_mut(name).expect("reference exists")[reference]
                .placeholders
                .push(marker);
        }
        self.references[name][reference].placeholders[counter]
            .placeholder()
            .to_string()
    }
}

/// Spring: `PreparedOperation<String>` produced by `substituteNamedParameters`.
pub struct PreparedOperation {
    expanded_sql: String,
    parameters: NamedParameters,
    source: MapBindParameterSource,
}

impl PreparedOperation {
    /// Spring: `toQuery()`.
    pub fn to_query(&self) -> &str {
        &self.expanded_sql
    }

    /// Spring: `bindTo(target)`.
    pub fn bind_to(&self, target: &mut dyn BindTarget) -> Result<(), DataAccessError> {
        for name in self.source.parameter_names() {
            let parameter = self.source.get_value(name).expect("name from source");
            let Some(refs) = self.parameters.references.get(name) else {
                target.bind_name(name, parameter.clone());
                continue;
            };
            for reference in refs {
                match &parameter.value {
                    ParamValue::Collection(items) => {
                        let mut markers = reference.placeholders.iter();
                        for item in items {
                            match item {
                                ParamValue::Array(values) => {
                                    for v in values {
                                        self.bind_next(target, &mut markers, v.clone())?;
                                    }
                                }
                                ParamValue::Value(v) => {
                                    self.bind_next(target, &mut markers, v.clone())?;
                                }
                                ParamValue::Null => {
                                    self.bind_next(target, &mut markers, SqlValue::Null)?;
                                }
                                ParamValue::Collection(_) => {
                                    return Err(DataAccessError::InvalidDataAccessApiUsage(
                                        "Nested collections are not supported".into(),
                                    ));
                                }
                            }
                        }
                    }
                    _ => {
                        for marker in &reference.placeholders {
                            marker.bind(target, parameter.clone());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn bind_next<'a>(
        &self,
        target: &mut dyn BindTarget,
        markers: &mut impl Iterator<Item = &'a BindMarker>,
        value: SqlValue,
    ) -> Result<(), DataAccessError> {
        match markers.next() {
            Some(m) => {
                m.bind(target, Parameter::of(value));
                Ok(())
            }
            None => Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                "No bind marker for value [{value}] in SQL [{}]. Check that the query was \
                 expanded using the same arguments.",
                self.expanded_sql
            ))),
        }
    }
}

/// Spring: `NamedParameterUtils.substituteNamedParameters(ParsedSql, factory, source)`.
pub fn substitute_parsed(
    parsed: &ParsedSql,
    factory: &BindMarkersFactory,
    source: MapBindParameterSource,
) -> PreparedOperation {
    let original: Vec<char> = parsed.original_sql.chars().collect();
    let mut markers = NamedParameters::new(factory);
    let mut actual = String::new();
    let mut last = 0usize;
    for (name, (start, end)) in parsed.parameter_names.iter().zip(&parsed.parameter_indexes) {
        actual.extend(&original[last..*start]);
        let reference = markers.get_or_create(name);
        match source.get_value(name).map(|p| &p.value) {
            Some(ParamValue::Collection(items)) => {
                let mut counter = 0usize;
                for (k, item) in items.iter().enumerate() {
                    if k > 0 {
                        actual.push_str(", ");
                    }
                    if let ParamValue::Array(values) = item {
                        actual.push('(');
                        for m in 0..values.len() {
                            if m > 0 {
                                actual.push_str(", ");
                            }
                            actual.push_str(&markers.placeholder(name, reference, counter));
                            counter += 1;
                        }
                        actual.push(')');
                    } else {
                        actual.push_str(&markers.placeholder(name, reference, counter));
                        counter += 1;
                    }
                }
            }
            _ => actual.push_str(&markers.placeholder(name, reference, 0)),
        }
        last = *end;
    }
    actual.extend(&original[last..]);
    PreparedOperation {
        expanded_sql: actual,
        parameters: markers,
        source,
    }
}

/// Spring: `NamedParameterUtils.substituteNamedParameters(String, factory, source)`.
pub fn substitute_named_parameters(
    sql: &str,
    factory: &BindMarkersFactory,
    source: MapBindParameterSource,
) -> Result<PreparedOperation, DataAccessError> {
    Ok(substitute_parsed(
        &parse_sql_statement(sql)?,
        factory,
        source,
    ))
}
