//! Replaces Spring Framework's `spring-orm` module.
//!
//! Compile-time entity mapping and transaction-aware access via `ultrafast-jdbc`.

pub mod dialect;
pub use ultrafast_jdbc as jdbc;
pub use ultrafast_orm_macros::{entity, repository_trait};

extern crate self as ultrafast_orm;

mod page;
mod persistence;
pub use persistence::{ContextEntity, ContextError, ContextFuture, Managed, PersistenceContext};
mod query;
mod repository;
pub use page::{Page, Pageable};
pub use query::escape_like;
#[doc(hidden)]
pub use query::{Filter, Order};
pub mod relationship;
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

/// Spring Data entity information: typed access to a mapped primary key.
pub trait MappedEntity: Entity {
    /// Type of the primary key, excluding the `Option` used for unassigned keys.
    type Id: Clone + Into<jdbc::SqlValue> + jdbc::FromSql + Send + Sync;
    /// Returns the assigned primary key, if any.
    fn key(&self) -> Option<Self::Id>;
    /// Stores a primary key after a successful insert.
    fn set_id(&mut self, id: Self::Id);
}
