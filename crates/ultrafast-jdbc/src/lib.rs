//! Replaces Spring Framework's `spring-jdbc` module.
//!
//! Relational data access over `sqlx` (PostgreSQL): [`JdbcTemplate`],
//! [`NamedParameterJdbcTemplate`], [`RowMapper`], [`SimpleJdbcInsert`], [`KeyHolder`],
//! [`DataSource`] (configured from the Environment), [`DataSourceTransactionManager`]
//! (the `PlatformTransactionManager` behind `#[transactional]`), and SQLSTATE translation
//! into Spring's `DataAccessException` hierarchy ([`ultrafast_tx::DataAccessError`]).
//!
//! Statements use JDBC `?` placeholders (or `:name` with the named template); they are
//! renumbered to PostgreSQL `$n`. Inside a transaction, every template call runs on the
//! connection bound to it (Spring: `DataSourceUtils.getConnection`).
//!
//! Registering the transaction manager as a bean:
//!
//! ```text
//! #[configuration]
//! impl DataConfig {
//!     #[bean]
//!     fn data_source(&self, env: Arc<StandardEnvironment>) -> Result<DataSource, DataAccessError> {
//!         DataSource::from_environment(&env)
//!     }
//!     #[bean(provides(dyn PlatformTransactionManager))]
//!     fn transaction_manager(&self, ds: Arc<DataSource>) -> DataSourceTransactionManager {
//!         DataSourceTransactionManager::new((*ds).clone())
//!     }
//! }
//! ```

mod backend;
pub mod datasource;
pub mod driver;
pub use driver::{DatabaseDriver, DatabaseUrl};
pub mod h2;
pub mod mysql;
pub mod named;
pub mod named_template;
pub mod template;
pub mod translate;
pub mod value;

pub use datasource::{ConnectionHolder, DEFAULT_URL, DataSource, DataSourceTransactionManager};
pub use named::{MapSqlParameterSource, ParamValue, ParsedSql, SqlParameterSource};
pub use named_template::NamedParameterJdbcTemplate;
pub use template::{
    ColumnMap, FromRow, JdbcTemplate, KeyHolder, Row, RowMapper, SimpleJdbcInsert, row_mapper,
    single_column, sqlx_row_mapper,
};
pub use translate::{
    SqlError, SqlExceptionTranslator, SqlStateSqlExceptionTranslator, translate_sqlx,
};
pub use ultrafast_tx::{DataAccessError, DataAccessUtils};
pub use value::{FromSql, SqlValue};
