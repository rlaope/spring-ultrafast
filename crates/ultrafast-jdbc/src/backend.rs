//! Concrete connections keep driver-native bind and result types.

use sqlx::{
    Executor, MySql, MySqlPool, PgPool, Postgres, Sqlite, TransactionManager as _,
    pool::PoolConnection,
};
use ultrafast_tx::{Isolation, TransactionDefinition};

use crate::{DatabaseDriver, h2::H2DataSource};

pub(crate) enum Pool {
    Postgres(PgPool),
    MySql(MySqlPool, DatabaseDriver),
    H2(H2DataSource),
}

pub(crate) enum Connection {
    Postgres(PoolConnection<Postgres>),
    MySql(PoolConnection<MySql>),
    H2(PoolConnection<Sqlite>),
}

impl Pool {
    pub(crate) fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Postgres(_) => DatabaseDriver::PostgreSql,
            Self::MySql(_, driver) => *driver,
            Self::H2(_) => DatabaseDriver::H2,
        }
    }

    pub(crate) async fn acquire(&self) -> Result<Connection, sqlx::Error> {
        match self {
            Self::Postgres(pool) => pool.acquire().await.map(Connection::Postgres),
            Self::MySql(pool, _) => pool.acquire().await.map(Connection::MySql),
            Self::H2(source) => source.pool().acquire().await.map(Connection::H2),
        }
    }
}

impl Connection {
    pub(crate) async fn execute(&mut self, sql: &str) -> Result<u64, sqlx::Error> {
        match self {
            Self::Postgres(c) => c.execute(sql).await.map(|r| r.rows_affected()),
            Self::MySql(c) => c.execute(sql).await.map(|r| r.rows_affected()),
            Self::H2(c) => c.execute(sql).await.map(|r| r.rows_affected()),
        }
    }

    pub(crate) async fn begin(&mut self, def: &TransactionDefinition) -> Result<(), sqlx::Error> {
        let isolation = def
            .isolation
            .sql()
            .map(|level| format!("ISOLATION LEVEL {level}"));
        match self {
            Self::Postgres(_) => {
                let mut command = String::from("BEGIN");
                if let Some(level) = isolation {
                    command.push(' ');
                    command.push_str(&level);
                }
                if def.read_only {
                    command.push_str(" READ ONLY");
                }
                self.execute(&command).await?;
            }
            Self::MySql(_) => {
                let characteristics: Vec<_> =
                    [isolation.as_deref(), def.read_only.then_some("READ ONLY")]
                        .into_iter()
                        .flatten()
                        .collect();
                if !characteristics.is_empty() {
                    self.execute(&format!("SET TRANSACTION {}", characteristics.join(", ")))
                        .await?;
                }
                self.execute("START TRANSACTION").await?;
            }
            Self::H2(c) => {
                if !matches!(def.isolation, Isolation::Default | Isolation::Serializable) {
                    return Err(sqlx::Error::Protocol(
                        "H2 emulation requires default or serializable isolation".into(),
                    ));
                }
                if def.read_only {
                    c.execute("PRAGMA query_only=ON").await?;
                }
                <Sqlite as sqlx::Database>::TransactionManager::begin(&mut **c, None).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn finish(&mut self, commit: bool) -> Result<(), sqlx::Error> {
        if let Self::H2(c) = self {
            return if commit {
                <Sqlite as sqlx::Database>::TransactionManager::commit(&mut **c).await
            } else {
                <Sqlite as sqlx::Database>::TransactionManager::rollback(&mut **c).await
            };
        }
        self.execute(if commit { "COMMIT" } else { "ROLLBACK" })
            .await
            .map(|_| ())
    }

    pub(crate) fn discard_transaction(&mut self) {
        match self {
            Self::Postgres(c) => c.close_on_drop(),
            Self::MySql(c) => c.close_on_drop(),
            // Roll back without closing the sole connection (its database is in memory).
            Self::H2(c) => <Sqlite as sqlx::Database>::TransactionManager::start_rollback(&mut **c),
        }
    }
}
