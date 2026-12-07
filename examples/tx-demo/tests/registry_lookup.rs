//! `#[transactional]` without an explicit manager scope: the context registers its
//! `dyn PlatformTransactionManager` bean (named `transactionManager`) when it is created,
//! and the advice finds it (Spring: `TransactionAspectSupport#determineTransactionManager`).
//! One context per test binary, so the process-wide lookup is unambiguous.

use ultrafast::context::{ApplicationContext, StandardEnvironment};
use ultrafast::tx::determine_transaction_manager;

#[tokio::test]
async fn transactional_finds_the_context_transaction_manager() {
    let base =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| ultrafast::jdbc::DEFAULT_URL.to_string());
    let sep = if base.contains('?') { '&' } else { '?' };
    let schema = format!("txdemo_reg_{}", std::process::id());
    let url = format!("{base}{sep}options=-c%20search_path%3D{schema}");
    let env = StandardEnvironment::builder()
        .args([format!("--spring.datasource.url={url}")])
        .build()
        .unwrap();
    let ctx = ApplicationContext::builder()
        .environment(env)
        .application::<tx_demo::TxDemo>()
        .refresh_async()
        .await
        .unwrap();
    assert!(determine_transaction_manager(None).is_ok());
    assert!(determine_transaction_manager(Some("transactionManager")).is_ok());
    assert!(determine_transaction_manager(Some("other")).is_err());
    let jdbc = ctx.get_bean::<ultrafast::jdbc::JdbcTemplate>().unwrap();
    ultrafast::tx::detached(async {
        jdbc.execute(&format!(
            "drop schema if exists {schema} cascade; create schema {schema}"
        ))
        .await
        .unwrap();
    })
    .await;
    let svc = ctx.get_bean::<tx_demo::AccountService>().unwrap();
    svc.init_schema().await.unwrap();
    svc.open(1, 10).await.unwrap();
    svc.open(2, 0).await.unwrap();
    assert!(svc.transfer(1, 2, 50).await.is_err());
    assert_eq!(svc.balance(1).await.unwrap(), 10);
    jdbc.execute(&format!("drop schema {schema} cascade"))
        .await
        .unwrap();
    // Dropping the context drops the manager; the weak registry entry goes away.
    ctx.close_async().await;
    drop(svc);
    drop(jdbc);
    drop(ctx);
    assert!(determine_transaction_manager(None).is_err());
}
