//! Compile JPQL against mapped Java entity names, not SQL table/column names.
//!
//! A caller must propagate compilation errors instead of passing JPQL through as SQL.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};
use ultrafast_orm::{
    Pageable,
    jdbc::{DataAccessError, JdbcTemplate, SqlValue},
};

#[derive(Debug)]
pub struct Entity<'a> {
    pub name: &'a str,
    pub table: &'a str,
    pub id: &'a str,
    pub columns: &'a [(&'a str, &'a str)],
    pub joins: &'a [Association<'a>],
}

/// A single-column direct association (owning or inverse side).
#[derive(Debug)]
pub struct Association<'a> {
    pub property: &'a str,
    pub target: &'a str,
    pub source_column: &'a str,
    pub target_column: &'a str,
    pub collection: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Parameter {
    Named(String),
    Positional(u32),
}

#[derive(Debug)]
pub struct Statement {
    pub sql: String,
    /// One entry per SQL placeholder, in `$1`, `$2`, … order.
    pub parameters: Vec<Parameter>,
}

impl Statement {
    pub fn bind(&self, values: &BTreeMap<Parameter, SqlValue>) -> Result<Vec<SqlValue>, Error> {
        self.parameters
            .iter()
            .map(|key| {
                values
                    .get(key)
                    .cloned()
                    .ok_or_else(|| Error::new(format!("missing value for {key:?}")))
            })
            .collect()
    }

    /// Apply a checked Spring page request to a SELECT plan. Does not alter the count plan.
    pub fn with_page(mut self, page: Pageable) -> Self {
        self.sql
            .push_str(&format!(" LIMIT {} OFFSET {}", page.size(), page.offset()));
        self
    }
}

#[derive(Debug)]
pub struct Query {
    pub select: Statement,
    /// None when Spring callers must supply an explicit count (grouped or aggregate queries).
    pub count: Option<Statement>,
}

#[derive(Debug)]
pub struct Error(String);

impl Error {
    fn new(detail: impl Into<String>) -> Self {
        Self(detail.into())
    }

    /// Convert a rejected query into a source-located build diagnostic.
    pub fn at(&self, file: &str, line: usize) -> String {
        diagnostic("UF0200", &format!("JPQL: {self}"), file, line)
    }
}

pub(crate) fn diagnostic(code: &str, what: &str, file: &str, line: usize) -> String {
    fn encode(input: &str) -> String {
        input
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }
    let title = encode(&format!("{code} unsupported {what}"));
    let fqn = encode(what);
    let location = format!("{file}:{line}");
    let snippet = encode(&location);
    format!(
        "{code} unsupported {what} at {location}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title={title}&fqn={fqn}&uf-code={code}&snippet={snippet}"
    )
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token<'a> {
    Word(&'a str),
    Number(&'a str),
    Text(&'a str),
    Param(Parameter),
    Symbol(&'a str),
}

fn identifier_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}
fn identifier_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn take_while(input: &str, test: impl Fn(char) -> bool) -> usize {
    input
        .char_indices()
        .find(|&(_, c)| !test(c))
        .map_or(input.len(), |(i, _)| i)
}

fn lex(mut input: &str) -> Result<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    while !input.is_empty() {
        input = input.trim_start();
        let Some(c) = input.chars().next() else { break };
        let (token, end) = match c {
            ':' | '?' => {
                let value = &input[1..];
                let end = if c == '?' {
                    take_while(value, |v| v.is_ascii_digit())
                } else {
                    take_while(value, identifier_part)
                };
                let value = &value[..end];
                let parameter = if c == '?' {
                    Parameter::Positional(
                        value
                            .parse::<u32>()
                            .ok()
                            .filter(|&n| n > 0)
                            .ok_or_else(|| {
                                Error::new("expected a positive positional parameter")
                            })?,
                    )
                } else {
                    if !value.starts_with(identifier_start) {
                        return Err(Error::new("expected a named parameter"));
                    }
                    Parameter::Named(value.to_owned())
                };
                (Token::Param(parameter), end + 1)
            }
            '\'' => {
                let mut end = 1;
                loop {
                    end += input[end..]
                        .find('\'')
                        .ok_or_else(|| Error::new("unterminated string"))?
                        + 1;
                    if input.as_bytes().get(end) != Some(&b'\'') {
                        break;
                    }
                    end += 1;
                }
                if input[..end].contains('\0') {
                    return Err(Error::new("NUL in literal"));
                }
                (Token::Text(&input[..end]), end)
            }
            '0'..='9' => {
                let digit = |d: char| d.is_ascii_digit();
                let mut end = take_while(input, digit);
                if input[end..].starts_with('.') && input[end + 1..].starts_with(digit) {
                    end += 1 + take_while(&input[end + 1..], digit);
                }
                let number = &input[..end];
                (Token::Number(number), end)
            }
            _ if identifier_start(c) => {
                let end = take_while(input, identifier_part);
                (Token::Word(&input[..end]), end)
            }
            '.' | ',' | '(' | ')' | '*' | '+' | '-' | '/' | '=' | '<' | '>' | '!' => {
                if input.starts_with("--") || input.starts_with("/*") {
                    return Err(Error::new("comments"));
                }
                let end = if ["<=", ">=", "<>", "!="]
                    .iter()
                    .any(|s| input.starts_with(s))
                {
                    2
                } else {
                    1
                };
                if c == '!' && end == 1 {
                    return Err(Error::new("unexpected `!`"));
                }
                (Token::Symbol(&input[..end]), end)
            }
            _ => return Err(Error::new(format!("unexpected character {c:?}"))),
        };
        tokens.push(token);
        input = &input[end..];
    }
    Ok(tokens)
}

struct Tokens<'a, 'q>(&'a [Token<'q>]);
impl<'q> Tokens<'_, 'q> {
    fn keyword(&mut self, word: &str) -> bool {
        self.take_if(|token| matches!(token, Token::Word(w) if w.eq_ignore_ascii_case(word)))
            .is_some()
    }
    fn symbol(&mut self, symbol: &str) -> bool {
        self.take_if(|token| matches!(token, Token::Symbol(s) if *s == symbol))
            .is_some()
    }
    fn take_if(&mut self, test: impl FnOnce(&Token<'q>) -> bool) -> Option<&Token<'q>> {
        let (token, rest) = self.0.split_first()?;
        if !test(token) {
            return None;
        }
        self.0 = rest;
        Some(token)
    }
    fn word(&mut self) -> Result<&'q str> {
        match self.take_if(|token| matches!(token, Token::Word(_))) {
            Some(Token::Word(word)) => Ok(word),
            _ => Err(Error::new("expected identifier")),
        }
    }
    fn path(&mut self) -> Result<Vec<&'q str>> {
        let mut names = vec![self.word()?];
        while self.symbol(".") {
            names.push(self.word()?);
        }
        Ok(names)
    }
    fn require_keyword(&mut self, word: &str) -> Result<()> {
        if self.keyword(word) {
            Ok(())
        } else {
            Err(Error::new(format!("expected {word}")))
        }
    }
    fn require_symbol(&mut self, symbol: &str) -> Result<()> {
        if self.symbol(symbol) {
            Ok(())
        } else {
            Err(Error::new(format!("expected `{symbol}`")))
        }
    }
    fn finish(&self) -> Result<()> {
        if let Some(token) = self.0.first() {
            Err(Error::new(format!("unexpected {token:?}")))
        } else {
            Ok(())
        }
    }
    fn optional_alias(&mut self) -> Result<Option<&'q str>> {
        if self.keyword("as") {
            return self.word().map(Some);
        }
        if let Some(Token::Word(w)) = self.0.first()
            && ![
                "where",
                "group",
                "having",
                "order",
                "join",
                "left",
                "right",
                "inner",
                "outer",
                "on",
                "fetch",
                "union",
                "intersect",
                "except",
                "limit",
                "offset",
                "with",
                "cross",
                "full",
            ]
            .iter()
            .any(|s| w.eq_ignore_ascii_case(s))
        {
            return self.word().map(Some);
        }
        Ok(None)
    }
}

pub(crate) fn quote_ident(value: &str) -> Result<String> {
    if value.is_empty() || value.len() > 63 || value.contains('\0') {
        return Err(Error::new(format!(
            "invalid PostgreSQL identifier {value:?}"
        )));
    }
    Ok(format!("\"{}\"", value.replace('"', "\"\"")))
}
fn column(alias: usize, column: &str) -> Result<String> {
    Ok(format!("t{alias}.{}", quote_ident(column)?))
}
fn table(alias: usize, table: &str) -> Result<String> {
    Ok(format!("{} t{alias}", quote_ident(table)?))
}

#[derive(Clone)]
enum Value {
    Entity(usize),
    Scalar(String),
}

struct Compiler<'entities, 'meta> {
    metadata: &'entities [Entity<'meta>],
    entities: Vec<&'entities Entity<'meta>>,
    aliases: BTreeMap<String, usize>,
    projections: BTreeMap<String, String>,
    params: Vec<Parameter>,
    aggregate: bool,
    fetch: Option<FetchShape>,
    collection_join: bool,
}

impl<'entities, 'meta> Compiler<'entities, 'meta> {
    fn entity(&self, name: &str) -> Result<&'entities Entity<'meta>> {
        let mut matches = self.metadata.iter().filter(|e| e.name == name);
        let entity = matches
            .next()
            .ok_or_else(|| Error::new(format!("unmapped entity {name}")))?;
        if matches.next().is_some() {
            return Err(Error::new(format!("ambiguous entity {name}")));
        }
        Ok(entity)
    }
    fn alias(&mut self, entity: &'entities Entity<'meta>, alias: Option<&str>) -> Result<usize> {
        let index = self.entities.len();
        if let Some(alias) = alias
            && self.aliases.insert(alias.to_lowercase(), index).is_some()
        {
            return Err(Error::new(format!("duplicate alias {alias}")));
        }
        self.entities.push(entity);
        Ok(index)
    }
    fn id(&self, alias: usize) -> Result<String> {
        let entity = self.entities[alias];
        self.attribute(alias, entity.id)
    }
    fn attribute(&self, alias: usize, property: &str) -> Result<String> {
        let entity = self.entities[alias];
        let (_, col) = entity
            .columns
            .iter()
            .find(|(prop, _)| *prop == property)
            .ok_or_else(|| Error::new(format!("unmapped attribute {}.{property}", entity.name)))?;
        column(alias, col)
    }
    fn path(&self, path: &[&str]) -> Result<Value> {
        match path {
            [name] => {
                if let Some(&alias) = self.aliases.get(&name.to_lowercase()) {
                    return Ok(Value::Entity(alias));
                }
                if self.entities.len() != 1 {
                    return Err(Error::new("unqualified attribute in a multi-entity query"));
                }
                Ok(Value::Scalar(self.attribute(0, name)?))
            }
            [alias, property] => {
                let &idx = self
                    .aliases
                    .get(&alias.to_lowercase())
                    .ok_or_else(|| Error::new(format!("unknown alias {alias}")))?;
                Ok(Value::Scalar(self.attribute(idx, property)?))
            }
            _ => Err(Error::new(
                "implicit association traversal; use an explicit mapped join",
            )),
        }
    }
    fn parameter(&mut self, parameter: Parameter) -> Result<String> {
        if self.params.first().is_some_and(|first| {
            std::mem::discriminant(first) != std::mem::discriminant(&parameter)
        }) {
            return Err(Error::new("mixed named and positional parameters"));
        }
        let index = self
            .params
            .iter()
            .position(|p| *p == parameter)
            .unwrap_or_else(|| {
                let index = self.params.len();
                self.params.push(parameter);
                index
            });
        Ok(format!("${}", index + 1))
    }
    fn join(&mut self, input: &mut Tokens<'_, '_>, allow_fetch: bool) -> Result<Option<String>> {
        let kind = if input.keyword("left") {
            input.keyword("outer");
            input.require_keyword("join")?;
            "LEFT JOIN"
        } else if input.keyword("inner") {
            input.require_keyword("join")?;
            "JOIN"
        } else if input.keyword("join") {
            "JOIN"
        } else {
            return Ok(None);
        };
        let fetch = input.keyword("fetch");
        if fetch && !allow_fetch {
            return Err(Error::new("JOIN FETCH needs entity hydration"));
        }
        if self.fetch.is_some() {
            return Err(Error::new("JOIN FETCH with further joins"));
        }
        let path = input.path()?;
        let [alias, property] = path.as_slice() else {
            return Err(Error::new("expected alias.association after JOIN"));
        };
        let &src = self
            .aliases
            .get(&alias.to_lowercase())
            .ok_or_else(|| Error::new(format!("unknown alias {alias}")))?;
        let association = self.entities[src]
            .joins
            .iter()
            .find(|join| join.property == *property)
            .ok_or_else(|| Error::new(format!("unmapped association {alias}.{property}")))?;
        let target = self.entity(association.target)?;
        let alias = input.optional_alias()?;
        let dst = self.alias(target, alias)?;
        let has_on = input.keyword("on");
        if fetch {
            if src != 0 || dst != 1 || alias.is_some() || has_on {
                return Err(Error::new(
                    "JOIN FETCH requires one direct root association without an alias or ON predicate",
                ));
            }
            let root = self.entities[0];
            self.fetch = Some(FetchShape {
                property: association.property.to_owned(),
                collection: association.collection,
                root_columns: root.columns.len(),
                child_columns: target.columns.len(),
                root_id: id_index(root)?,
                child_id: id_index(target)?,
            });
        }
        self.collection_join |= association.collection;
        let mut sql = format!(
            "{kind} {} ON {} = {}",
            table(dst, target.table)?,
            column(src, association.source_column)?,
            column(dst, association.target_column)?
        );
        if has_on {
            sql.push_str(&format!(" AND {}", self.predicate(input)?));
        }
        Ok(Some(sql))
    }
    fn value(&mut self, input: &mut Tokens<'_, '_>) -> Result<Value> {
        if let Some(token) =
            input.take_if(|t| matches!(t, Token::Number(_) | Token::Text(_) | Token::Param(_)))
        {
            return Ok(Value::Scalar(match token {
                Token::Number(n) => (*n).into(),
                // PostgreSQL E literals with escaped backslashes are independent of standard_conforming_strings.
                Token::Text(text) => format!("E{}", text.replace('\\', "\\\\")),
                Token::Param(param) => self.parameter(param.clone())?,
                _ => unreachable!(),
            }));
        }
        if input.symbol("-") {
            let Some(Token::Number(n)) = input.take_if(|t| matches!(t, Token::Number(_))) else {
                return Err(Error::new("expected numeric literal after unary minus"));
            };
            return Ok(Value::Scalar(format!("-{n}")));
        }
        for (keyword, sql) in [("null", "NULL"), ("true", "TRUE"), ("false", "FALSE")] {
            if input.keyword(keyword) {
                return Ok(Value::Scalar(sql.into()));
            }
        }
        let path = input.path()?;
        if input.symbol("(") {
            let name = path.join(".").to_ascii_uppercase();
            let aggregate = ["COUNT", "SUM", "AVG", "MIN", "MAX"].contains(&name.as_str());
            let distinct = input.keyword("distinct");
            if distinct && !aggregate {
                return Err(Error::new("DISTINCT used outside aggregate"));
            }
            self.aggregate |= aggregate;
            let count = name == "COUNT";
            let arg = if count && !distinct && input.symbol("*") {
                "*".to_owned()
            } else {
                match self.value(input)? {
                    Value::Entity(index) if count => self.id(index)?,
                    Value::Entity(_) => {
                        return Err(Error::new(format!("entity argument to {name}")));
                    }
                    Value::Scalar(sql) => sql,
                }
            };
            let distinct = if distinct { "DISTINCT " } else { "" };
            let sql = match name.as_str() {
                "COUNT" | "AVG" | "MIN" | "MAX" | "SUM" | "UPPER" | "LOWER" | "LENGTH" | "ABS" => {
                    format!("{name}({distinct}{arg})")
                }
                "COALESCE" => {
                    input.require_symbol(",")?;
                    let mut args = vec![arg, self.scalar(input)?];
                    while input.symbol(",") {
                        args.push(self.scalar(input)?);
                    }
                    format!("COALESCE({})", args.join(", "))
                }
                _ => return Err(Error::new(format!("function {name}"))),
            };
            input.require_symbol(")")?;
            return Ok(Value::Scalar(sql));
        }
        self.path(&path)
    }
    fn scalar(&mut self, input: &mut Tokens<'_, '_>) -> Result<String> {
        match self.value(input)? {
            Value::Scalar(sql) => Ok(sql),
            Value::Entity(_) => Err(Error::new(
                "entity-valued expression requires an entity binding",
            )),
        }
    }
    fn predicate(&mut self, input: &mut Tokens<'_, '_>) -> Result<String> {
        let mut result = self.conjunction(input)?;
        while input.keyword("or") {
            result = format!("({result} OR {})", self.conjunction(input)?);
        }
        Ok(result)
    }
    fn conjunction(&mut self, input: &mut Tokens<'_, '_>) -> Result<String> {
        let mut result = self.condition(input)?;
        while input.keyword("and") {
            result = format!("({result} AND {})", self.condition(input)?);
        }
        Ok(result)
    }
    fn condition(&mut self, input: &mut Tokens<'_, '_>) -> Result<String> {
        if input.keyword("not") {
            return Ok(format!("(NOT {})", self.condition(input)?));
        }
        if input.symbol("(") {
            let sql = self.predicate(input)?;
            input.require_symbol(")")?;
            return Ok(sql);
        }
        let lhs = self.scalar(input)?;
        if let Some(Token::Symbol(op)) = input.take_if(|t| {
            matches!(
                t,
                Token::Symbol("=" | "<>" | "!=" | ">" | ">=" | "<" | "<=")
            )
        }) {
            let op = *op;
            return Ok(format!("({lhs} {op} {})", self.scalar(input)?));
        }
        if input.keyword("is") {
            let not = if input.keyword("not") { " NOT" } else { "" };
            for (keyword, sql) in [("null", "NULL"), ("true", "TRUE"), ("false", "FALSE")] {
                if input.keyword(keyword) {
                    return Ok(format!("({lhs} IS{not} {sql})"));
                }
            }
            return Err(Error::new("expected NULL, TRUE or FALSE after IS"));
        }
        let negated = input.keyword("not");
        let not = if negated { " NOT" } else { "" };
        if input.keyword("like") {
            let rhs = self.scalar(input)?;
            let escape = if input.keyword("escape") {
                self.scalar(input)?
            } else {
                "''".into()
            };
            return Ok(format!("({lhs}{not} LIKE {rhs} ESCAPE {escape})"));
        }
        if input.keyword("between") {
            let lower = self.scalar(input)?;
            input.require_keyword("and")?;
            return Ok(format!(
                "({lhs}{not} BETWEEN {lower} AND {})",
                self.scalar(input)?
            ));
        }
        if input.keyword("in") {
            input.require_symbol("(")?;
            let mut rhs = vec![self.scalar(input)?];
            while input.symbol(",") {
                rhs.push(self.scalar(input)?);
            }
            input.require_symbol(")")?;
            return Ok(format!("({lhs}{not} IN ({}))", rhs.join(", ")));
        }
        Err(Error::new(
            "expected a comparison, IS, LIKE, BETWEEN or IN predicate",
        ))
    }
    fn selection(&mut self, input: &mut Tokens<'_, '_>) -> Result<Vec<(Value, Option<String>)>> {
        let mut items = Vec::new();
        if input.0.is_empty() {
            items.push((Value::Entity(0), None));
        } else {
            loop {
                let value = self.value(input)?;
                let alias = input.keyword("as").then(|| input.word()).transpose()?;
                let quoted = alias.map(quote_ident).transpose()?;
                if let (Some(alias), Some(quoted)) = (alias, &quoted) {
                    if matches!(value, Value::Entity(_)) {
                        return Err(Error::new("entity selection alias"));
                    }
                    if self
                        .projections
                        .insert(alias.to_lowercase(), quoted.clone())
                        .is_some()
                        || self.aliases.contains_key(&alias.to_lowercase())
                    {
                        return Err(Error::new(format!("ambiguous projection alias {alias}")));
                    }
                }
                items.push((value, quoted));
                if !input.symbol(",") {
                    break;
                }
            }
        }
        input.finish()?;
        Ok(items)
    }
    fn selections_sql(&self, values: &[(Value, Option<String>)]) -> Result<String> {
        let mut columns = Vec::new();
        for (val, alias) in values {
            match val {
                Value::Entity(index) => {
                    if values.len() > 1 {
                        return Err(Error::new("entity-valued tuple projection"));
                    }
                    for (_, name) in self.entities[*index].columns {
                        columns.push(column(*index, name)?);
                    }
                    if columns.is_empty() {
                        return Err(Error::new("entity has no mapped columns"));
                    }
                }
                Value::Scalar(sql) => columns.push(match alias {
                    Some(alias) => format!("{sql} AS {alias}"),
                    None => sql.clone(),
                }),
            }
        }
        Ok(columns.join(", "))
    }
    fn order(&mut self, input: &mut Tokens<'_, '_>) -> Result<String> {
        let alias = if let Some(Token::Word(w)) = input.0.first()
            && !matches!(input.0.get(1), Some(Token::Symbol("." | "(")))
        {
            self.projections.get(&w.to_lowercase()).cloned()
        } else {
            None
        };
        let field = match alias {
            Some(alias) => {
                input.word()?;
                alias
            }
            None => self.scalar(input)?,
        };
        let dir = if input.keyword("desc") {
            "DESC"
        } else {
            input.keyword("asc");
            "ASC"
        };
        let mut order = format!("{field} {dir}");
        if input.keyword("nulls") {
            if input.keyword("first") {
                order.push_str(" NULLS FIRST");
            } else {
                input.require_keyword("last")?;
                order.push_str(" NULLS LAST");
            }
        }
        Ok(order)
    }
}

#[derive(Debug)]
struct FetchShape {
    property: String,
    collection: bool,
    root_columns: usize,
    child_columns: usize,
    root_id: usize,
    child_id: usize,
}

/// A nonpageable fetch plan. Keeping it separate from `Query` prevents callers
/// from accidentally applying a row limit that truncates a fetched collection.
#[derive(Debug)]
pub struct FetchQuery {
    statement: Statement,
    shape: FetchShape,
}

#[derive(Debug)]
pub struct FetchedRow {
    /// Values in root entity column mapping order.
    pub root: Vec<SqlValue>,
    /// Values in target entity column mapping order; empty for an unmatched left join.
    pub related: Vec<Vec<SqlValue>>,
}

#[derive(PartialEq, Eq, Hash)]
enum FetchKey {
    Integer(i64),
    Text(String),
    Bytes(Vec<u8>),
}
impl TryFrom<&SqlValue> for FetchKey {
    type Error = DataAccessError;
    fn try_from(value: &SqlValue) -> Result<Self, Self::Error> {
        match value {
            SqlValue::Text(value) => Ok(Self::Text(value.clone())),
            SqlValue::Bytes(value) => Ok(Self::Bytes(value.clone())),
            value => value.as_i64().map(Self::Integer).ok_or_else(|| {
                DataAccessError::TypeMismatch(
                    "JOIN FETCH requires a non-null integer, text, or binary root identity".into(),
                )
            }),
        }
    }
}

fn id_index(entity: &Entity<'_>) -> Result<usize> {
    entity
        .columns
        .iter()
        .position(|(property, _)| *property == entity.id)
        .ok_or_else(|| Error::new(format!("unmapped primary key for {}", entity.name)))
}

/// Compile a root entity projection with one unconditional, explicit `JOIN FETCH`.
/// The caller attaches the fetched rows to the generated entity graph.
pub fn compile_fetch(input: &str, entities: &[Entity<'_>]) -> Result<FetchQuery> {
    let (query, shape) = compile_query(input, entities, true)?;
    let shape = shape.ok_or_else(|| Error::new("expected FETCH join"))?;
    Ok(FetchQuery {
        statement: query.select,
        shape,
    })
}

impl FetchQuery {
    pub fn association(&self) -> &str {
        &self.shape.property
    }

    /// Hydrate one root per identity, in first-row order, without splitting collections.
    pub async fn load(
        &self,
        jdbc: &JdbcTemplate,
        values: &BTreeMap<Parameter, SqlValue>,
    ) -> Result<Vec<FetchedRow>, DataAccessError> {
        if jdbc.max_rows() != 0 {
            return Err(DataAccessError::InvalidDataAccessApiUsage(
                "cannot apply a JDBC row limit to a JPQL fetch plan".into(),
            ));
        }
        let args = self
            .statement
            .bind(values)
            .map_err(|error| DataAccessError::InvalidDataAccessApiUsage(error.to_string()))?;
        let mut identity = HashMap::new();
        let mut rows: Vec<FetchedRow> = Vec::new();
        let shape = &self.shape;
        jdbc.query_each(&self.statement.sql, &args, |row| {
            let key = FetchKey::try_from(&row.value(shape.root_id)?)?;
            let index = if let Some(&index) = identity.get(&key) {
                index
            } else {
                let root = (0..shape.root_columns)
                    .map(|i| row.value(i))
                    .collect::<Result<Vec<_>, _>>()?;
                let index = rows.len();
                identity.insert(key, index);
                rows.push(FetchedRow {
                    root,
                    related: Vec::new(),
                });
                index
            };
            if !row.value(shape.root_columns + shape.child_id)?.is_null() {
                let related = &mut rows[index].related;
                if !shape.collection && !related.is_empty() {
                    return Err(DataAccessError::IncorrectResultSize {
                        expected: 1,
                        actual: Some(2),
                    });
                }
                let child = (0..shape.child_columns)
                    .map(|i| row.value(shape.root_columns + i))
                    .collect::<Result<Vec<_>, _>>()?;
                related.push(child);
            }
            Ok(())
        })
        .await?;
        Ok(rows)
    }
}

/// Compile a read query and, when defined, Spring Data's derived count statement.
/// Parameters are bound separately from SQL. Non-lowered syntax returns an error.
pub fn compile(input: &str, entities: &[Entity<'_>]) -> Result<Query> {
    compile_query(input, entities, false).map(|(query, _)| query)
}

fn compile_query(
    input: &str,
    entities: &[Entity<'_>],
    allow_fetch: bool,
) -> Result<(Query, Option<FetchShape>)> {
    let tokens = lex(input)?;
    // Cap the recursion of nested scalar calls/predicates and hostile input size.
    if tokens.len() > 512 {
        return Err(Error::new("query exceeds 512 tokens"));
    }
    let mut input = Tokens(&tokens);
    let select = input.keyword("select");
    let distinct = select && input.keyword("distinct");
    let mut selection = if select {
        let end = input
            .0
            .iter()
            .position(|token| matches!(token, Token::Word(w) if w.eq_ignore_ascii_case("from")))
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::new("expected projection and FROM"))?;
        let (projection, rest) = input.0.split_at(end);
        input.0 = rest;
        Tokens(projection)
    } else {
        Tokens(&[])
    };
    input.require_keyword("from")?;
    let mut compiler = Compiler {
        metadata: entities,
        entities: Vec::new(),
        aliases: BTreeMap::new(),
        projections: BTreeMap::new(),
        params: Vec::new(),
        aggregate: false,
        fetch: None,
        collection_join: false,
    };
    let entity_name = input.path()?.join(".");
    let root = compiler.entity(&entity_name)?;
    compiler.alias(root, input.optional_alias()?)?;
    let mut source = format!("FROM {}", table(0, root.table)?);
    while let Some(join) = compiler.join(&mut input, allow_fetch)? {
        source.push_str(&format!(" {join}"));
    }
    if input.keyword("where") {
        source.push_str(&format!(" WHERE {}", compiler.predicate(&mut input)?));
    }
    if compiler.aggregate {
        return Err(Error::new("aggregate in WHERE or JOIN ON"));
    }
    let source_params = compiler.params.clone();
    let projection = compiler.selection(&mut selection)?;
    let projected_params = compiler.params.clone();
    let grouped = input.keyword("group");
    if grouped {
        input.require_keyword("by")?;
        let mut fields = vec![compiler.scalar(&mut input)?];
        while input.symbol(",") {
            fields.push(compiler.scalar(&mut input)?);
        }
        source.push_str(&format!(" GROUP BY {}", fields.join(", ")));
    }
    let having = input.keyword("having");
    if having {
        if !grouped {
            return Err(Error::new("HAVING without GROUP BY"));
        }
        source.push_str(&format!(" HAVING {}", compiler.predicate(&mut input)?));
    }
    let mut order = String::new();
    if input.keyword("order") {
        input.require_keyword("by")?;
        let mut fields = vec![compiler.order(&mut input)?];
        while input.symbol(",") {
            fields.push(compiler.order(&mut input)?);
        }
        order = format!(" ORDER BY {}", fields.join(", "));
    }
    input.finish()?;
    let fetch = compiler.fetch.take();
    if fetch.is_some()
        && (grouped
            || compiler.aggregate
            || !matches!(projection.as_slice(), [(Value::Entity(0), None)]))
    {
        return Err(Error::new(
            "JOIN FETCH requires an ungrouped root entity projection",
        ));
    }
    if fetch.is_none()
        && compiler.collection_join
        && matches!(projection.as_slice(), [(Value::Entity(_), _)])
    {
        return Err(Error::new(
            "entity projection over a collection join needs result identity de-duplication",
        ));
    }
    let count = if fetch.is_some() || grouped || compiler.aggregate {
        None
    } else {
        let (target, parameters) = if distinct {
            match projection.as_slice() {
                [(Value::Entity(index), _)] => (compiler.id(*index)?, source_params),
                [(Value::Scalar(sql), _)] => (sql.clone(), projected_params),
                _ => {
                    return Err(Error::new(
                        "distinct tuple projection requires an explicit count plan",
                    ));
                }
            }
        } else {
            (compiler.id(0)?, source_params)
        };
        let distinct = if distinct { "DISTINCT " } else { "" };
        Some(Statement {
            sql: format!("SELECT COUNT({distinct}{target}) {source}"),
            parameters,
        })
    };
    let mut projection = compiler.selections_sql(&projection)?;
    if fetch.is_some() {
        projection.push_str(", ");
        projection.push_str(&compiler.selections_sql(&[(Value::Entity(1), None)])?);
    }
    let distinct = if distinct { "DISTINCT " } else { "" };
    Ok((
        Query {
            select: Statement {
                sql: format!("SELECT {distinct}{projection} {source}{order}"),
                parameters: compiler.params,
            },
            count,
        },
        fetch,
    ))
}
