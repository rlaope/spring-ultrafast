#![allow(non_snake_case)]
//! Ports of further `DataSourceTransactionManagerTests` methods (spring-jdbc) against a real
//! PostgreSQL (own `ufb_jdbc` database). Spring mocks the `Connection`; here the effect is
//! checked in the database (committed rows visible from another connection) and through
//! the transaction synchronization state.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use ultrafast_jdbc::{DataSource, DataSourceTransactionManager, JdbcTemplate, args};
use ultrafast_tx::sync::{self, TransactionSynchronization};
use ultrafast_tx::{
    CompletionStatus, PlatformTransactionManager, Propagation, SharedTransactionManager,
    SynchronizationMode, TransactionDefinition, TransactionError, TransactionTemplate, TxError,
};

const DB: &str = "ufb_jdbc";

struct Fx {
    ds: DataSource,
    tm: Arc<DataSourceTransactionManager>,
    jt: JdbcTemplate,
}

async fn fx(pool: u32) -> Fx {
    let (ds, _) = common::fresh(DB, pool).await;
    let jt = JdbcTemplate::new(ds.clone());
    jt.execute(
        "create table t (id int primary key, v text);
         create table p (id int primary key);
         create table c (id int primary key,
                         pid int references p(id) deferrable initially deferred);",
    )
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
    async fn count(&self) -> i64 {
        sync::detached(self.jt.query_for_i64("select count(*) from t", &[]))
            .await
            .unwrap()
    }
    async fn insert(&self, id: i32) {
        self.jt
            .update("insert into t values (?, 'x')", &args![id])
            .await
            .unwrap();
    }
    fn has_resource(&self) -> bool {
        sync::has_resource(self.ds.resource_key())
    }
}

/// Spring: `TestTransactionSynchronization`.
#[derive(Default)]
struct Synch {
    before_commit: AtomicBool,
    before_completion: AtomicBool,
    after_commit: AtomicBool,
    after_completion: Mutex<Option<CompletionStatus>>,
}

impl Synch {
    fn flags(&self) -> (bool, bool, bool, String) {
        (
            self.before_commit.load(Ordering::SeqCst),
            self.before_completion.load(Ordering::SeqCst),
            self.after_commit.load(Ordering::SeqCst),
            format!("{:?}", *self.after_completion.lock().unwrap()),
        )
    }
}

impl TransactionSynchronization for Synch {
    fn before_commit(&self, _read_only: bool) -> Result<(), TransactionError> {
        self.before_commit.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn before_completion(&self) {
        self.before_completion.store(true, Ordering::SeqCst);
    }
    fn after_commit(&self) -> Result<(), TransactionError> {
        self.after_commit.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn after_completion(&self, status: CompletionStatus) {
        *self.after_completion.lock().unwrap() = Some(status);
    }
}

fn verify_clean() {
    assert!(sync::get_resource_map().is_empty(), "resources left bound");
    assert!(!sync::is_synchronization_active());
    assert!(!sync::is_actual_transaction_active());
}

/// A data source whose connections can never be obtained (Spring: `ds2.getConnection()`
/// throws `SQLException`).
fn failing_data_source() -> DataSource {
    let opts: PgConnectOptions = common::base_url()
        .parse::<PgConnectOptions>()
        .unwrap()
        .port(1);
    DataSource::from_pool(
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(3))
            .connect_lazy_with(opts),
    )
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_rollback_with_auto_commit_false() {
    let f = &fx(2).await;
    let r: Result<(), TxError<&str>> = f
        .template(Propagation::Required)
        .execute(|s| async move {
            assert!(s.is_new_transaction());
            assert!(f.has_resource());
            f.insert(1).await;
            f.insert(2).await;
            Err("rollback")
        })
        .await;
    assert!(matches!(r, Err(TxError::Application("rollback"))));
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.count().await, 0);
    // The connection went back to the pool usable (auto-commit restored).
    f.insert(3).await;
    assert_eq!(f.count().await, 1);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__participating_transaction_with_rollback_only_and_fail_early()
 {
    let f = &fx(2).await;
    f.tm.settings_mut()
        .update(|fl| fl.fail_early_on_global_rollback_only = true);
    let synch = Arc::new(Synch::default());
    sync::scoped(async {
        assert!(!f.has_resource());
        assert!(!sync::is_synchronization_active());
        let ts =
            f.tm.get_transaction(Some(&TransactionDefinition::with_defaults()))
                .await
                .unwrap();
        sync::register_synchronization(synch.clone()).unwrap();
        assert!(ts.is_new_transaction());
        f.insert(1).await;
        let tt = &f.template(Propagation::Required);
        let r = tt
            .execute_without_result(|s1| async move {
                assert!(!s1.is_new_transaction());
                assert!(!s1.is_rollback_only());
                tt.execute_without_result(|s2| async move {
                    assert!(f.has_resource());
                    assert!(sync::is_synchronization_active());
                    assert!(!s2.is_new_transaction());
                    s2.set_rollback_only();
                })
                .await
                .unwrap();
                assert!(!s1.is_new_transaction());
                assert!(s1.is_rollback_only());
            })
            .await;
        // Fail early: the participating boundary already throws, the outer commit is never
        // reached; the caller rolls back.
        match r {
            Err(TransactionError::UnexpectedRollback(_)) => {}
            other => panic!("expected UnexpectedRollbackException, got {other:?}"),
        }
        f.tm.rollback(&ts).await.unwrap();
        assert!(!f.has_resource());
    })
    .await;
    assert_eq!(
        synch.flags(),
        (false, true, false, "Some(RolledBack)".into())
    );
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_requires_new_with_existing_transaction_and_unrelated_data_source()
 {
    let f = &fx(2).await;
    let f2 = &fx(2).await;
    let tt = f.template(Propagation::RequiresNew);
    let tt2 = &f2.template(Propagation::RequiresNew);
    sync::scoped(async {
        assert!(!f.has_resource());
        assert!(!f2.has_resource());
        assert!(!sync::is_synchronization_active());
    })
    .await;
    tt.execute_without_result(|s| async move {
        assert!(s.is_new_transaction());
        assert!(sync::is_synchronization_active());
        assert!(!sync::is_current_transaction_read_only());
        assert!(sync::is_actual_transaction_active());
        f.insert(1).await;
        tt2.execute_without_result(|s2| async move {
            assert!(f.has_resource());
            assert!(f2.has_resource());
            assert!(sync::is_synchronization_active());
            assert!(s2.is_new_transaction());
            assert!(!sync::is_current_transaction_read_only());
            assert!(sync::is_actual_transaction_active());
            f2.insert(1).await;
            s2.set_rollback_only();
        })
        .await
        .unwrap();
        assert!(s.is_new_transaction());
        assert!(!sync::is_current_transaction_read_only());
        assert!(sync::is_actual_transaction_active());
        assert!(f.has_resource());
        assert!(!f2.has_resource());
    })
    .await
    .unwrap();
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.count().await, 1, "outer transaction committed");
    assert_eq!(f2.count().await, 0, "inner transaction rolled back");
}

#[tokio::test]
async fn data_source_transaction_manager_tests__propagation_requires_new_with_existing_transaction_and_unrelated_failing_data_source()
 {
    let f = &fx(2).await;
    let ds2 = failing_data_source();
    let tm2 = Arc::new(DataSourceTransactionManager::new(ds2.clone()));
    tm2.settings_mut()
        .update(|fl| fl.synchronization = SynchronizationMode::Never);
    let tm2: SharedTransactionManager = tm2;
    let tt2 = &TransactionTemplate::with_definition(
        tm2,
        TransactionDefinition::new(Propagation::RequiresNew),
    );
    let ds2 = &ds2;
    let r: Result<(), TxError<TransactionError>> = f
        .template(Propagation::RequiresNew)
        .execute(|s| async move {
            assert!(sync::is_synchronization_active());
            assert!(s.has_transaction());
            assert!(s.is_new_transaction());
            assert!(!s.is_nested());
            assert!(!s.is_read_only());
            assert!(!sync::is_current_transaction_read_only());
            assert!(sync::is_actual_transaction_active());
            f.insert(1).await;
            tt2.execute_without_result(|s2| async move { s2.set_rollback_only() })
                .await?;
            Ok(())
        })
        .await;
    match r {
        Err(TxError::Application(e @ TransactionError::CannotCreateTransaction { .. })) => {
            assert!(
                std::error::Error::source(&e).is_some(),
                "withCause(failure)"
            );
        }
        other => panic!("expected CannotCreateTransactionException, got {other:?}"),
    }
    sync::scoped(async {
        assert!(!f.has_resource());
        assert!(!sync::has_resource(ds2.resource_key()));
    })
    .await;
    assert_eq!(f.count().await, 0, "outer transaction rolled back");
}

/// Spring: `assertTransactionReadOnly(ISOLATION_DEFAULT, false)`.
async fn assert_transaction_read_only(f: &Fx) {
    let mut tt = f.template(Propagation::RequiresNew);
    tt.definition = TransactionDefinition::new(Propagation::RequiresNew)
        .read_only(true)
        .named("my-transaction");
    sync::scoped(async { assert!(!f.has_resource()) }).await;
    tt.execute_without_result(|status| async move {
        assert_eq!(status.transaction_name(), "my-transaction");
        assert!(status.has_transaction());
        assert!(status.is_new_transaction());
        assert!(!status.is_nested());
        assert!(!status.has_savepoint());
        assert!(status.is_read_only());
        assert!(sync::is_current_transaction_read_only());
        assert!(sync::is_actual_transaction_active());
        assert!(!status.is_rollback_only());
        assert!(!status.is_completed());
        let ro: String =
            f.jt.query_for_value("show transaction_read_only", &[])
                .await
                .unwrap();
        assert_eq!(ro, "on", "the database transaction is read-only");
        let e =
            f.jt.update("insert into t values (?, 'x')", &args![1])
                .await
                .unwrap_err();
        assert!(e.is_a("DataAccessException"), "{e}");
    })
    .await
    .unwrap();
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.count().await, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_default_read_only() {
    let f = fx(2).await;
    assert_transaction_read_only(&f).await;
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_enforce_read_only() {
    // ultrafast always starts read-only transactions with `BEGIN ... READ ONLY` (Spring's
    // enforceReadOnly = true behaviour).
    let f = fx(2).await;
    assert_transaction_read_only(&f).await;
}

#[tokio::test]
async fn data_source_transaction_manager_tests__existing_transaction_with_propagation_nested_and_required_rollback()
 {
    let f = &fx(2).await;
    f.tm.settings_mut()
        .update(|fl| fl.nested_transaction_allowed = true);
    let tt = &f.template(Propagation::Nested);
    let ntt = &f.template(Propagation::Required);
    sync::scoped(async { verify_clean() }).await;
    tt.execute_without_result(|status| async move {
        assert!(status.has_transaction());
        assert!(status.is_new_transaction());
        assert!(!status.is_nested());
        assert!(!status.has_savepoint());
        f.insert(1).await;
        let r: Result<(), TxError<TxError<&str>>> = tt
            .execute(|status2| async move {
                assert!(f.has_resource());
                assert!(sync::is_synchronization_active());
                assert!(status2.has_transaction());
                assert!(!status2.is_new_transaction());
                assert!(status2.is_nested());
                assert!(status2.has_savepoint());
                f.insert(2).await;
                ntt.execute(|status3| async move {
                    assert!(f.has_resource());
                    assert!(sync::is_synchronization_active());
                    assert!(status3.has_transaction());
                    assert!(!status3.is_new_transaction());
                    assert!(!status3.is_nested());
                    assert!(!status3.has_savepoint());
                    Err::<(), _>("IllegalStateException")
                })
                .await
                .map(|_| ())
            })
            .await;
        assert!(
            matches!(
                r,
                Err(TxError::Application(TxError::Application(
                    "IllegalStateException"
                )))
            ),
            "{r:?}"
        );
        assert!(status.has_transaction());
        assert!(status.is_new_transaction());
        assert!(!status.is_nested());
        assert!(!status.has_savepoint());
        assert!(!status.is_rollback_only());
    })
    .await
    .unwrap();
    sync::scoped(async { verify_clean() }).await;
    let ids: Vec<i32> = f.jt.query_for_list("select id from t", &[]).await.unwrap();
    assert_eq!(ids, [1], "only the nested part was rolled back");
}

#[tokio::test]
async fn data_source_transaction_manager_tests__existing_transaction_with_propagation_nested_and_required_rollback_only()
 {
    let f = &fx(2).await;
    f.tm.settings_mut()
        .update(|fl| fl.nested_transaction_allowed = true);
    let tt = &f.template(Propagation::Nested);
    let ntt = &f.template(Propagation::Required);
    tt.execute_without_result(|status1| async move {
        assert!(status1.has_transaction());
        assert!(status1.is_new_transaction());
        assert!(!status1.is_nested());
        assert!(!status1.has_savepoint());
        f.insert(1).await;
        let r = tt
            .execute_without_result(|status2| async move {
                assert!(f.has_resource());
                assert!(sync::is_synchronization_active());
                assert!(status2.has_transaction());
                assert!(!status2.is_new_transaction());
                assert!(status2.is_nested());
                assert!(status2.has_savepoint());
                f.insert(2).await;
                ntt.execute_without_result(|status3| async move {
                    assert!(f.has_resource());
                    assert!(sync::is_synchronization_active());
                    assert!(status3.has_transaction());
                    assert!(!status3.is_new_transaction());
                    assert!(!status3.is_nested());
                    assert!(!status3.has_savepoint());
                    status3.set_rollback_only();
                })
                .await
                .unwrap();
            })
            .await;
        match r {
            Err(TransactionError::UnexpectedRollback(_)) => {}
            other => panic!("expected UnexpectedRollbackException, got {other:?}"),
        }
        assert!(status1.has_transaction());
        assert!(status1.is_new_transaction());
        assert!(!status1.is_nested());
        assert!(!status1.has_savepoint());
    })
    .await
    .unwrap();
    sync::scoped(async { verify_clean() }).await;
    let ids: Vec<i32> = f.jt.query_for_list("select id from t", &[]).await.unwrap();
    assert_eq!(ids, [1], "rolled back to the savepoint, outer committed");
}

/// Makes COMMIT fail: a deferred foreign key is checked at commit time.
async fn violate_deferred_fk(f: &Fx) {
    f.jt.update("insert into c values (?, ?)", &args![1, 99])
        .await
        .unwrap();
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_exception_on_commit() {
    let f = &fx(2).await;
    let r = f
        .template(Propagation::Required)
        .execute_without_result(|_s| async move { violate_deferred_fk(f).await })
        .await;
    match r {
        Err(e @ TransactionError::TransactionSystem { .. }) => {
            assert_eq!(e.spring_name(), "TransactionSystemException");
        }
        other => panic!("expected TransactionSystemException, got {other:?}"),
    }
    sync::scoped(async { verify_clean() }).await;
    let n =
        f.jt.query_for_i64("select count(*) from c", &[])
            .await
            .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_exception_on_commit_and_rollback_on_commit_failure()
 {
    let f = &fx(2).await;
    f.tm.settings_mut()
        .update(|fl| fl.rollback_on_commit_failure = true);
    let synch = Arc::new(Synch::default());
    let s2 = synch.clone();
    let r = f
        .template(Propagation::Required)
        .execute_without_result(|_s| async move {
            sync::register_synchronization(s2).unwrap();
            violate_deferred_fk(f).await
        })
        .await;
    match r {
        Err(e @ TransactionError::TransactionSystem { .. }) => {
            assert_eq!(e.spring_name(), "TransactionSystemException");
        }
        other => panic!("expected TransactionSystemException, got {other:?}"),
    }
    sync::scoped(async { verify_clean() }).await;
    // Rolled back after the failed commit.
    assert_eq!(synch.flags().3, "Some(RolledBack)");
    let n =
        f.jt.query_for_i64("select count(*) from c", &[])
            .await
            .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn data_source_transaction_manager_tests__transaction_with_exception_on_rollback() {
    let f = &fx(2).await;
    let r = f
        .template(Propagation::Required)
        .execute_without_result(|status| async move {
            assert_eq!(status.transaction_name(), "");
            assert!(status.has_transaction());
            assert!(status.is_new_transaction());
            assert!(!status.is_nested());
            assert!(!status.has_savepoint());
            assert!(!status.is_read_only());
            assert!(!status.is_rollback_only());
            // Kill the transaction's connection so that ROLLBACK cannot be sent.
            let _ =
                f.jt.query_for_value::<bool>("select pg_terminate_backend(pg_backend_pid())", &[])
                    .await;
            status.set_rollback_only();
            assert!(status.is_rollback_only());
            assert!(!status.is_completed());
        })
        .await;
    match r {
        Err(e @ TransactionError::TransactionSystem { .. }) => {
            assert_eq!(e.spring_name(), "TransactionSystemException");
        }
        other => panic!("expected TransactionSystemException, got {other:?}"),
    }
    sync::scoped(async { verify_clean() }).await;
    // The broken connection was discarded; the pool still works.
    assert_eq!(f.count().await, 0);
}
