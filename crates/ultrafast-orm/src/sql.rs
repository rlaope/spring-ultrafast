use std::collections::HashSet;

use crate::jdbc::DataAccessError;
use crate::{Entity, EntityMapping, dialect::Dialect, jdbc::DatabaseDriver};

/// Parameterized statements for one validated mapping.
#[derive(Debug, Clone)]
pub struct RepositorySql {
    mapping: EntityMapping,
    id_index: usize,
    pub(crate) dialect: Dialect,
}

impl RepositorySql {
    /// Validates and stores the table and column mapping of `E`.
    pub fn for_entity<E: Entity>() -> Result<Self, DataAccessError> {
        Self::new(E::MAPPING)
    }

    /// Accepts simple, unquoted lowercase PostgreSQL identifiers only.
    pub fn new(mapping: EntityMapping) -> Result<Self, DataAccessError> {
        Self::for_dialect(mapping, Dialect::default())
    }

    pub fn for_dialect(mapping: EntityMapping, dialect: Dialect) -> Result<Self, DataAccessError> {
        let mut columns = HashSet::new();
        if !identifier(mapping.table)
            || !identifier(mapping.id)
            || !mapping
                .columns
                .iter()
                .all(|&c| identifier(c) && columns.insert(c))
        {
            return Err(DataAccessError::InvalidDataAccessApiUsage(
                "ORM mapping requires simple lowercase identifiers and unique columns".into(),
            ));
        }
        let id_index = mapping
            .columns
            .iter()
            .position(|&c| c == mapping.id)
            .ok_or_else(|| {
                DataAccessError::InvalidDataAccessApiUsage(
                    "ORM mapping must include its id column".into(),
                )
            })?;
        Ok(Self {
            mapping,
            id_index,
            dialect,
        })
    }

    pub(crate) fn identifier(&self, name: &str) -> String {
        // Preserve PostgreSQL's historical rendering for validated lowercase mappings.
        if self.dialect.0 == DatabaseDriver::PostgreSql {
            name.to_owned()
        } else {
            self.dialect.identifier(name)
        }
    }

    pub(crate) fn table(&self) -> String {
        self.identifier(self.mapping.table)
    }

    fn id(&self) -> String {
        self.identifier(self.mapping.id)
    }

    /// Index of the primary key in the ordered mapping and bound value list.
    pub fn id_index(&self) -> usize {
        self.id_index
    }

    /// Selects every mapped column in declaration order.
    pub fn find_all(&self) -> String {
        format!(
            "SELECT {} FROM {}",
            self.mapping
                .columns
                .iter()
                .map(|col| self.identifier(col))
                .collect::<Vec<_>>()
                .join(", "),
            self.table()
        )
    }

    /// Selects at most the row identified by one primary-key binding.
    pub fn find_by_id(&self) -> String {
        format!("{} WHERE {} = ?", self.find_all(), self.id())
    }

    /// Deletes the row identified by one primary-key binding.
    pub fn delete(&self) -> String {
        format!("DELETE FROM {} WHERE {} = ?", self.table(), self.id())
    }

    /// Inserts a row; a generated primary key is returned rather than bound.
    pub fn insert(&self) -> String {
        let columns: Vec<_> = self
            .mapping
            .columns
            .iter()
            .enumerate()
            .filter(|(idx, _)| !self.mapping.generated || *idx != self.id_index)
            .map(|(_, &col)| self.identifier(col))
            .collect();
        let mut sql = if columns.is_empty() {
            if self.dialect.is_mysql() {
                format!("INSERT INTO {} () VALUES ()", self.table())
            } else {
                format!("INSERT INTO {} DEFAULT VALUES", self.table())
            }
        } else {
            let params = vec!["?"; columns.len()].join(", ");
            format!(
                "INSERT INTO {} ({}) VALUES ({params})",
                self.table(),
                columns.join(", ")
            )
        };
        if self.mapping.generated {
            if self.dialect.0 == DatabaseDriver::PostgreSql {
                sql.push_str(" RETURNING ");
                sql.push_str(self.mapping.id);
            } else if let Some(returning) = self.dialect.identity_returning(self.mapping.id) {
                sql.push_str(&returning);
            }
        }
        sql
    }

    /// Spring Data save with an assigned primary key: atomically insert or update.
    pub(crate) fn upsert(&self) -> String {
        let assignments: Vec<_> = self
            .mapping
            .columns
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != self.id_index)
            .map(|(_, col)| {
                let col = self.identifier(col);
                format!("{col} = EXCLUDED.{col}")
            })
            .collect();
        let action = if assignments.is_empty() {
            "DO NOTHING".into()
        } else {
            format!("DO UPDATE SET {}", assignments.join(", "))
        };
        format!("{} ON CONFLICT ({}) {action}", self.insert(), self.id())
    }

    /// Updates non-key columns in declaration order, then binds the id.
    /// An entity with no mutable columns has no update statement.
    pub fn update(&self) -> Option<String> {
        let assignments: Vec<_> = self
            .mapping
            .columns
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != self.id_index)
            .map(|(_, col)| format!("{} = ?", self.identifier(col)))
            .collect();
        (!assignments.is_empty()).then(|| {
            format!(
                "UPDATE {} SET {} WHERE {} = ?",
                self.table(),
                assignments.join(", "),
                self.id(),
            )
        })
    }
}

pub(crate) fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 63
        && matches!(bytes.next(), Some(b'a'..=b'z' | b'_'))
        && bytes.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
