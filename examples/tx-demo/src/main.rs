//! `cargo run -p tx-demo`: opens two accounts, makes a transfer that commits and one that
//! rolls back, and prints the balances. Needs PostgreSQL at `spring.datasource.url` /
//! `DATABASE_URL` (default: the local `ultrafast` database). Its tables live in the schema
//! `tx_demo` (set through the connection's `search_path`), so it never touches other tables.

use tx_demo::{AccountService, TxDemo};
use ultrafast::context::{ApplicationContext, StandardEnvironment};
use ultrafast::jdbc::JdbcTemplate;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| ultrafast::jdbc::DEFAULT_URL.to_string());
    let sep = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{sep}options=-c%20search_path%3Dtx_demo");
    let env = StandardEnvironment::builder()
        .args(
            std::iter::once(format!("--spring.datasource.url={url}"))
                .chain(std::env::args().skip(1)),
        )
        .build()?;
    let ctx = ApplicationContext::builder()
        .environment(env)
        .application::<TxDemo>()
        .refresh_async()
        .await?;
    let jdbc = ctx.get_bean::<JdbcTemplate>()?;
    jdbc.execute("drop schema if exists tx_demo cascade; create schema tx_demo")
        .await?;
    let svc = ctx.get_bean::<AccountService>()?;
    svc.init_schema().await?;
    svc.open(1, 100).await?;
    svc.open(2, 0).await?;
    svc.transfer(1, 2, 30).await?;
    println!(
        "after transfer of 30: a={} b={}",
        svc.balance(1).await?,
        svc.balance(2).await?
    );
    match svc.transfer(1, 2, 500).await {
        Ok(()) => println!("unexpected: overdraft committed"),
        Err(e) => println!("transfer of 500 rolled back: {e}"),
    }
    println!(
        "after rollback: a={} b={}",
        svc.balance(1).await?,
        svc.balance(2).await?
    );
    println!("audit entries (REQUIRES_NEW): {}", svc.audit_count().await?);
    jdbc.execute("drop schema tx_demo cascade").await?;
    ctx.close_async().await;
    Ok(())
}
