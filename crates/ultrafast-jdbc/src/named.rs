//! Spring's `NamedParameterUtils` / `ParsedSql` / `MapSqlParameterSource`: `:name` parameters.
//!
//! The parser is a direct port (same skip rules for quotes, comments, `::` casts, `\:`
//! escapes, `:{name}` and `[..]` names, PostgreSQL `??`/`?|`/`?&` operators). Substitution
//! produces JDBC-style `?` placeholders like Spring ([`substitute_named_parameters`]); the
//! templates then renumber `?` into PostgreSQL's `$1..$n` ([`to_postgres_placeholders`]).

use std::collections::{HashMap, HashSet};

use ultrafast_tx::DataAccessError;

use crate::value::SqlValue;

const START_SKIP: [&str; 5] = ["'", "\"", "--", "/*", "`"];
const STOP_SKIP: [&str; 5] = ["'", "\"", "\n", "*/", "`"];
const PARAMETER_SEPARATORS: &str = "\"':&,;()|=+-*%/\\<>^";

fn is_parameter_separator(c: char) -> bool {
    (c as u32) < 128 && PARAMETER_SEPARATORS.contains(c) || c.is_whitespace()
}

/// Spring: `org.springframework.jdbc.core.namedparam.ParsedSql`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSql {
    original_sql: String,
    parameter_names: Vec<String>,
    parameter_indexes: Vec<(usize, usize)>,
    named_parameter_count: usize,
    unnamed_parameter_count: usize,
    total_parameter_count: usize,
}

impl ParsedSql {
    /// The SQL (with `\:` escapes removed).
    pub fn original_sql(&self) -> &str {
        &self.original_sql
    }
    /// Parameter names in order of occurrence (with repeats).
    pub fn parameter_names(&self) -> &[String] {
        &self.parameter_names
    }
    /// Spring: `getNamedParameterCount` (distinct names).
    pub fn named_parameter_count(&self) -> usize {
        self.named_parameter_count
    }
    /// Spring: `getUnnamedParameterCount` (`?` placeholders).
    pub fn unnamed_parameter_count(&self) -> usize {
        self.unnamed_parameter_count
    }
    /// Spring: `getTotalParameterCount`.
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
        let mut is_match = true;
        for (j, c) in sc.iter().enumerate().skip(1) {
            if st.get(position + j) != Some(c) {
                is_match = false;
                break;
            }
        }
        if !is_match {
            continue;
        }
        let stop: Vec<char> = STOP_SKIP[i].chars().collect();
        let offset = sc.len();
        let mut m = position + offset;
        while m < st.len() {
            if st[m] == stop[0] {
                let mut end_match = true;
                let mut end_pos = m;
                for (n, c) in stop.iter().enumerate().skip(1) {
                    if m + n >= st.len() {
                        return st.len();
                    }
                    if st[m + n] != *c {
                        end_match = false;
                        break;
                    }
                    end_pos = m + n;
                }
                if end_match {
                    return end_pos + 1;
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
    let mut sql_to_use: Vec<char> = st.clone();
    let mut names_seen: HashSet<String> = HashSet::new();
    let mut params: Vec<(String, usize, usize)> = Vec::new();
    let (mut named, mut unnamed, mut total, mut escapes) = (0usize, 0usize, 0usize, 0usize);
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
                    if names_seen.insert(p.clone()) {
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
                    if names_seen.insert(p.clone()) {
                        named += 1;
                    }
                    params.push((p, i - escapes, j - escapes));
                    total += 1;
                }
            }
            i = j - 1;
        } else {
            if c == '\\' {
                let j = i + 1;
                if j < st.len() && st[j] == ':' {
                    sql_to_use.remove(i - escapes);
                    escapes += 1;
                    i += 2;
                    continue;
                }
            }
            if c == '?' {
                let j = i + 1;
                if j < st.len() && (st[j] == '?' || st[j] == '|' || st[j] == '&') {
                    i += 2;
                    continue;
                }
                unnamed += 1;
                total += 1;
            }
        }
        i += 1;
    }
    Ok(ParsedSql {
        original_sql: sql_to_use.into_iter().collect(),
        parameter_names: params.iter().map(|p| p.0.clone()).collect(),
        parameter_indexes: params.iter().map(|p| (p.1, p.2)).collect(),
        named_parameter_count: named,
        unnamed_parameter_count: unnamed,
        total_parameter_count: total,
    })
}

/// Spring: `org.springframework.jdbc.core.namedparam.SqlParameterSource`.
pub trait SqlParameterSource {
    /// Spring: `hasValue`.
    fn has_value(&self, name: &str) -> bool;
    /// Spring: `getValue`.
    fn get_value(&self, name: &str) -> Option<SqlValue>;
    /// Spring: `getSqlType` (JDBC type code, `None` = unknown).
    fn get_sql_type(&self, _name: &str) -> Option<i32> {
        None
    }
    /// Spring: `getTypeName`.
    fn get_type_name(&self, _name: &str) -> Option<String> {
        None
    }
    /// Spring: `getParameterNames`.
    fn parameter_names(&self) -> Vec<String>;
}

/// One value of a [`MapSqlParameterSource`]: a single value or a list for `IN (:ids)`.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    /// A single value.
    Single(SqlValue),
    /// A collection expanded to `?, ?, ?` (Spring: `Collection`/array parameters).
    List(Vec<SqlValue>),
}

/// Spring: `org.springframework.jdbc.core.namedparam.MapSqlParameterSource`.
#[derive(Clone, Debug, Default)]
pub struct MapSqlParameterSource {
    values: Vec<(String, ParamValue)>,
    types: HashMap<String, (i32, Option<String>)>,
}

impl MapSqlParameterSource {
    /// Empty source.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `addValue(name, value)`.
    pub fn add_value(mut self, name: &str, value: impl Into<SqlValue>) -> Self {
        self.put(name, ParamValue::Single(value.into()));
        self
    }

    /// Spring: `addValue(name, value, sqlType)`.
    pub fn add_typed_value(
        mut self,
        name: &str,
        value: impl Into<SqlValue>,
        sql_type: i32,
    ) -> Self {
        self.put(name, ParamValue::Single(value.into()));
        self.types.insert(name.into(), (sql_type, None));
        self
    }

    /// Spring: `addValue(name, value, sqlType, typeName)`.
    pub fn add_typed_value_named(
        mut self,
        name: &str,
        value: impl Into<SqlValue>,
        sql_type: i32,
        type_name: &str,
    ) -> Self {
        self.put(name, ParamValue::Single(value.into()));
        self.types
            .insert(name.into(), (sql_type, Some(type_name.into())));
        self
    }

    /// A list value, expanded for `IN (:name)`.
    pub fn add_list<V: Into<SqlValue>>(
        mut self,
        name: &str,
        values: impl IntoIterator<Item = V>,
    ) -> Self {
        self.put(
            name,
            ParamValue::List(values.into_iter().map(Into::into).collect()),
        );
        self
    }

    fn put(&mut self, name: &str, v: ParamValue) {
        match self.values.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = v,
            None => self.values.push((name.into(), v)),
        }
    }

    /// The raw value, including lists.
    pub fn get_param(&self, name: &str) -> Option<&ParamValue> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Spring: `getValues`.
    pub fn values(&self) -> &[(String, ParamValue)] {
        &self.values
    }
}

impl<K: AsRef<str>, V: Into<SqlValue> + Clone> From<&HashMap<K, V>> for MapSqlParameterSource {
    fn from(m: &HashMap<K, V>) -> Self {
        let mut s = MapSqlParameterSource::new();
        for (k, v) in m {
            s = s.add_value(k.as_ref(), v.clone());
        }
        s
    }
}

impl SqlParameterSource for MapSqlParameterSource {
    fn has_value(&self, name: &str) -> bool {
        self.get_param(name).is_some()
    }
    fn get_value(&self, name: &str) -> Option<SqlValue> {
        match self.get_param(name)? {
            ParamValue::Single(v) => Some(v.clone()),
            ParamValue::List(_) => None,
        }
    }
    fn get_sql_type(&self, name: &str) -> Option<i32> {
        self.types.get(name).map(|t| t.0)
    }
    fn get_type_name(&self, name: &str) -> Option<String> {
        self.types.get(name).and_then(|t| t.1.clone())
    }
    fn parameter_names(&self) -> Vec<String> {
        self.values.iter().map(|(n, _)| n.clone()).collect()
    }
}

fn list_len(src: Option<&MapSqlParameterSource>, name: &str) -> Option<usize> {
    match src?.get_param(name)? {
        ParamValue::List(v) => Some(v.len()),
        ParamValue::Single(_) => None,
    }
}

/// Spring: `NamedParameterUtils.substituteNamedParameters(ParsedSql, SqlParameterSource)`:
/// replaces named parameters with `?` (one per list element for list values).
pub fn substitute_named_parameters(
    parsed: &ParsedSql,
    src: Option<&MapSqlParameterSource>,
) -> String {
    let original: Vec<char> = parsed.original_sql.chars().collect();
    if parsed.parameter_names.is_empty() {
        return parsed.original_sql.clone();
    }
    let mut out = String::with_capacity(original.len());
    let mut last = 0usize;
    for (name, (start, end)) in parsed.parameter_names.iter().zip(&parsed.parameter_indexes) {
        out.extend(&original[last..*start]);
        match list_len(src, name) {
            Some(n) if n > 0 => {
                out.push_str(&vec!["?"; n].join(", "));
            }
            _ => out.push('?'),
        }
        last = *end;
    }
    out.extend(&original[last..]);
    out
}

/// Spring: `substituteNamedParameters(String sql, SqlParameterSource)`.
pub fn substitute_named_parameters_sql(
    sql: &str,
    src: &MapSqlParameterSource,
) -> Result<String, DataAccessError> {
    Ok(substitute_named_parameters(
        &parse_sql_statement(sql)?,
        Some(src),
    ))
}

/// Spring: `NamedParameterUtils.buildValueArray(ParsedSql, SqlParameterSource, ..)`: the
/// argument list in placeholder order (lists flattened).
pub fn build_value_array(
    parsed: &ParsedSql,
    src: &MapSqlParameterSource,
) -> Result<Vec<SqlValue>, DataAccessError> {
    if parsed.named_parameter_count > 0 && parsed.unnamed_parameter_count > 0 {
        return Err(DataAccessError::InvalidDataAccessApiUsage(format!(
            "Not allowed to mix named and traditional ? placeholders. You have {} named \
             parameter(s) and {} traditional placeholder(s) in statement: {}",
            parsed.named_parameter_count, parsed.unnamed_parameter_count, parsed.original_sql
        )));
    }
    let mut out = Vec::with_capacity(parsed.total_parameter_count);
    for name in &parsed.parameter_names {
        match src.get_param(name) {
            Some(ParamValue::Single(v)) => out.push(v.clone()),
            Some(ParamValue::List(v)) => out.extend(v.iter().cloned()),
            None => {
                return Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                    "No value supplied for the SQL parameter '{name}': No value registered for \
                     key '{name}'"
                )));
            }
        }
    }
    Ok(out)
}

/// Spring: `buildValueArray(String sql, Map paramMap)`.
pub fn build_value_array_sql(
    sql: &str,
    src: &MapSqlParameterSource,
) -> Result<Vec<SqlValue>, DataAccessError> {
    build_value_array(&parse_sql_statement(sql)?, src)
}

/// Spring: `NamedParameterUtils.buildSqlTypeArray`: JDBC type code per placeholder
/// (`i32::MIN` = `SqlTypeValue.TYPE_UNKNOWN`).
pub fn build_sql_type_array(parsed: &ParsedSql, src: &MapSqlParameterSource) -> Vec<i32> {
    parsed
        .parameter_names
        .iter()
        .map(|n| src.get_sql_type(n).unwrap_or(i32::MIN))
        .collect()
}

/// Spring: `SqlParameter` (name, JDBC type, type name) as built by `buildSqlParameterList`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlParameter {
    /// Parameter name.
    pub name: String,
    /// JDBC type code.
    pub sql_type: i32,
    /// Database type name.
    pub type_name: Option<String>,
}

/// Spring: `NamedParameterUtils.buildSqlParameterList`.
pub fn build_sql_parameter_list(
    parsed: &ParsedSql,
    src: &MapSqlParameterSource,
) -> Vec<SqlParameter> {
    parsed
        .parameter_names
        .iter()
        .map(|n| SqlParameter {
            name: n.clone(),
            sql_type: src.get_sql_type(n).unwrap_or(i32::MIN),
            type_name: src.get_type_name(n),
        })
        .collect()
}

/// Renumbers JDBC `?` placeholders as PostgreSQL `$1..$n`, skipping quotes, comments and the
/// `??`/`?|`/`?&` operators (`??` becomes the JSONB `?` operator, like the PostgreSQL JDBC
/// driver's escape).
pub fn to_postgres_placeholders(sql: &str) -> String {
    let st: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0usize;
    let mut i = 0usize;
    while i < st.len() {
        let skip = skip_comments_and_quotes(&st, i);
        if skip != i {
            out.extend(&st[i..skip]);
            i = skip;
            continue;
        }
        let c = st[i];
        if c == '?' {
            match st.get(i + 1) {
                Some('?') => {
                    out.push('?');
                    i += 2;
                    continue;
                }
                Some('|') | Some('&') => {
                    out.push(c);
                    out.push(st[i + 1]);
                    i += 2;
                    continue;
                }
                _ => {
                    n += 1;
                    out.push('$');
                    out.push_str(&n.to_string());
                }
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}
