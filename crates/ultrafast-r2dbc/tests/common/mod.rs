//! Real-PostgreSQL support: each test gets its own schema in `uf_r2dbc_test`.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sqlx::Executor;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use ultrafast_r2dbc::{DatabaseClient, PostgresConnectionFactory, SharedConnectionFactory};

pub const DB_NAME: &str = "uf_r2dbc_test";

pub fn base_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://ultrafast:ultrafast@localhost:5432/ultrafast".into())
}

static SEQ: AtomicUsize = AtomicUsize::new(0);

async fn ensure_database(db: &str) {
    let admin: PgConnectOptions = base_url().parse().expect("DATABASE_URL");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(admin)
        .await
        .expect("connect to DATABASE_URL (is PostgreSQL running?)");
    let exists: Option<(i32,)> = sqlx::query_as("select 1 from pg_database where datname = $1")
        .bind(db)
        .fetch_optional(&pool)
        .await
        .unwrap();
    if exists.is_none() {
        let _ = pool.execute(format!("CREATE DATABASE {db}").as_str()).await;
    }
    pool.close().await;
}

/// A factory on a fresh schema with the `legoset` table (Spring: `getCreateTableStatement`).
pub async fn fresh(size: u32) -> (Arc<PostgresConnectionFactory>, DatabaseClient) {
    ensure_database(DB_NAME).await;
    let schema = format!(
        "t{}_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos()
    );
    let opts: PgConnectOptions = base_url()
        .parse::<PgConnectOptions>()
        .unwrap()
        .database(DB_NAME);
    let p = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(opts.clone())
        .await
        .unwrap();
    p.execute(format!("CREATE SCHEMA {schema}").as_str())
        .await
        .unwrap();
    p.close().await;
    let opts = opts.options([("search_path", schema.as_str())]);
    let cf = Arc::new(
        PostgresConnectionFactory::connect_with(opts, size)
            .await
            .unwrap(),
    );
    cf.pool()
        .execute(
            "CREATE TABLE legoset (id integer PRIMARY KEY, version integer, name varchar(255), manual integer)",
        )
        .await
        .unwrap();
    let shared: SharedConnectionFactory = cf.clone();
    let client = DatabaseClient::create(shared).unwrap();
    (cf, client)
}
