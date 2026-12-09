//! The driver SPI (Spring: `io.r2dbc.spi.ConnectionFactory` / `Connection` / `Statement` /
//! `Result` / `Row`), reduced to what `DatabaseClient` needs. Results are buffered.

use std::collections::BTreeMap;

use ultrafast_jdbc::{DataAccessError, FromSql, SqlError, SqlValue};
use ultrafast_tx::{BoxFuture, TransactionDefinition};

use crate::binding::BindTarget;
use crate::parameter::Parameter;

/// Spring/R2DBC: `io.r2dbc.spi.Row`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Row {
    columns: Vec<(String, SqlValue)>,
}

impl Row {
    /// An empty row.
    pub fn new() -> Self {
        Row::default()
    }

    /// Adds a column (builder style, used by drivers and test fakes).
    pub fn with(mut self, name: &str, value: impl Into<SqlValue>) -> Self {
        self.columns.push((name.to_string(), value.into()));
        self
    }

    /// Number of columns.
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Whether the row has no columns.
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    /// Column names in order.
    pub fn column_names(&self) -> Vec<&str> {
        self.columns.iter().map(|(n, _)| n.as_str()).collect()
    }

    /// Raw value by case-insensitive name.
    pub fn value(&self, name: &str) -> Result<&SqlValue, DataAccessError> {
        self.columns
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
            .ok_or_else(|| {
                DataAccessError::InvalidResultSetAccess(format!("Invalid column name '{name}'"))
            })
    }

    /// Raw value by 0-based index.
    pub fn value_at(&self, index: usize) -> Result<&SqlValue, DataAccessError> {
        self.columns.get(index).map(|(_, v)| v).ok_or_else(|| {
            DataAccessError::InvalidResultSetAccess(format!("Invalid column index {index}"))
        })
    }

    /// Spring: `row.get(name, Type.class)`.
    pub fn get<T: FromSql>(&self, name: &str) -> Result<T, DataAccessError> {
        T::from_sql(self.value(name)?.clone())
    }

    /// Spring: `row.get(index, Type.class)`.
    pub fn get_at<T: FromSql>(&self, index: usize) -> Result<T, DataAccessError> {
        T::from_sql(self.value_at(index)?.clone())
    }
}

/// Builds a value from a [`Row`] (Spring: `DatabaseClient.GenericExecuteSpec#mapProperties`).
pub trait FromRow: Sized {
    /// Maps one row.
    fn from_row(row: &Row) -> Result<Self, DataAccessError>;
}

/// Spring: `Statement#returnGeneratedValues` and friends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatementOptions {
    /// Columns whose generated values are returned.
    pub generated_keys: Vec<String>,
}

impl StatementOptions {
    /// Spring: `statement.returnGeneratedValues(columns)`.
    pub fn return_generated_values(mut self, columns: &[&str]) -> Self {
        self.generated_keys = columns.iter().map(|c| c.to_string()).collect();
        self
    }
}

/// The values bound to a statement (Spring: the calls made on `Statement#bind`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatementBinds {
    /// By 0-based index.
    pub by_index: BTreeMap<usize, Parameter>,
    /// By name, in call order.
    pub by_name: Vec<(String, Parameter)>,
}

impl BindTarget for StatementBinds {
    fn bind_index(&mut self, index: usize, value: Parameter) {
        self.by_index.insert(index, value);
    }
    fn bind_name(&mut self, name: &str, value: Parameter) {
        self.by_name.push((name.to_string(), value));
    }
}

/// Spring/R2DBC: `io.r2dbc.spi.Result` (buffered).
#[derive(Clone, Debug, Default)]
pub struct StatementResult {
    /// The rows.
    pub rows: Vec<Row>,
    /// The update counts (Spring: `getRowsUpdated()`; may emit zero, one or many).
    pub rows_updated: Vec<u64>,
}

/// Spring/R2DBC: `io.r2dbc.spi.Connection`.
pub trait Connection: Send {
    /// Creates, binds and executes a statement.
    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        binds: &'a StatementBinds,
        options: &'a StatementOptions,
    ) -> BoxFuture<'a, Result<StatementResult, SqlError>>;

    /// Begins a transaction using the driver's isolation and read-only syntax.
    fn begin<'a>(
        &'a mut self,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), SqlError>> {
        Box::pin(async move {
            let mut sql = String::from("BEGIN");
            if let Some(level) = def.isolation.sql() {
                sql.push_str(" ISOLATION LEVEL ");
                sql.push_str(level);
            }
            if def.read_only {
                sql.push_str(" READ ONLY");
            }
            self.execute(
                &sql,
                &StatementBinds::default(),
                &StatementOptions::default(),
            )
            .await?;
            Ok(())
        })
    }

    /// Marks the connection as not reusable (it may still be inside a transaction).
    fn discard(&mut self) {}

    /// Spring: `Connection#close()`. The default drops the connection.
    fn close(self: Box<Self>) {}
}

/// Spring/R2DBC: `io.r2dbc.spi.ConnectionFactory`.
pub trait ConnectionFactory: Send + Sync + 'static {
    /// Spring: `getMetadata().getName()`, e.g. `PostgreSQL`.
    fn name(&self) -> &str;

    /// Spring: `create()`.
    fn create(&self) -> BoxFuture<'_, Result<Box<dyn Connection>, DataAccessError>>;
}
