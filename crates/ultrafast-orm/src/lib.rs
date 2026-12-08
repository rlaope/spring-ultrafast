//! Replaces Spring Framework's `spring-orm` module.
//!
//! Compile-time entity mapping and transaction-aware access via `ultrafast-jdbc`.

pub use ultrafast_jdbc as jdbc;

mod repository;
mod sql;
pub use repository::Repository;
pub use sql::RepositorySql;

/// The physical layout of an entity. Relationship fields are not bound as columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntityMapping {
    pub table: &'static str,
    pub columns: &'static [&'static str],
    pub id: &'static str,
    pub generated: bool,
}

/// Maps an owned Rust entity to an ordered, parameterized row.
pub trait Entity: Sized {
    const MAPPING: EntityMapping;
    fn from_row(row: &jdbc::Row<'_>) -> Result<Self, jdbc::DataAccessError>;
    fn values(&self) -> Vec<jdbc::SqlValue>;
}
