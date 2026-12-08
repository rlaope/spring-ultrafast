#![allow(non_snake_case)]
//! Ports of Spring's `JdbcTransactionManagerTests` overrides that expect a plain
//! `TransactionSystemException` (spring-jdbc), against a real PostgreSQL (own `ufb_jdbc`
//! database). ultrafast's `DataSourceTransactionManager` is the only JDBC manager; COMMIT is
//! made to fail with a deferred foreign key, ROLLBACK by terminating the backend.

mod common;

use std::sync::Arc;

use ultrafast_jdbc::{DataSourceTransactionManager, JdbcTemplate, args};
use ultrafast_tx::sync;
use ultrafast_tx::{SharedTransactionManager, TransactionError, TransactionTemplate};

struct Fx {
    tm: Arc<DataSourceTransactionManager>,
    jt: JdbcTemplate,
}

async fn fx() -> Fx {
    let (ds, _) = common::fresh("ufb_jdbc", 2).await;
    let jt = JdbcTemplate::new(ds.clone());
    jt.execute(
        "create table p (id int primary key);
         create table c (id int primary key,
                         pid int references p(id) deferrable initially deferred);",
    )
    .await
    .unwrap();
    Fx {
        tm: Arc::new(DataSourceTransactionManager::new(ds)),
        jt,
    }
}

impl Fx {
    fn tt(&self) -> TransactionTemplate {
        let shared: SharedTransactionManager = self.tm.clone();
        TransactionTemplate::new(shared)
    }
    async fn children(&self) -> i64 {
        sync::detached(self.jt.query_for_i64("select count(*) from c", &[]))
            .await
            .unwrap()
    }
}

fn assert_system_exception(r: Result<(), TransactionError>) {
    match r {
        Err(e) => assert_eq!(e.spring_name(), "TransactionSystemException", "{e}"),
        Ok(()) => panic!("expected TransactionSystemException"),
    }
}

fn verify_clean() {
    assert!(sync::get_resource_map().is_empty(), "resources left bound");
}

#[tokio::test]
async fn jdbc_transaction_manager_tests__transaction_with_exception_on_commit() {
    let f = &fx().await;
    let r = f
        .tt()
        .execute_without_result(|_s| async move {
            f.jt.update("insert into c values (?, ?)", &args![1, 99])
                .await
                .unwrap();
        })
        .await;
    assert_system_exception(r);
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.children().await, 0);
}

#[tokio::test]
async fn jdbc_transaction_manager_tests__transaction_with_exception_on_commit_and_rollback_on_commit_failure()
 {
    let f = &fx().await;
    f.tm.settings_mut()
        .update(|fl| fl.rollback_on_commit_failure = true);
    let r = f
        .tt()
        .execute_without_result(|_s| async move {
            f.jt.update("insert into c values (?, ?)", &args![1, 99])
                .await
                .unwrap();
        })
        .await;
    assert_system_exception(r);
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.children().await, 0);
}

#[tokio::test]
async fn jdbc_transaction_manager_tests__transaction_with_exception_on_rollback() {
    let f = &fx().await;
    let r = f
        .tt()
        .execute_without_result(|status| async move {
            assert_eq!(status.transaction_name(), "");
            assert!(status.has_transaction());
            assert!(status.is_new_transaction());
            assert!(!status.is_nested());
            assert!(!status.has_savepoint());
            assert!(!status.is_read_only());
            assert!(!status.is_rollback_only());
            let _ =
                f.jt.query_for_value::<bool>("select pg_terminate_backend(pg_backend_pid())", &[])
                    .await;
            status.set_rollback_only();
            assert!(status.is_rollback_only());
            assert!(!status.is_completed());
        })
        .await;
    assert_system_exception(r);
    sync::scoped(async { verify_clean() }).await;
    assert_eq!(f.children().await, 0);
}
