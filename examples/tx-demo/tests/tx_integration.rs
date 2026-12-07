//! Integration tests on a real PostgreSQL (spec T6): rollback on `Err`, rollback on panic
//! with the pool not leaked (pool size 1, then another transaction succeeds), REQUIRES_NEW
//! commits independently, NESTED rolls back to a savepoint. The application context wires
//! the beans exactly as `main` does; only the datasource URL points at a test schema.
//!
//! `#[transactional]` looks its manager up process-wide (like Spring's AspectJ-mode
//! `AnnotationTransactionAspect`, a singleton aspect). These tests run in parallel, one
//! context each, so every test scopes its own context's manager with
//! `with_transaction_manager`. `tests/registry_lookup.rs` covers the unscoped lookup.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sqlx::Executor;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tx_demo::{AccountService, BankError, TxDemo};
use ultrafast::context::{ApplicationContext, StandardEnvironment};
use ultrafast::jdbc::{DataSource, JdbcTemplate};
use ultrafast::tx::{PlatformTransactionManager, with_transaction_manager};

const DB: &str = "uf_tx_test";
static SEQ: AtomicUsize = AtomicUsize::new(0);

fn base_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://ultrafast:ultrafast@localhost:5432/ultrafast".into())
}

/// Creates the `uf_tx_test` database (once) and a fresh schema; returns a URL whose
/// connections use that schema, with `max_pool` connections.
async fn test_url() -> String {
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&base_url())
        .await
        .expect("PostgreSQL at DATABASE_URL");
    let exists: Option<(i32,)> = sqlx::query_as("select 1 from pg_database where datname = $1")
        .bind(DB)
        .fetch_optional(&admin)
        .await
        .unwrap();
    if exists.is_none() {
        let _ = admin
            .execute(format!("CREATE DATABASE {DB}").as_str())
            .await;
    }
    admin.close().await;
    let schema = format!(
        "txdemo_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    );
    let opts: PgConnectOptions = base_url().parse::<PgConnectOptions>().unwrap().database(DB);
    let p = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    p.execute(format!("DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}").as_str())
        .await
        .unwrap();
    p.close().await;
    let mut url = base_url();
    // Replace the database path segment and set the search_path.
    let at = url.rfind('/').unwrap();
    url.truncate(at);
    format!("{url}/{DB}?options=-c%20search_path%3D{schema}")
}

pub async fn context_with_url(
    url: String,
    max_pool: u32,
) -> (ApplicationContext, Arc<AccountService>) {
    let env = StandardEnvironment::builder()
        .args([
            format!("--spring.datasource.url={url}"),
            format!("--spring.datasource.hikari.maximum-pool-size={max_pool}"),
        ])
        .build()
        .unwrap();
    let ctx = ApplicationContext::builder()
        .environment(env)
        .application::<TxDemo>()
        .refresh_async()
        .await
        .unwrap();
    let svc = ctx.get_bean::<AccountService>().unwrap();
    svc.init_schema().await.unwrap();
    (ctx, svc)
}

async fn context(max_pool: u32) -> (ApplicationContext, Arc<AccountService>) {
    context_with_url(test_url().await, max_pool).await
}

/// Runs `f` with this context's transaction manager.
async fn in_ctx<F: std::future::Future>(ctx: &ApplicationContext, f: F) -> F::Output {
    let tm = ctx.get_bean::<dyn PlatformTransactionManager>().unwrap();
    with_transaction_manager(tm, f).await
}

#[tokio::test]
async fn commit_on_ok() {
    let (ctx, svc) = context(2).await;
    in_ctx(&ctx, async {
        svc.open(1, 100).await.unwrap();
        svc.open(2, 0).await.unwrap();
        svc.transfer(1, 2, 30)
            .await
            .map_err(|e| format!("{e:?}"))
            .unwrap();
        assert_eq!(svc.balance(1).await.unwrap(), 70);
        assert_eq!(svc.balance(2).await.unwrap(), 30);
    })
    .await;
}

#[tokio::test]
async fn rollback_on_err() {
    let (ctx, svc) = context(2).await;
    in_ctx(&ctx, async {
        svc.open(1, 100).await.unwrap();
        svc.open(2, 0).await.unwrap();
        let e = svc.transfer(1, 2, 500).await.unwrap_err();
        assert!(matches!(
            e,
            BankError::InsufficientFunds {
                account: 1,
                balance: -400
            }
        ));
        // Both updates were rolled back.
        assert_eq!(svc.balance(1).await.unwrap(), 100);
        assert_eq!(svc.balance(2).await.unwrap(), 0);
    })
    .await;
}

#[tokio::test]
async fn rollback_on_panic_and_pool_not_leaked() {
    // Pool size 1: if the panicking transaction leaked its connection, every later call
    // would time out waiting for the pool.
    let (ctx, svc) = context(1).await;
    let tm = ctx.get_bean::<dyn PlatformTransactionManager>().unwrap();
    with_transaction_manager(tm.clone(), svc.open(1, 100))
        .await
        .unwrap();
    let s2 = svc.clone();
    let joined = tokio::spawn(with_transaction_manager(tm.clone(), async move {
        s2.transfer_then_panic(1, 40).await
    }))
    .await;
    assert!(joined.unwrap_err().is_panic(), "the panic propagates");
    let ds = ctx.get_bean::<DataSource>().unwrap();
    // The connection is back in the pool (sqlx returns it asynchronously; give it a moment).
    for _ in 0..50 {
        if ds.pool().num_idle() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(ds.pool().size(), 1);
    in_ctx(&ctx, async {
        // The debit was rolled back, and another transaction succeeds on the single
        // connection.
        let r = tokio::time::timeout(Duration::from_secs(10), svc.balance(1)).await;
        assert_eq!(r.expect("pool connection was leaked").unwrap(), 100);
        svc.open(2, 5).await.unwrap();
        assert_eq!(svc.balance(2).await.unwrap(), 5);
    })
    .await;
}

#[tokio::test]
async fn requires_new_commits_independently() {
    let (ctx, svc) = context(2).await;
    in_ctx(&ctx, async {
        svc.open(1, 100).await.unwrap();
        svc.open(2, 0).await.unwrap();
        assert_eq!(svc.audit_count().await.unwrap(), 0);
        // transfer() calls self.audit() (REQUIRES_NEW) and then fails: the transfer rolls back
        // but the audit entry, committed in its own transaction, stays.
        assert!(svc.transfer(1, 2, 500).await.is_err());
        assert_eq!(svc.balance(1).await.unwrap(), 100);
        assert_eq!(svc.audit_count().await.unwrap(), 1);
    })
    .await;
}

#[tokio::test]
async fn nested_rolls_back_to_savepoint() {
    let (ctx, svc) = context(2).await;
    in_ctx(&ctx, async {
        svc.open_with_bonuses(7).await.unwrap();
        // 100 opening + 10 bonus; the failing 1000 bonus was rolled back to its savepoint.
        assert_eq!(svc.balance(7).await.unwrap(), 110);
    })
    .await;
}

#[tokio::test]
async fn ambiguous_lookup_is_an_error_not_a_guess() {
    // Two live contexts in one process, each with a `transactionManager`: the unscoped
    // lookup must not pick one of them (Spring: NoUniqueBeanDefinitionException).
    let (ctx1, svc) = context(2).await;
    let (_ctx2, _svc2) = context(2).await;
    let e = svc.open(1, 1).await.unwrap_err();
    assert!(
        e.to_string().contains("NoUniqueBeanDefinitionException")
            || e.to_string().contains("PlatformTransactionManager"),
        "{e}"
    );
    // Scoped, it works.
    in_ctx(&ctx1, svc.open(1, 1)).await.unwrap();
    let jt = ctx1.get_bean::<JdbcTemplate>().unwrap();
    let n = jt
        .query_for_i64("select count(*) from account", &[])
        .await
        .unwrap();
    assert_eq!(n, 1);
}
