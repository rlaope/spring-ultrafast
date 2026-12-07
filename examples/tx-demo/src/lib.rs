//! tx-demo: `@Transactional` services on PostgreSQL.
//!
//! The Spring equivalent is a Spring Boot app with `spring-boot-starter-jdbc`: a
//! `DataSource`, a `DataSourceTransactionManager`, a `JdbcTemplate`, and a `@Service`
//! whose `@Transactional` methods move money between accounts.
//!
//! Beans: `DataConfig` provides the `DataSource` (from `spring.datasource.url`, alias
//! `ultrafast.datasource.url`, else `DATABASE_URL`), the transaction manager (exposed as
//! `dyn PlatformTransactionManager`, which `#[transactional]` picks up) and the
//! `JdbcTemplate`. `AccountService` uses them.
//!
//! Note the difference from Spring's proxy mode: `#[transactional]` rewrites the method
//! body, so `self.audit(..)` called from another method of the same service is
//! transactional too (Spring would skip the advice on self-invocation).

use std::sync::Arc;

use ultrafast::context::StandardEnvironment;
use ultrafast::jdbc::{
    DataAccessError, DataSource, DataSourceTransactionManager, JdbcTemplate, args,
};
use ultrafast::tx::{PlatformTransactionManager, TransactionError, transactional};
use ultrafast::{application, configuration, service};

/// Application error (Spring: a domain `RuntimeException`).
#[derive(Debug)]
pub enum BankError {
    /// Not enough money; Spring would throw a checked exception here.
    InsufficientFunds { account: i64, balance: i64 },
    /// Database failure.
    Data(DataAccessError),
    /// Transaction infrastructure failure.
    Tx(TransactionError),
}

impl std::fmt::Display for BankError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BankError::InsufficientFunds { account, balance } => {
                write!(
                    f,
                    "insufficient funds in account {account} (balance {balance})"
                )
            }
            BankError::Data(e) => e.fmt(f),
            BankError::Tx(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for BankError {}

impl From<DataAccessError> for BankError {
    fn from(e: DataAccessError) -> Self {
        BankError::Data(e)
    }
}

impl From<TransactionError> for BankError {
    fn from(e: TransactionError) -> Self {
        BankError::Tx(e)
    }
}

/// Spring: `@Configuration` with the data-access `@Bean`s Spring Boot would auto-configure.
#[configuration]
pub struct DataConfig;

#[configuration]
impl DataConfig {
    #[bean]
    fn data_source(&self, env: Arc<StandardEnvironment>) -> Result<DataSource, DataAccessError> {
        DataSource::from_environment(&env)
    }

    #[bean("transactionManager", provides(dyn PlatformTransactionManager))]
    fn transaction_manager(&self, data_source: Arc<DataSource>) -> DataSourceTransactionManager {
        DataSourceTransactionManager::new((*data_source).clone())
    }

    #[bean]
    fn jdbc_template(&self, data_source: Arc<DataSource>) -> JdbcTemplate {
        JdbcTemplate::new((*data_source).clone())
    }
}

/// Spring: `@Service` with `@Transactional` methods.
#[service]
pub struct AccountService {
    jdbc: Arc<JdbcTemplate>,
}

impl AccountService {
    /// Creates the schema (idempotent).
    pub async fn init_schema(&self) -> Result<(), DataAccessError> {
        self.jdbc
            .execute(
                "create table if not exists account (id bigint primary key, balance bigint not null);
                 create table if not exists audit_log (id bigserial primary key, message text not null)",
            )
            .await
    }

    /// Opens an account.
    #[transactional]
    pub async fn open(&self, id: i64, balance: i64) -> Result<(), BankError> {
        self.jdbc
            .update(
                "insert into account (id, balance) values (?, ?)",
                &args![id, balance],
            )
            .await?;
        Ok(())
    }

    /// Current balance (read-only transaction).
    #[transactional(read_only)]
    pub async fn balance(&self, id: i64) -> Result<i64, BankError> {
        Ok(self
            .jdbc
            .query_for_value("select balance from account where id = ?", &args![id])
            .await?)
    }

    /// Moves money; an `Err` rolls back both updates.
    #[transactional]
    pub async fn transfer(&self, from: i64, to: i64, amount: i64) -> Result<(), BankError> {
        self.jdbc
            .update(
                "update account set balance = balance - ? where id = ?",
                &args![amount, from],
            )
            .await?;
        self.jdbc
            .update(
                "update account set balance = balance + ? where id = ?",
                &args![amount, to],
            )
            .await?;
        self.audit(&format!("transfer {amount} from {from} to {to}"))
            .await?;
        let balance: i64 = self
            .jdbc
            .query_for_value("select balance from account where id = ?", &args![from])
            .await?;
        if balance < 0 {
            return Err(BankError::InsufficientFunds {
                account: from,
                balance,
            });
        }
        Ok(())
    }

    /// Debits and then panics: the panic rolls the transaction back and the connection goes
    /// back to the pool before the panic continues.
    #[transactional]
    pub async fn transfer_then_panic(&self, from: i64, amount: i64) -> Result<(), BankError> {
        self.jdbc
            .update(
                "update account set balance = balance - ? where id = ?",
                &args![amount, from],
            )
            .await?;
        panic!("simulated crash after debit");
    }

    /// Spring: `@Transactional(propagation = REQUIRES_NEW)`: the audit entry commits on its
    /// own, even when the caller's transaction rolls back.
    #[transactional(propagation = "REQUIRES_NEW")]
    pub async fn audit(&self, message: &str) -> Result<(), BankError> {
        self.jdbc
            .update(
                "insert into audit_log (message) values (?)",
                &args![message],
            )
            .await?;
        Ok(())
    }

    /// Spring: `@Transactional(propagation = NESTED)`: a savepoint inside the caller's
    /// transaction.
    #[transactional(propagation = "NESTED")]
    pub async fn bonus(&self, id: i64, amount: i64, fail: bool) -> Result<(), BankError> {
        self.jdbc
            .update(
                "update account set balance = balance + ? where id = ?",
                &args![amount, id],
            )
            .await?;
        if fail {
            return Err(BankError::InsufficientFunds {
                account: id,
                balance: -1,
            });
        }
        Ok(())
    }

    /// Opens an account and grants two bonuses; the failing one rolls back to its savepoint
    /// only, the rest commits.
    #[transactional]
    pub async fn open_with_bonuses(&self, id: i64) -> Result<(), BankError> {
        self.open(id, 100).await?;
        self.bonus(id, 10, false).await?;
        let _ = self.bonus(id, 1000, true).await;
        Ok(())
    }

    /// Number of audit entries.
    pub async fn audit_count(&self) -> Result<i64, DataAccessError> {
        self.jdbc
            .query_for_i64("select count(*) from audit_log", &[])
            .await
    }
}

/// Spring Boot: `@SpringBootApplication`.
#[application]
pub struct TxDemo;
