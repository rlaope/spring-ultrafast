//! Bound SQL fragments shared by native and translated relationship plans.

use crate::{dialect::Dialect, jdbc::DataAccessError};

/// A column on the target table, or a join table with one key on each side.
#[derive(Clone, Copy)]
pub enum Relationship<'a> {
    ForeignKey(&'a str),
    JoinTable {
        table: &'a str,
        owner: &'a str,
        target: &'a str,
    },
}

fn validate(names: &[&str]) -> Result<(), DataAccessError> {
    if names.iter().all(|name| crate::sql::identifier(name)) {
        Ok(())
    } else {
        Err(DataAccessError::InvalidDataAccessApiUsage(
            "relationship requires simple lowercase identifiers".into(),
        ))
    }
}

/// Append a validated foreign-key predicate and order to a target SELECT.
/// `markers` belongs to the parameter planner, not application metadata.
pub fn foreign_filter(
    select: &mut String,
    foreign: &str,
    markers: &str,
    order: Option<(&str, bool)>,
    dialect: Dialect,
) -> Result<(), DataAccessError> {
    use std::fmt::Write;
    validate(&[foreign])?;
    let foreign = dialect.identifier(foreign);
    let _ = write!(select, " WHERE {foreign} IN ({markers})");
    if let Some((column, descending)) = order {
        validate(&[column])?;
        let direction = if descending { " DESC" } else { "" };
        let _ = write!(
            select,
            " ORDER BY {}{direction}",
            dialect.identifier(column)
        );
    }
    Ok(())
}

/// Plan an eager target projection, using the same foreign-key filter as `Repository::related`.
pub fn select(
    table: &str,
    columns: &[&str],
    id: &str,
    relationship: Relationship<'_>,
    marker: &str,
    order: Option<(&str, bool)>,
    dialect: Dialect,
) -> Result<String, DataAccessError> {
    validate(&[table, id])?;
    validate(columns)?;
    let quote = |name| dialect.identifier(name);
    let base = |qualified: bool| {
        columns
            .iter()
            .map(|col| {
                let ident = quote(col);
                if qualified {
                    format!("t.{ident}")
                } else {
                    ident
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let table = quote(table);
    match relationship {
        Relationship::ForeignKey(foreign) => {
            let mut select = format!("SELECT {} FROM {table}", base(false));
            foreign_filter(&mut select, foreign, marker, order, dialect)?;
            Ok(select)
        }
        Relationship::JoinTable {
            table: link,
            owner,
            target,
        } => {
            use std::fmt::Write;
            validate(&[link, owner, target])?;
            let (link, owner, target, id) = (quote(link), quote(owner), quote(target), quote(id));
            let mut select = format!(
                "SELECT {} FROM {link} j JOIN {table} t ON t.{id} = j.{target} WHERE j.{owner} = {marker}",
                base(true)
            );
            if let Some((column, descending)) = order {
                validate(&[column])?;
                let direction = if descending { " DESC" } else { "" };
                let _ = write!(select, " ORDER BY t.{}{direction}", quote(column));
            }
            Ok(select)
        }
    }
}
