#![allow(non_snake_case)]
//! Ports of `DefaultDatabaseClientTests` (against a recording fake driver, in place of
//! Mockito) from Spring v7.0.11.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_jdbc::SqlError;
use ultrafast_r2dbc::{
    BindMarkersFactory, Connection, ConnectionFactory, DataAccessError, DatabaseClient, Parameter,
    Properties, Row, StatementBinds, StatementOptions, StatementResult,
};
use ultrafast_tx::BoxFuture;

#[derive(Default)]
struct Log {
    executed: Mutex<Vec<(String, StatementBinds)>>,
    closed: AtomicUsize,
    created: AtomicUsize,
    results: Mutex<Vec<Result<StatementResult, SqlError>>>,
    hang: std::sync::atomic::AtomicBool,
}

struct Fake(Arc<Log>, &'static str);
struct FakeConn(Arc<Log>);

impl Fake {
    fn new() -> (Arc<Fake>, Arc<Log>) {
        let log = Arc::new(Log::default());
        (Arc::new(Fake(log.clone(), "PostgreSQL")), log)
    }
}

impl ConnectionFactory for Fake {
    fn name(&self) -> &str {
        self.1
    }
    fn create(&self) -> BoxFuture<'_, Result<Box<dyn Connection>, DataAccessError>> {
        self.0.created.fetch_add(1, Ordering::SeqCst);
        let c = FakeConn(self.0.clone());
        Box::pin(async move { Ok(Box::new(c) as Box<dyn Connection>) })
    }
}

impl Connection for FakeConn {
    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        binds: &'a StatementBinds,
        _: &'a StatementOptions,
    ) -> BoxFuture<'a, Result<StatementResult, SqlError>> {
        self.0
            .executed
            .lock()
            .unwrap()
            .push((sql.to_string(), binds.clone()));
        let next = {
            let mut r = self.0.results.lock().unwrap();
            if r.is_empty() {
                Ok(StatementResult::default())
            } else {
                r.remove(0)
            }
        };
        let hang = self.0.hang.load(Ordering::SeqCst);
        Box::pin(async move {
            if hang {
                std::future::pending::<()>().await;
            }
            next
        })
    }
    fn close(self: Box<Self>) {
        self.0.closed.fetch_add(1, Ordering::SeqCst);
    }
}

fn client(named: bool) -> (DatabaseClient, Arc<Log>) {
    let (cf, log) = Fake::new();
    let c = DatabaseClient::builder()
        .connection_factory(cf)
        .named_parameters(named)
        .build()
        .unwrap();
    (c, log)
}

fn last(log: &Log) -> (String, StatementBinds) {
    log.executed
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("a statement")
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_null_values() {
    let (c, log) = client(false);
    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_null::<String>(0)
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_index[&0], Parameter::null::<String>());

    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_null_name::<String>("$1")
        .then()
        .await
        .unwrap();
    assert_eq!(
        last(&log).1.by_name,
        vec![("$1".to_string(), Parameter::null::<String>())]
    );
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_settable_values() {
    let (c, log) = client(false);
    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_parameter(0, Parameter::null::<String>())
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_index[&0], Parameter::null::<String>());
    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_name_parameter("$1", Parameter::null::<String>())
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_name[0].1, Parameter::null::<String>());
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_named_null_values() {
    let (c, log) = client(true);
    c.sql("SELECT * FROM table WHERE key = :key")
        .bind_null_name::<String>("key")
        .then()
        .await
        .unwrap();
    let (sql, binds) = last(&log);
    assert_eq!(sql, "SELECT * FROM table WHERE key = $1");
    assert_eq!(binds.by_index[&0], Parameter::null::<String>());
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_named_values_from_indexes() {
    let (c, log) = client(true);
    c.sql("SELECT id, name, manual FROM legoset WHERE name IN (:name)")
        .bind_parameter(0, Parameter::list(["unknown", "dunno", "other"]))
        .then()
        .await
        .unwrap();
    let (sql, binds) = last(&log);
    assert_eq!(
        sql,
        "SELECT id, name, manual FROM legoset WHERE name IN ($1, $2, $3)"
    );
    assert_eq!(binds.by_index[&0], Parameter::of("unknown"));
    assert_eq!(binds.by_index[&1], Parameter::of("dunno"));
    assert_eq!(binds.by_index[&2], Parameter::of("other"));
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_values() {
    let (c, log) = client(false);
    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_parameter(0, Parameter::of("foo"))
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_index[&0], Parameter::of("foo"));
    c.sql("SELECT * FROM table WHERE key = $1")
        .bind_name("$1", "foo")
        .then()
        .await
        .unwrap();
    assert_eq!(
        last(&log).1.by_name,
        vec![("$1".to_string(), Parameter::of("foo"))]
    );
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_named_values_by_index() {
    let (c, log) = client(true);
    c.sql("SELECT * FROM table WHERE key = :key")
        .bind_name("key", "foo")
        .then()
        .await
        .unwrap();
    let (sql, binds) = last(&log);
    assert_eq!(sql, "SELECT * FROM table WHERE key = $1");
    assert_eq!(binds.by_index[&0], Parameter::of("foo"));
}

struct ParameterBean {
    key: String,
}

impl Properties for ParameterBean {
    fn properties(&self) -> Vec<(String, Parameter)> {
        vec![("key".into(), Parameter::of(self.key.as_str()))]
    }
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_bean_by_index() {
    let (c, log) = client(true);
    c.sql("SELECT * FROM table WHERE key = :key")
        .bind_properties(&ParameterBean { key: "foo".into() })
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_index[&0], Parameter::of("foo"));
}

#[tokio::test]
async fn default_database_client_tests__execute_should_bind_record_by_index() {
    // Rust has no bean/record split: a tuple struct implements `Properties` the same way.
    struct ParameterRecord(String);
    impl Properties for ParameterRecord {
        fn properties(&self) -> Vec<(String, Parameter)> {
            vec![("key".into(), Parameter::of(self.0.as_str()))]
        }
    }
    let (c, log) = client(true);
    c.sql("SELECT * FROM table WHERE key = :key")
        .bind_properties(&ParameterRecord("foo".into()))
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).1.by_index[&0], Parameter::of("foo"));
}

fn result_with_updates(u: Vec<u64>) -> Result<StatementResult, SqlError> {
    Ok(StatementResult {
        rows: vec![],
        rows_updated: u,
    })
}

#[tokio::test]
async fn default_database_client_tests__rows_updated_should_emit_single_value() {
    let (c, log) = client(true);
    for updates in [vec![], vec![2], vec![1, 2, 3]] {
        log.results
            .lock()
            .unwrap()
            .push(result_with_updates(updates.clone()));
        let n = c
            .sql("DROP TABLE tab;")
            .fetch()
            .rows_updated()
            .await
            .unwrap();
        // Spring sums `Result.getRowsUpdated()` into exactly one emission.
        assert_eq!(n, updates.iter().sum::<u64>());
    }
}

#[tokio::test]
async fn default_database_client_tests__sql_supplier_invocation_is_deferred_until_subscription() {
    let (c, log) = client(true);
    let invoked = Arc::new(AtomicUsize::new(0));
    let i = invoked.clone();
    let spec = c
        .sql_supplier(move || {
            format!(
                "SELECT id FROM test WHERE id < '{}'",
                2 + i.fetch_add(1, Ordering::SeqCst) + 1
            )
        })
        .map(|r| r.get::<i32>("id"));
    assert_eq!(invoked.load(Ordering::SeqCst), 0);
    for expected in [1usize, 2] {
        log.results.lock().unwrap().push(Ok(StatementResult {
            rows: (1..=(expected as i32 + 1))
                .map(|v| Row::new().with("id", v))
                .collect(),
            rows_updated: vec![],
        }));
        let rows = spec.all().await.unwrap();
        assert_eq!(invoked.load(Ordering::SeqCst), expected);
        assert_eq!(rows, (1..=(expected as i32 + 1)).collect::<Vec<_>>());
    }
}

#[tokio::test]
async fn default_database_client_tests__connection_is_closed_on_success() {
    let (c, log) = client(true);
    c.sql("SELECT 1").then().await.unwrap();
    assert_eq!(log.created.load(Ordering::SeqCst), 1);
    assert_eq!(log.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn default_database_client_tests__connection_is_closed_on_error() {
    let (c, log) = client(true);
    log.results
        .lock()
        .unwrap()
        .push(Err(SqlError::new("syntax error", Some("42601"), 0)));
    let err = c.sql("SELEKT 1").then().await.unwrap_err();
    assert!(
        matches!(err, DataAccessError::BadSqlGrammar { .. }),
        "{err:?}"
    );
    assert_eq!(log.closed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn default_database_client_tests__connection_is_closed_on_cancel() {
    let (c, log) = client(true);
    log.hang.store(true, Ordering::SeqCst);
    let spec = c.sql("SELECT 1");
    let r = tokio::time::timeout(std::time::Duration::from_millis(100), spec.then()).await;
    assert!(
        r.is_err(),
        "the hanging statement must be cancelled by the timeout"
    );
    assert_eq!(log.created.load(Ordering::SeqCst), 1);
    assert_eq!(log.closed.load(Ordering::SeqCst), 1);
}

#[test]
#[should_panic(expected = "SQL must not be null or empty")]
fn default_database_client_tests__empty_sql_is_rejected() {
    let (c, _) = client(true);
    let _ = c.sql("  ");
}

#[tokio::test]
async fn default_database_client_tests__empty_sql_from_supplier_is_rejected() {
    let (c, _) = client(true);
    let err = c.sql_supplier(String::new).then().await.unwrap_err();
    assert!(matches!(err, DataAccessError::InvalidDataAccessApiUsage(_)));
}

#[test]
#[should_panic(expected = "must not be null. Use bindNull")]
fn default_database_client_tests__bind_null_value_is_rejected() {
    let (c, _) = client(true);
    let _ = c.sql("SELECT 1").bind(0, ultrafast_r2dbc::SqlValue::Null);
}

#[tokio::test]
async fn default_database_client_tests__one_rejects_multiple_rows() {
    let (c, log) = client(true);
    log.results.lock().unwrap().push(Ok(StatementResult {
        rows: vec![Row::new().with("id", 1), Row::new().with("id", 2)],
        rows_updated: vec![],
    }));
    let err = c.sql("SELECT id FROM t").fetch().one().await.unwrap_err();
    assert!(matches!(err, DataAccessError::IncorrectResultSize { .. }));
}

#[tokio::test]
async fn default_database_client_tests__builder_resolves_bind_markers_from_driver() {
    let (c, log) = client(true);
    c.sql("SELECT :a, :b")
        .bind_name("a", 1)
        .bind_name("b", 2)
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log).0, "SELECT $1, $2");
    let (cf, log2) = Fake::new();
    let c2 = DatabaseClient::builder()
        .connection_factory(cf)
        .bind_markers(BindMarkersFactory::anonymous("?"))
        .build()
        .unwrap();
    c2.sql("SELECT :a, :b")
        .bind_name("a", 1)
        .bind_name("b", 2)
        .then()
        .await
        .unwrap();
    assert_eq!(last(&log2).0, "SELECT ?, ?");
}

#[tokio::test]
async fn default_database_client_tests__unknown_driver_fails_to_resolve_markers() {
    let log = Arc::new(Log::default());
    let r = DatabaseClient::builder()
        .connection_factory(Arc::new(Fake(log, "NoSuchDb")))
        .build();
    assert!(r.is_err());
}
