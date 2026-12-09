//! `ultrafast-r2dbc`: spring-ultrafast's replacement for Spring Framework's `spring-r2dbc`.
//!
//! * [`DatabaseClient`]: the fluent `sql().bind().fetch().all()/one()/first()/rows_updated()`
//!   API with named parameters, `IN (:list)` expansion and row mapping.
//! * [`binding`]: bind markers (`$1`, `?`, `@P0`) and their per-driver resolver.
//! * [`R2dbcTransactionManager`]: a `ultrafast-tx` transaction manager; a [`DatabaseClient`]
//!   inside `#[transactional]` joins the surrounding transaction.
//! * [`postgres::PostgresConnectionFactory`]: the PostgreSQL driver (sqlx pool).

pub mod binding;
pub mod client;
pub mod mysql;
pub mod named;
pub mod parameter;
pub mod postgres;
pub mod spi;
pub mod tx;

pub use binding::{
    BindMarker, BindMarkers, BindMarkersFactory, BindMarkersFactoryResolver, BindTarget, Binding,
    Bindings, MutableBindings,
};
pub use client::{
    DatabaseClient, DatabaseClientBuilder, ExecuteSpec, Properties, RowsSpec,
    SharedConnectionFactory,
};
pub use named::{
    MapBindParameterSource, ParsedSql, PreparedOperation, parse_sql_statement,
    substitute_named_parameters,
};
pub use parameter::{ParamValue, Parameter};
pub use postgres::PostgresConnectionFactory;
pub use spi::{
    Connection, ConnectionFactory, FromRow, Row, StatementBinds, StatementOptions, StatementResult,
};
pub use tx::{ConnectionHolder, R2dbcTransactionManager};
pub use ultrafast_jdbc::{DataAccessError, SqlValue};
