#![allow(non_snake_case)]
//! Ports of Spring's `DataSourceTransactionManagerTests` (spring-jdbc) against a real
//! PostgreSQL (Spring mocks the `Connection`; here the effect is checked in the database:
//! committed rows are visible from another connection, rolled-back rows are not).

mod common;

use std::sync::Arc;
use std::sync::Mutex;

use ultrafast_jdbc::{DataSource, DataSourceTransactionManager, JdbcTemplate, args};
use ultrafast_tx::sync::{self, TransactionSynchronization};
use ultrafast_tx::{
    CompletionStatus, Isolation, PlatformTransactionManager, Propagation, SharedTransactionManager,
    TransactionDefinition, TransactionError, TransactionTemplate, TxError,
};

struct Fx {
    ds: DataSource,
    tm: Arc<DataSourceTransactionManager>,
    jt: JdbcTemplate,
}

async fn fx(pool: u32) -> Fx {
    let (ds, _) = common::fresh(common::DB_NAME, pool).await;
    let jt = JdbcTemplate::new(ds.clone());
    jt.execute("create table t (id int primary key, v text)")
        .await
        .unwrap();
    Fx {
        tm: Arc::new(DataSourceTransactionManager::new(ds.clone())),
        ds,
        jt,
    }
}

impl Fx {
    fn template(&self, p: Propagation) -> TransactionTemplate {
        let shared: SharedTransactionManager = self.tm.clone();
        TransactionTemplate::with_definition(shared, TransactionDefinition::new(p))
    }
    /// Row count seen from outside any transaction (a fresh pooled connection).
    async fn count(&self) -> i64 {
        sync::detached(self.jt.query_for_i64("select count(*) from t", &[]))
            .await
            .unwrap()
    }
    async fn insert(&self, id: i32) -> Result<u64, ultrafast_jdbc::DataAccessError> {
        self.jt
            .update("insert into t values (?, 'x')", &args![id])
            .await
    }
}

fn verify_clean() {
    assert!(sync::get_resource_map().is_empty(), "resources left bound");
    assert!(!sync::is_synchronization_active());
    assert!(!sync::is_actual_transaction_active());
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_commit_with_auto_commit_true() {
    let f = &fx(2).await;
    f.template(Propagation::Required)
        .execute(|s| async move {
            assert!(s.is_new_transaction());
            assert!(sync::has_resource(f.ds.resource_key()));
            assert!(sync::is_actual_transaction_active());
            f.insert(1).await
        })
        .await
        .unwrap();
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_rollback_with_auto_commit_true() {
    let f = &fx(2).await;
    let r: Result<(), TxError<&str>> = f
        .template(Propagation::Required)
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            Err("rollback")
        })
        .await;
    assert!(matches!(r, Err(TxError::Application("rollback"))));
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_rollback_only() {
    let f = &fx(2).await;
    f.template(Propagation::Required)
        .execute_without_result(|s| async move {
            f.insert(1).await.unwrap();
            s.set_rollback_only();
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__participating_transaction_with_rollback_only() {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let inner = f.template(Propagation::Required);
    let r = outer
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            let r: Result<(), TxError<&str>> =
                inner.execute(|_s| async { Err("inner fails") }).await;
            assert!(r.is_err());
            Ok::<_, &str>(())
        })
        .await;
    match r {
        Err(TxError::Transaction(TransactionError::UnexpectedRollback(_))) => {}
        other => panic!("expected UnexpectedRollbackException, got {other:?}"),
    }
    assert_eq!(f.count().await, 0);
}

/// The inner participation fails with `IllegalTransactionStateException`, which escapes the
/// outer callback; the outer transaction rolls back and the connection is released.
async fn incompatible_participation(outer_read_only: bool, inner_isolation: Isolation) {
    let f = &fx(2).await;
    f.tm.settings_mut()
        .update(|fl| fl.validate_existing_transaction = true);
    let mut outer = f.template(Propagation::Required);
    outer.definition.read_only = outer_read_only;
    let mut inner = f.template(Propagation::Required);
    inner.definition.isolation = inner_isolation;
    let r: Result<(), TxError<TxError<()>>> = outer
        .execute(|s| async move {
            if !outer_read_only {
                f.insert(1).await.unwrap();
            }
            assert!(!s.is_rollback_only());
            inner
                .execute(|s| async move {
                    s.set_rollback_only();
                    Ok::<_, ()>(())
                })
                .await
        })
        .await;
    match r {
        Err(TxError::Application(TxError::Transaction(
            TransactionError::IllegalTransactionState(_),
        ))) => {}
        other => panic!("expected IllegalTransactionStateException, got {other:?}"),
    }
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__participating_transaction_with_incompatible_isolation_level()
 {
    incompatible_participation(false, Isolation::Serializable).await;
}

#[tokio::test]
async fn data_source_transaction_manager_tests__participating_transaction_with_incompatible_read_only()
 {
    incompatible_participation(true, Isolation::Default).await;
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_requires_new_with_existing_transaction()
{
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let inner = f.template(Propagation::RequiresNew);
    let r: Result<(), TxError<&str>> = outer
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            inner
                .execute(|s| async move {
                    assert!(s.is_new_transaction());
                    f.insert(2).await
                })
                .await
                .unwrap();
            Err("outer rolls back")
        })
        .await;
    assert!(r.is_err());
    // The inner REQUIRES_NEW transaction committed independently.
    let ids: Vec<i32> = sync::detached(f.jt.query_for_list("select id from t", &[]))
        .await
        .unwrap();
    assert_eq!(ids, [2]);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_not_supported_with_existing_transaction()
 {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let inner = f.template(Propagation::NotSupported);
    let r: Result<(), TxError<&str>> = outer
        .execute(|_s| async {
            inner
                .execute(|s| async move {
                    assert!(!s.has_transaction());
                    assert!(!sync::is_actual_transaction_active());
                    // Runs in auto-commit on its own connection.
                    f.insert(5).await
                })
                .await
                .unwrap();
            assert!(sync::is_actual_transaction_active());
            Err("outer rolls back")
        })
        .await;
    assert!(r.is_err());
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_never_with_existing_transaction() {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let inner = f.template(Propagation::Never);
    let r = outer
        .execute(|_s| async {
            match inner.execute(|_s| async { Ok::<_, ()>(()) }).await {
                Err(TxError::Transaction(TransactionError::IllegalTransactionState(_))) => {
                    Ok::<_, ()>(())
                }
                other => panic!("expected IllegalTransactionStateException, got {other:?}"),
            }
        })
        .await;
    assert!(r.is_ok());
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_supports_and_requires_new() {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Supports);
    let inner = f.template(Propagation::RequiresNew);
    outer
        .execute(|s| async move {
            assert!(!s.has_transaction());
            inner
                .execute(|s| async move {
                    assert!(s.is_new_transaction());
                    f.insert(1).await
                })
                .await
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_isolation_and_read_only() {
    let f = &fx(2).await;
    let mut t = f.template(Propagation::Required);
    t.definition.isolation = Isolation::Serializable;
    t.definition.read_only = true;
    t.execute(|_s| async {
        let level: String =
            f.jt.query_for_value("show transaction_isolation", &[])
                .await
                .unwrap();
        assert_eq!(level, "serializable");
        let ro: String =
            f.jt.query_for_value("show transaction_read_only", &[])
                .await
                .unwrap();
        assert_eq!(ro, "on");
        assert!(sync::is_current_transaction_read_only());
        assert_eq!(
            sync::get_current_transaction_isolation_level(),
            Some(Isolation::Serializable)
        );
        // Writes fail in a read-only transaction.
        let e = f.insert(1).await.unwrap_err();
        assert!(e.is_a("DataAccessException"), "{e}");
        Ok::<_, ()>(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_timeout() {
    let f = &fx(2).await;
    let mut t = f.template(Propagation::Required);
    t.definition.timeout = 1;
    let r: Result<(), TxError<ultrafast_jdbc::DataAccessError>> = t
        .execute(|_s| async {
            f.jt.execute("select pg_sleep(3)").await?;
            Ok(())
        })
        .await;
    assert!(
        r.is_err(),
        "the statement must not outlive the transaction deadline"
    );
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_exception_on_begin() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(300))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
        .unwrap();
    let tm: SharedTransactionManager = Arc::new(DataSourceTransactionManager::new(
        DataSource::from_pool(pool),
    ));
    let r = TransactionTemplate::new(tm)
        .execute(|_s| async { Ok::<_, ()>(()) })
        .await;
    match r {
        Err(TxError::Transaction(TransactionError::CannotCreateTransaction { .. })) => {}
        other => panic!("expected CannotCreateTransactionException, got {other:?}"),
    }
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_propagation_supports() {
    let f = &fx(2).await;
    f.template(Propagation::Supports)
        .execute(|s| async move {
            assert!(!s.has_transaction());
            assert!(!sync::is_actual_transaction_active());
            assert!(sync::is_synchronization_active());
            f.insert(1).await
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_propagation_not_supported() {
    let f = &fx(2).await;
    f.template(Propagation::NotSupported)
        .execute(|s| async move {
            assert!(!s.has_transaction());
            assert!(!sync::is_actual_transaction_active());
            Ok::<_, ()>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_propagation_never() {
    let f = &fx(2).await;
    f.template(Propagation::Never)
        .execute(|s| async move {
            assert!(!s.has_transaction());
            Ok::<_, ()>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn data_source_transaction_manager_tests__existing_transaction_with_propagation_nested() {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let nested = f.template(Propagation::Nested);
    outer
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            nested
                .execute(|s| async move {
                    assert!(s.has_savepoint());
                    assert!(!s.is_new_transaction());
                    f.insert(2).await
                })
                .await
                .unwrap();
            Ok::<_, ()>(())
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 2);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__existing_transaction_with_propagation_nested_and_rollback()
 {
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let nested = f.template(Propagation::Nested);
    outer
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            let r: Result<(), TxError<&str>> = nested
                .execute(|_s| async {
                    f.insert(2).await.unwrap();
                    Err("nested fails")
                })
                .await;
            assert!(r.is_err());
            // Rolled back to the savepoint only; the outer work is intact.
            let n = f.jt.query_for_i64("select count(*) from t", &[]).await?;
            assert_eq!(n, 1);
            Ok::<_, ultrafast_jdbc::DataAccessError>(())
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__existing_transaction_with_propagation_nested_twice()
{
    let f = &fx(2).await;
    let outer = f.template(Propagation::Required);
    let nested = f.template(Propagation::Nested);
    outer
        .execute(|_s| async {
            for id in [1, 2] {
                nested
                    .execute(|_s| async move { f.insert(id).await })
                    .await
                    .unwrap();
            }
            Ok::<_, ()>(())
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 2);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_propagation_nested() {
    let f = &fx(2).await;
    // No existing transaction: NESTED behaves like REQUIRED.
    f.template(Propagation::Nested)
        .execute(|s| async move {
            assert!(s.is_new_transaction());
            assert!(!s.has_savepoint());
            f.insert(1).await
        })
        .await
        .unwrap();
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_propagation_nested_and_rollback() {
    let f = &fx(2).await;
    let r: Result<(), TxError<&str>> = f
        .template(Propagation::Nested)
        .execute(|_s| async {
            f.insert(1).await.unwrap();
            Err("x")
        })
        .await;
    assert!(r.is_err());
    assert_eq!(f.count().await, 0);
}

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);
impl TransactionSynchronization for Recorder {
    fn before_commit(&self, ro: bool) -> Result<(), TransactionError> {
        self.0.lock().unwrap().push(format!("beforeCommit({ro})"));
        Ok(())
    }
    fn before_completion(&self) {
        self.0.lock().unwrap().push("beforeCompletion".into());
    }
    fn after_commit(&self) -> Result<(), TransactionError> {
        self.0.lock().unwrap().push("afterCommit".into());
        Ok(())
    }
    fn after_completion(&self, s: CompletionStatus) {
        self.0
            .lock()
            .unwrap()
            .push(format!("afterCompletion({s:?})"));
    }
}

#[tokio::test]
async fn synchronization_callbacks_on_commit_and_rollback() {
    let f = &fx(2).await;
    let rec = Arc::new(Recorder::default());
    let r2 = rec.clone();
    f.template(Propagation::Required)
        .execute(|_s| async move {
            sync::register_synchronization(r2).unwrap();
            Ok::<_, ()>(())
        })
        .await
        .unwrap();
    assert_eq!(
        *rec.0.lock().unwrap(),
        [
            "beforeCommit(false)",
            "beforeCompletion",
            "afterCommit",
            "afterCompletion(Committed)"
        ]
    );
    let rec = Arc::new(Recorder::default());
    let r2 = rec.clone();
    let _ = f
        .template(Propagation::Required)
        .execute(|_s| async move {
            sync::register_synchronization(r2).unwrap();
            Err::<(), _>("x")
        })
        .await;
    assert_eq!(
        *rec.0.lock().unwrap(),
        ["beforeCompletion", "afterCompletion(RolledBack)"]
    );
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_commit_with_auto_commit_false() {
    // Same observable contract: a committed transaction is visible and resources unbound.
    let f = &fx(1).await;
    let status = sync::scoped(async {
        let s = f.tm.get_transaction(None).await.unwrap();
        f.insert(1).await.unwrap();
        f.tm.commit(&s).await.unwrap();
        verify_clean();
        s.is_completed()
    })
    .await;
    assert!(status);
    assert_eq!(f.count().await, 1);
}
