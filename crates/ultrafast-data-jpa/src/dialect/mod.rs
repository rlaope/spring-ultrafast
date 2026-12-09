//! Dialect-aware bind marker rendering for generated JPQL and derived queries. The compiler
//! supplies parameter indices, not SQL text to be searched or replaced.

use ultrafast_orm::{
    dialect::Dialect,
    jdbc::{DataAccessError, DatabaseDriver, SqlValue},
};

/// Tracks placeholder occurrences in render order, independently for each plan
/// (e.g. main SELECT vs. its count query).
pub struct Binds {
    dialect: Dialect,
    indices: Vec<usize>,
}

impl Binds {
    pub fn new(dialect: Dialect) -> Self {
        Self {
            dialect,
            indices: Vec::new(),
        }
    }

    /// Returns a marker and records where its value is taken from in the method arguments.
    pub fn marker(&mut self, source_index: usize) -> String {
        self.indices.push(source_index);
        match self.dialect.0 {
            DatabaseDriver::PostgreSql => format!("${}", self.indices.len()),
            _ => "?".into(),
        }
    }

    pub fn values(&self, args: &[SqlValue]) -> Result<Vec<SqlValue>, DataAccessError> {
        self.indices
            .iter()
            .map(|&index| {
                args.get(index).cloned().ok_or_else(|| {
                    DataAccessError::InvalidDataAccessResourceUsage(format!(
                        "Missing JPA bind argument at index {index}"
                    ))
                })
            })
            .collect()
    }
}
