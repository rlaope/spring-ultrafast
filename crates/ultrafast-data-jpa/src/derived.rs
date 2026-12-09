//! Parameterized SQL rendering of supported Spring Data PartTree queries.

use std::fmt;
use ultrafast_orm::{Pageable, dialect::Dialect, escape_like, jdbc::SqlValue};

use crate::{
    dialect::Binds,
    jpql::{Entity, diagnostic, quote_ident},
    part_tree::{Direction, IgnoreCase, Kind, Operator, PartTree},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Scalar,
    Text,
    Boolean,
}

/// Java field types that affect query rendering. Physical names come from `Entity`.
#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    pub property: &'a str,
    pub kind: FieldKind,
}

#[derive(Debug)]
pub enum Argument {
    Scalar(SqlValue),
    Collection(Vec<SqlValue>),
}

#[derive(Debug)]
pub struct Statement {
    pub sql: String,
    pub count_sql: Option<String>,
    pub args: Vec<SqlValue>,
}

#[derive(Debug)]
pub struct Error(String);
impl Error {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
    pub fn at(&self, file: &str, line: usize) -> String {
        diagnostic(
            "UF0201",
            &format!("derived repository query: {self}"),
            file,
            line,
        )
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<crate::jpql::Error> for Error {
    fn from(error: crate::jpql::Error) -> Self {
        Self(error.to_string())
    }
}

#[derive(Debug)]
struct Predicate {
    field: String,
    op: Operator,
    upper: bool,
}

#[derive(Debug)]
pub struct DerivedQuery {
    dialect: Dialect,
    table: String,
    columns: String,
    id: String,
    tree: PartTree,
    groups: Vec<Vec<Predicate>>,
    order: String,
}

impl DerivedQuery {
    /// Resolve every property and reject unsupported JPA operators before code generation.
    /// A property path is supported only if metadata maps it to a single column.
    pub fn compile(method: &str, entity: &Entity<'_>, fields: &[Field<'_>]) -> Result<Self, Error> {
        Self::compile_for_dialect(method, entity, fields, Dialect::default())
    }

    pub fn compile_for_dialect(
        method: &str,
        entity: &Entity<'_>,
        fields: &[Field<'_>],
        dialect: Dialect,
    ) -> Result<Self, Error> {
        let table = quote_ident(dialect, entity.table)?;
        let columns = entity
            .columns
            .iter()
            .map(|(_, col)| quote_ident(dialect, col))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let column = |property: &str| {
            let mut mapped = entity.columns.iter().filter(|(name, _)| *name == property);
            let (_, column) = mapped
                .next()
                .ok_or_else(|| Error::new(format!("property {property} needs a column mapping")))?;
            if mapped.next().is_some() {
                return Err(Error::new(format!(
                    "ambiguous column mapping for {property}"
                )));
            }
            Ok(quote_ident(dialect, column)?)
        };
        let id = column(entity.id)?;
        let paths: Vec<_> = fields.iter().map(|field| field.property).collect();
        let tree = PartTree::parse(method, &paths)
            .map_err(|error| Error::new(format!("{method}: {error}")))?;
        if tree.kind == Kind::Delete {
            return Err(Error::new(
                "derived delete requires entity lifecycle callbacks",
            ));
        }
        let mut groups = Vec::new();
        for group in &tree.groups {
            let mut compiled = Vec::new();
            for part in group {
                let field = column(&part.property)?;
                let mut types = fields.iter().filter(|f| f.property == part.property);
                let kind = types
                    .next()
                    .ok_or_else(|| Error::new("query property has no field type"))?
                    .kind;
                if types.next().is_some() {
                    return Err(Error::new(format!(
                        "ambiguous field type for {}",
                        part.property
                    )));
                }
                let op = part.operator;
                use Operator::*;
                let like = matches!(
                    op,
                    Like | NotLike | StartingWith | EndingWith | NotContaining | Containing
                );
                let supports_case = like || matches!(op, Equals | Not | In | NotIn);
                if matches!(op, Exists | Near | Within | Regex | IsEmpty | IsNotEmpty) {
                    return Err(Error::new(format!("operator {op:?} for {}", part.property)));
                }
                if like && kind != FieldKind::Text
                    || matches!(op, True | False) && kind != FieldKind::Boolean
                {
                    return Err(Error::new(format!(
                        "operator {op:?} cannot act on a {kind:?} property"
                    )));
                }
                if part.ignore_case == IgnoreCase::Always
                    && (!supports_case || kind != FieldKind::Text)
                {
                    return Err(Error::new(format!(
                        "IgnoreCase on {} with {op:?}",
                        part.property
                    )));
                }
                let upper = supports_case
                    && kind == FieldKind::Text
                    && part.ignore_case != IgnoreCase::Never;
                compiled.push(Predicate { field, op, upper });
            }
            groups.push(compiled);
        }
        let order = tree
            .sort
            .iter()
            .map(|sort| {
                let dir = match sort.direction {
                    Direction::Asc => "ASC",
                    Direction::Desc => "DESC",
                };
                Ok(format!("{} {dir}", column(&sort.property)?))
            })
            .collect::<Result<Vec<_>, Error>>()?
            .join(", ");
        Ok(Self {
            dialect,
            table,
            columns,
            id,
            tree,
            groups,
            order,
        })
    }

    /// Specialize SQL for null equality arguments and collection arity. Values remain bound.
    pub fn bind(&self, input: &[Argument], page: Option<Pageable>) -> Result<Statement, Error> {
        if input.len() != self.tree.argument_count() {
            return Err(Error::new(format!(
                "expected {} arguments; got {}",
                self.tree.argument_count(),
                input.len()
            )));
        }
        if page.is_some() && self.tree.kind != Kind::Select {
            return Err(Error::new("paging is only valid for a selection"));
        }
        let mut args = Vec::new();
        let mut binds = Binds::new(self.dialect);
        let mut next = 0;
        let groups = self
            .groups
            .iter()
            .map(|group| {
                let predicates = group
                    .iter()
                    .map(|predicate| {
                        let arity = predicate.op.argument_count();
                        let rendered = predicate.render(
                            &input[next..next + arity],
                            &mut args,
                            &mut binds,
                            self.dialect,
                        );
                        next += arity;
                        rendered
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(format!("({})", predicates.join(" AND ")))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let where_clause = if groups.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", groups.join(" OR "))
        };
        let source = format!("FROM {}{where_clause}", self.table);
        let distinct = if self.tree.distinct { "DISTINCT " } else { "" };
        let count = format!("SELECT COUNT({distinct}{}) {source}", self.id);
        let (sql, count_sql) = match self.tree.kind {
            Kind::Count => (count, None),
            Kind::Exists => (format!("SELECT EXISTS (SELECT 1 {source})"), None),
            Kind::Select => {
                let mut sql = format!("SELECT {distinct}{} {source}", self.columns);
                if !self.order.is_empty() {
                    sql.push_str(&format!(" ORDER BY {}", self.order));
                }
                if let Some(page) = page {
                    let size = self.tree.limit.map_or(page.size(), i64::from);
                    // PartTreeJpaQuery restrictMaxResultsIfNecessary corrects the offset
                    // for a smaller First/Top limit on a later page.
                    let correction = if page.offset() > 0 {
                        page.size().saturating_sub(size).max(0)
                    } else {
                        0
                    };
                    sql.push_str(&self.dialect.page(size, page.offset() - correction));
                } else if let Some(size) = self.tree.limit {
                    sql.push_str(&format!(" LIMIT {size}"));
                }
                (sql, Some(count))
            }
            Kind::Delete => {
                return Err(Error::new(
                    "derived delete requires entity lifecycle callbacks",
                ));
            }
        };
        Ok(Statement {
            sql,
            count_sql,
            args,
        })
    }
}

fn param(
    args: &mut Vec<SqlValue>,
    binds: &mut Binds,
    value: SqlValue,
    upper: bool,
) -> Result<String, Error> {
    // PostgreSQL's wire protocol has a 16-bit argument count.
    if args.len() >= u16::MAX.into() {
        return Err(Error::new("too many bound query values"));
    }
    if upper && !matches!(value, SqlValue::Text(_) | SqlValue::Null) {
        return Err(Error::new("IgnoreCase requires a text argument"));
    }
    let marker = binds.marker(args.len());
    args.push(value);
    Ok(if upper {
        format!("UPPER({marker})")
    } else {
        marker
    })
}

impl Predicate {
    fn render(
        &self,
        input: &[Argument],
        args: &mut Vec<SqlValue>,
        binds: &mut Binds,
        dialect: Dialect,
    ) -> Result<String, Error> {
        use Operator::*;
        let scalar = |index: usize| match input.get(index) {
            Some(Argument::Scalar(value)) => Ok(value),
            _ => Err(Error::new(format!(
                "{:?} requires a scalar argument",
                self.op
            ))),
        };
        let field = if self.upper {
            format!("UPPER({})", self.field)
        } else {
            self.field.clone()
        };
        let mut binding = |args: &mut Vec<SqlValue>, index| {
            param(args, binds, scalar(index)?.clone(), self.upper)
        };
        Ok(match self.op {
            IsNull => format!("{field} IS NULL"),
            IsNotNull => format!("{field} IS NOT NULL"),
            True => format!("{field} = TRUE"),
            False => format!("{field} = FALSE"),
            Equals | Not if scalar(0)?.is_null() => {
                let not = if self.op == Not { " NOT" } else { "" };
                format!("{} IS{not} NULL", self.field)
            }
            Equals | Not | LessThan | GreaterThan | LessThanEqual | GreaterThanEqual | Before
            | After => {
                let op = match self.op {
                    Equals => "=",
                    Not => "<>",
                    LessThan | Before => "<",
                    GreaterThan | After => ">",
                    LessThanEqual => "<=",
                    GreaterThanEqual => ">=",
                    _ => unreachable!(),
                };
                format!("{field} {op} {}", binding(args, 0)?)
            }
            Between => format!(
                "{field} BETWEEN {} AND {}",
                binding(args, 0)?,
                binding(args, 1)?
            ),
            In | NotIn => {
                let values = match &input[0] {
                    Argument::Collection(values) => values.as_slice(),
                    Argument::Scalar(SqlValue::Null) => &[SqlValue::Null],
                    _ => return Err(Error::new("IN requires a collection argument")),
                };
                let not = self.op == NotIn;
                if values.is_empty() {
                    if not { "TRUE".into() } else { "FALSE".into() }
                } else {
                    let params = values
                        .iter()
                        .map(|value| param(args, binds, value.clone(), self.upper))
                        .collect::<Result<Vec<_>, _>>()?
                        .join(", ");
                    let op = if not { "NOT IN" } else { "IN" };
                    format!("{field} {op} ({params})")
                }
            }
            Like | NotLike | StartingWith | EndingWith | Containing | NotContaining => {
                let value = match scalar(0)? {
                    SqlValue::Text(value) => SqlValue::Text(match self.op {
                        StartingWith => format!("{}%", escape_like(value)),
                        EndingWith => format!("%{}", escape_like(value)),
                        Containing | NotContaining => format!("%{}%", escape_like(value)),
                        _ => value.clone(),
                    }),
                    SqlValue::Null => SqlValue::Null,
                    _ => return Err(Error::new("LIKE requires a text argument")),
                };
                let op = if matches!(self.op, NotLike | NotContaining) {
                    "NOT LIKE"
                } else {
                    "LIKE"
                };
                format!(
                    "{field} {op} {} ESCAPE {}",
                    param(args, binds, value, self.upper)?,
                    dialect.like_escape()
                )
            }
            _ => {
                return Err(Error::new(format!(
                    "unsupported JPA predicate {:?}",
                    self.op
                )));
            }
        })
    }
}
