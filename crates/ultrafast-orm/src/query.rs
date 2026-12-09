use crate::jdbc::{DataAccessError, SqlValue};
use crate::{EntityMapping, RepositorySql};

/// Spring Data `EscapeCharacter.DEFAULT`: escape wildcard and escape characters literally.
pub fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Spring Data derived query filter; emitted by `repository_trait`.
#[doc(hidden)]
pub enum Filter {
    Equal(&'static str, SqlValue),
    StartingWith(&'static str, String),
}

/// Spring Data derived result ordering; emitted by `repository_trait`.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Order(pub &'static str, pub bool);

impl RepositorySql {
    /// Spring Data derived SQL; metadata fields are validated before interpolation.
    #[doc(hidden)]
    pub(crate) fn derived(
        &self,
        mapping: EntityMapping,
        filters: Vec<Filter>,
        order: Option<Order>,
    ) -> Result<(String, String, Vec<SqlValue>), DataAccessError> {
        let validate = |col| {
            if mapping.columns.contains(&col) {
                Ok(())
            } else {
                Err(DataAccessError::InvalidDataAccessApiUsage(format!(
                    "unmapped query column {col}"
                )))
            }
        };
        let mut args = Vec::new();
        let mut clauses = Vec::new();
        for filter in filters {
            match filter {
                Filter::Equal(col, value) => {
                    validate(col)?;
                    let col = self.identifier(col);
                    if value.is_null() {
                        clauses.push(format!("{col} IS NULL"));
                    } else {
                        clauses.push(format!("{col} = ?"));
                        args.push(value);
                    }
                }
                Filter::StartingWith(col, prefix) => {
                    validate(col)?;
                    clauses.push(format!(
                        "{} LIKE ? ESCAPE {}",
                        self.identifier(col),
                        self.dialect.like_escape()
                    ));
                    args.push(format!("{}%", escape_like(&prefix)).into());
                }
            }
        }
        let condition = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        let count = format!("SELECT count(*) FROM {}{condition}", self.table());
        let mut select = self.find_all();
        select.push_str(&condition);
        if let Some(Order(col, desc)) = order {
            validate(col)?;
            let direction = if desc { " DESC" } else { "" };
            select.push_str(&format!(" ORDER BY {}{direction}", self.identifier(col)));
        }
        Ok((select, count, args))
    }
}
