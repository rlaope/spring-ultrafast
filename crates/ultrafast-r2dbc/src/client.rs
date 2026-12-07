//! Spring: `DatabaseClient` / `DefaultDatabaseClient` (fluent API).

use std::collections::BTreeMap;
use std::sync::Arc;

use ultrafast_jdbc::translate::translate;
use ultrafast_jdbc::{DataAccessError, SqlStateSqlExceptionTranslator, SqlValue};
use ultrafast_tx::sync;

use crate::binding::{BindMarkersFactory, BindMarkersFactoryResolver, BindTarget};
use crate::named::{MapBindParameterSource, parse_sql_statement, substitute_parsed};
use crate::parameter::Parameter;
use crate::spi::{
    Connection, ConnectionFactory, FromRow, Row, StatementBinds, StatementOptions, StatementResult,
};
use crate::tx::{ConnectionHolder, resource_key};

/// A shared connection factory.
pub type SharedConnectionFactory = Arc<dyn ConnectionFactory>;

/// Spring: `DatabaseClient.Builder`.
pub struct DatabaseClientBuilder {
    cf: Option<SharedConnectionFactory>,
    bind_markers: Option<BindMarkersFactory>,
    named_parameters: bool,
}

impl DatabaseClientBuilder {
    /// Spring: `connectionFactory(cf)`.
    pub fn connection_factory(mut self, cf: SharedConnectionFactory) -> Self {
        self.cf = Some(cf);
        self
    }

    /// Spring: `bindMarkers(factory)`.
    pub fn bind_markers(mut self, f: BindMarkersFactory) -> Self {
        self.bind_markers = Some(f);
        self
    }

    /// Spring: `namedParameters(boolean)`.
    pub fn named_parameters(mut self, enabled: bool) -> Self {
        self.named_parameters = enabled;
        self
    }

    /// Spring: `build()`. Panics without a connection factory (`Assert.notNull`).
    pub fn build(self) -> Result<DatabaseClient, DataAccessError> {
        let cf = self.cf.expect("ConnectionFactory must not be null");
        let markers = match self.bind_markers {
            Some(m) => m,
            None if self.named_parameters => BindMarkersFactoryResolver::resolve(&*cf)?,
            None => BindMarkersFactory::anonymous("?"),
        };
        Ok(DatabaseClient {
            inner: Arc::new(Inner {
                cf,
                markers,
                named_parameters: self.named_parameters,
            }),
        })
    }
}

struct Inner {
    cf: SharedConnectionFactory,
    markers: BindMarkersFactory,
    named_parameters: bool,
}

/// Spring: `DatabaseClient`. Joins the transaction bound by [`crate::R2dbcTransactionManager`].
#[derive(Clone)]
pub struct DatabaseClient {
    inner: Arc<Inner>,
}

impl DatabaseClient {
    /// Spring: `DatabaseClient.create(connectionFactory)`.
    pub fn create(cf: SharedConnectionFactory) -> Result<DatabaseClient, DataAccessError> {
        Self::builder().connection_factory(cf).build()
    }

    /// Spring: `DatabaseClient.builder()`.
    pub fn builder() -> DatabaseClientBuilder {
        DatabaseClientBuilder {
            cf: None,
            bind_markers: None,
            named_parameters: true,
        }
    }

    /// Spring: `getConnectionFactory()`.
    pub fn connection_factory(&self) -> &SharedConnectionFactory {
        &self.inner.cf
    }

    /// Spring: `sql(String)`. Panics on blank SQL (`Assert.hasText`).
    pub fn sql(&self, sql: &str) -> ExecuteSpec {
        assert!(!sql.trim().is_empty(), "SQL must not be null or empty");
        let owned = sql.to_string();
        self.sql_supplier(move || owned.clone())
    }

    /// Spring: `sql(Supplier<String>)`: invoked at each execution, not at declaration.
    pub fn sql_supplier(&self, f: impl Fn() -> String + Send + Sync + 'static) -> ExecuteSpec {
        ExecuteSpec {
            client: self.clone(),
            sql: Arc::new(f),
            by_index: BTreeMap::new(),
            by_name: Vec::new(),
            options: StatementOptions::default(),
        }
    }

    pub(crate) async fn run(
        &self,
        sql: &str,
        binds: &StatementBinds,
        options: &StatementOptions,
    ) -> Result<StatementResult, DataAccessError> {
        let to_err = |ex: ultrafast_jdbc::SqlError| {
            translate(&SqlStateSqlExceptionTranslator, "execute", Some(sql), &ex)
        };
        // Spring: ConnectionFactoryUtils.getConnection joins a bound transaction.
        if let Some(holder) =
            sync::get_resource_as::<ConnectionHolder>(resource_key(&self.inner.cf))
        {
            let mut guard = holder.conn.lock().await;
            let conn = guard.as_mut().ok_or_else(|| {
                DataAccessError::CannotGetJdbcConnection("Connection already released".into())
            })?;
            return conn.execute(sql, binds, options).await.map_err(to_err);
        }
        let mut guard = ConnGuard(Some(self.inner.cf.create().await?));
        let conn = guard.0.as_mut().expect("connection present");
        conn.execute(sql, binds, options).await.map_err(to_err)
    }
}

/// Closes the connection exactly once, on completion, error or cancellation.
struct ConnGuard(Option<Box<dyn Connection>>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            c.close();
        }
    }
}

/// Spring: `DatabaseClient.GenericExecuteSpec`. Immutable: every call returns a new spec.
#[derive(Clone)]
pub struct ExecuteSpec {
    client: DatabaseClient,
    sql: Arc<dyn Fn() -> String + Send + Sync>,
    by_index: BTreeMap<usize, Parameter>,
    by_name: Vec<(String, Parameter)>,
    options: StatementOptions,
}

impl ExecuteSpec {
    /// Spring: `bind(int, Object)`. Panics on a null value (use [`Self::bind_null`]).
    pub fn bind(mut self, index: usize, value: impl Into<SqlValue>) -> Self {
        let value = value.into();
        assert!(
            value != SqlValue::Null,
            "Value at index {index} must not be null. Use bindNull(…) instead."
        );
        self.by_index.insert(index, Parameter::of(value));
        self
    }

    /// Spring: `bind(int, Parameter)`.
    pub fn bind_parameter(mut self, index: usize, value: Parameter) -> Self {
        self.by_index.insert(index, value);
        self
    }

    /// Spring: `bind(String, Object)`.
    pub fn bind_name(self, name: &str, value: impl Into<SqlValue>) -> Self {
        let value = value.into();
        assert!(
            value != SqlValue::Null,
            "Value for parameter {name} must not be null. Use bindNull(…) instead."
        );
        self.bind_name_parameter(name, Parameter::of(value))
    }

    /// Spring: `bind(String, Parameter)`; collections expand for `IN (:ids)`.
    pub fn bind_name_parameter(mut self, name: &str, value: Parameter) -> Self {
        assert!(
            !name.trim().is_empty(),
            "Parameter name must not be null or empty"
        );
        match self.by_name.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value,
            None => self.by_name.push((name.to_string(), value)),
        }
        self
    }

    /// Spring: `bindNull(int, Class)`.
    pub fn bind_null<T: ?Sized>(self, index: usize) -> Self {
        self.bind_parameter(index, Parameter::null::<T>())
    }

    /// Spring: `bindNull(String, Class)`.
    pub fn bind_null_name<T: ?Sized>(self, name: &str) -> Self {
        self.bind_name_parameter(name, Parameter::null::<T>())
    }

    /// Spring: `bindValues(List)`.
    pub fn bind_values(mut self, values: Vec<Parameter>) -> Self {
        for (i, v) in values.into_iter().enumerate() {
            self = self.bind_parameter(i, v);
        }
        self
    }

    /// Spring: `bindValues(Map)`.
    pub fn bind_map(mut self, values: Vec<(&str, Parameter)>) -> Self {
        for (n, v) in values {
            self = self.bind_name_parameter(n, v);
        }
        self
    }

    /// Spring: `bindProperties(Object)`.
    pub fn bind_properties(self, source: &impl Properties) -> Self {
        let mut spec = self;
        for (n, v) in source.properties() {
            spec = spec.bind_name_parameter(&n, v);
        }
        spec
    }

    /// Spring: `filter(StatementFilterFunction)`.
    pub fn filter(mut self, f: impl FnOnce(StatementOptions) -> StatementOptions) -> Self {
        self.options = f(self.options);
        self
    }

    /// Spring: `map(Function<Row, R>)`.
    pub fn map<T, F>(self, f: F) -> RowsSpec<T>
    where
        F: Fn(&Row) -> Result<T, DataAccessError> + Send + Sync + 'static,
    {
        RowsSpec {
            spec: self,
            mapper: Arc::new(f),
        }
    }

    /// Spring: `mapProperties(Class)`.
    pub fn map_properties<T: FromRow + 'static>(self) -> RowsSpec<T> {
        self.map(T::from_row)
    }

    /// Spring: `fetch()` (rows as [`Row`]).
    pub fn fetch(self) -> RowsSpec<Row> {
        self.map(|r| Ok(r.clone()))
    }

    /// Spring: `fetch().rowsUpdated()`.
    pub async fn rows_updated(&self) -> Result<u64, DataAccessError> {
        let (_, res) = self.execute().await?;
        Ok(res.rows_updated.iter().sum())
    }

    /// Spring: `then()`: executes and discards the result.
    pub async fn then(&self) -> Result<(), DataAccessError> {
        self.execute().await.map(|_| ())
    }

    async fn execute(&self) -> Result<(String, StatementResult), DataAccessError> {
        let sql = (self.sql)();
        if sql.trim().is_empty() {
            return Err(DataAccessError::InvalidDataAccessApiUsage(
                "SQL returned by supplier must not be empty".into(),
            ));
        }
        let inner = &self.client.inner;
        let mut statement = StatementBinds::default();
        let sql_to_run = if inner.named_parameters {
            let parsed = parse_sql_statement(&sql)?;
            let mut names: Vec<&str> = Vec::new();
            for n in parsed.parameter_names() {
                if !names.contains(&n.as_str()) {
                    names.push(n);
                }
            }
            let mut by_name_left: Vec<&(String, Parameter)> = self.by_name.iter().collect();
            let mut by_index_left = self.by_index.clone();
            let mut source = MapBindParameterSource::new();
            for (idx, name) in names.iter().enumerate() {
                if let Some(pos) = by_name_left.iter().position(|(n, _)| n == name) {
                    source = source.add(name, by_name_left.remove(pos).1.clone());
                } else if let Some(p) = by_index_left.remove(&idx) {
                    source = source.add(name, p);
                }
            }
            let op = substitute_parsed(&parsed, &inner.markers, source);
            op.bind_to(&mut statement)?;
            for (i, p) in by_index_left {
                statement.bind_index(i, p);
            }
            for (n, p) in by_name_left {
                statement.bind_name(n, p.clone());
            }
            op.to_query().to_string()
        } else {
            statement.by_index = self.by_index.clone();
            statement.by_name = self.by_name.clone();
            sql
        };
        let res = self
            .client
            .run(&sql_to_run, &statement, &self.options)
            .await?;
        Ok((sql_to_run, res))
    }
}

/// Spring: bean-property binding (`bindProperties`). Implemented by hand or by a derive.
pub trait Properties {
    /// Property name and value pairs; a `None` property is a typed null.
    fn properties(&self) -> Vec<(String, Parameter)>;
}

type Mapper<T> = Arc<dyn Fn(&Row) -> Result<T, DataAccessError> + Send + Sync>;

/// Spring: `FetchSpec<T>` / `RowsFetchSpec<T>`.
#[derive(Clone)]
pub struct RowsSpec<T> {
    spec: ExecuteSpec,
    mapper: Mapper<T>,
}

impl<T> RowsSpec<T> {
    /// Spring: `all()`.
    pub async fn all(&self) -> Result<Vec<T>, DataAccessError> {
        let (_, res) = self.spec.execute().await?;
        res.rows.iter().map(|r| (self.mapper)(r)).collect()
    }

    /// Spring: `first()`: the first row, if any.
    pub async fn first(&self) -> Result<Option<T>, DataAccessError> {
        let (_, res) = self.spec.execute().await?;
        res.rows.first().map(|r| (self.mapper)(r)).transpose()
    }

    /// Spring: `one()`: zero or one row; more is an `IncorrectResultSize` error.
    pub async fn one(&self) -> Result<Option<T>, DataAccessError> {
        let (_, res) = self.spec.execute().await?;
        match res.rows.len() {
            0 => Ok(None),
            1 => (self.mapper)(&res.rows[0]).map(Some),
            n => Err(DataAccessError::IncorrectResultSize {
                expected: 1,
                actual: Some(n),
            }),
        }
    }

    /// Spring: `rowsUpdated()`.
    pub async fn rows_updated(&self) -> Result<u64, DataAccessError> {
        self.spec.rows_updated().await
    }
}
