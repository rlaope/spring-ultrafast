#![allow(non_snake_case)]
//! `AbstractTransactionalDatabaseClientIntegrationTests` against real PostgreSQL, plus the
//! `#[transactional]` join proof: a `DatabaseClient` inside `#[transactional]` runs on the
//! transaction's connection (commit visible after, rollback invisible).

mod common;

use std::sync::Arc;

use ultrafast_r2dbc::{DataAccessError, DatabaseClient, R2dbcTransactionManager};
use ultrafast_tx::{
    PlatformTransactionManager, TransactionError, TransactionTemplate, TxError, transactional,
    with_transaction_manager,
};

#[derive(Debug)]
enum AppError {
    Data(DataAccessError),
    Tx(TransactionError),
    Failed,
}

impl From<DataAccessError> for AppError {
    fn from(e: DataAccessError) -> Self {
        AppError::Data(e)
    }
}
impl From<TransactionError> for AppError {
    fn from(e: TransactionError) -> Self {
        AppError::Tx(e)
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Data(e) => write!(f, "data access: {e}"),
            AppError::Tx(e) => write!(f, "transaction: {e}"),
            AppError::Failed => write!(f, "failed"),
        }
    }
}
impl std::error::Error for AppError {}

struct Lego {
    db: DatabaseClient,
}

impl Lego {
    async fn insert(&self, id: i32) -> Result<u64, DataAccessError> {
        self.db
            .sql("INSERT INTO legoset (id, name, manual) VALUES(:id, :name, :manual)")
            .bind_name("id", id)
            .bind_name("name", "SCHAUFELRADBAGGER")
            .bind_null_name::<i32>("manual")
            .fetch()
            .rows_updated()
            .await
    }

    async fn ids(&self) -> Vec<i32> {
        self.db
            .sql("SELECT id FROM legoset ORDER BY id")
            .map(|r| r.get::<i32>("id"))
            .all()
            .await
            .unwrap()
    }

    #[transactional]
    async fn insert_committing(&self, id: i32) -> Result<u64, AppError> {
        Ok(self.insert(id).await?)
    }

    #[transactional]
    async fn insert_then_fail(&self, id: i32) -> Result<(), AppError> {
        self.insert(id).await?;
        Err(AppError::Failed)
    }

    /// Sees its own uncommitted insert only if both statements share one connection.
    #[transactional]
    async fn insert_and_read_own_write(&self, id: i32) -> Result<Vec<i32>, AppError> {
        self.insert(id).await?;
        Ok(self.ids().await)
    }

    #[transactional]
    async fn outer_with_failing_inner(&self) -> Result<(), AppError> {
        self.insert(1).await?;
        let _ = self.insert_then_fail(2).await; // REQUIRED joins the outer: marks rollback-only
        Ok(())
    }
}

async fn setup(
    pool: u32,
) -> (
    Lego,
    Arc<R2dbcTransactionManager>,
    Arc<ultrafast_r2dbc::PostgresConnectionFactory>,
) {
    let (cf, db) = common::fresh(pool).await;
    let tm = Arc::new(R2dbcTransactionManager::new(cf.clone()));
    (Lego { db }, tm, cf)
}

fn shared(tm: &Arc<R2dbcTransactionManager>) -> Arc<dyn PlatformTransactionManager> {
    tm.clone()
}

#[tokio::test]
async fn transactional_database_client_tests__execute_insert_in_transaction() {
    let (lego, tm, _cf) = setup(4).await;
    let n = with_transaction_manager(shared(&tm), lego.insert_committing(42055))
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(lego.ids().await, vec![42055]);
}

#[tokio::test]
async fn transactional_database_client_tests__should_rollback_transaction() {
    let (lego, tm, _cf) = setup(4).await;
    let r = with_transaction_manager(shared(&tm), lego.insert_then_fail(42055)).await;
    assert!(matches!(r, Err(AppError::Failed)), "{r:?}");
    assert!(lego.ids().await.is_empty());
}

#[tokio::test]
async fn transactional_database_client_tests__should_rollback_transaction_using_transactional_operator()
 {
    let (lego, tm, _cf) = setup(4).await;
    let template = TransactionTemplate::new(tm.clone());
    let r: Result<(), TxError<AppError>> = template
        .execute(|_status| async {
            lego.insert(42055).await.map_err(AppError::from)?;
            Err(AppError::Failed)
        })
        .await;
    assert!(matches!(r, Err(TxError::Application(AppError::Failed))));
    assert!(lego.ids().await.is_empty());
}

#[tokio::test]
async fn transactional_database_client_tests__client_joins_transactional_connection() {
    // A single pooled connection: a second connection could not even be acquired, so the
    // read-your-own-write below proves the client reused the transaction's connection.
    let (lego, tm, _cf) = setup(1).await;
    let seen = with_transaction_manager(shared(&tm), lego.insert_and_read_own_write(7))
        .await
        .unwrap();
    assert_eq!(seen, vec![7]);
    assert_eq!(lego.ids().await, vec![7]);
}

#[tokio::test]
async fn transactional_database_client_tests__uncommitted_write_is_invisible_to_other_connections()
{
    let (lego, tm, cf) = setup(4).await;
    let template = TransactionTemplate::new(tm.clone());
    let outside = DatabaseClient::create(cf.clone()).unwrap();
    let r: Result<usize, TxError<AppError>> = template
        .execute(|_| async {
            lego.insert(9).await.map_err(AppError::from)?;
            // `outside` is another client, but on the same factory: it joins too.
            let joined = outside
                .sql("SELECT id FROM legoset")
                .fetch()
                .all()
                .await
                .map_err(AppError::from)?;
            Ok(joined.len())
        })
        .await;
    assert_eq!(r.unwrap(), 1);
    // Detached from the transaction scope, a direct pool query sees the committed row.
    let direct: (i64,) = sqlx::query_as("SELECT count(*) FROM legoset")
        .fetch_one(cf.pool())
        .await
        .unwrap();
    assert_eq!(direct.0, 1);
}

#[tokio::test]
async fn transactional_database_client_tests__inner_failure_marks_outer_rollback_only() {
    let (lego, tm, _cf) = setup(4).await;
    let r = with_transaction_manager(shared(&tm), lego.outer_with_failing_inner()).await;
    assert!(r.is_err(), "expected UnexpectedRollback, got {r:?}");
    assert!(lego.ids().await.is_empty());
}

#[tokio::test]
async fn transactional_database_client_tests__client_outside_transaction_autocommits() {
    let (lego, _tm, _cf) = setup(4).await;
    assert_eq!(lego.insert(1).await.unwrap(), 1);
    assert_eq!(lego.ids().await, vec![1]);
}

#[tokio::test]
async fn transactional_database_client_tests__should_translate_duplicate_key_exception() {
    let (lego, _tm, _cf) = setup(4).await;
    lego.insert(1).await.unwrap();
    let e = lego.insert(1).await.unwrap_err();
    assert!(matches!(e, DataAccessError::DuplicateKey(_)), "{e:?}");
}
