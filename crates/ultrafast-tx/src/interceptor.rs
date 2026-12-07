//! `TransactionTemplate` and the transaction interceptor used by `#[transactional]`.
//!
//! Spring: `org.springframework.transaction.support.TransactionTemplate` and
//! `TransactionAspectSupport#invokeWithinTransaction`.
//!
//! Panics: the body runs under `catch_unwind`; a panic rolls the transaction back (Spring:
//! `RuntimeException | Error`), releases the connection to the pool, and is then resumed.
//! Cancellation (the caller drops the future): a guard releases the transaction resources
//! (a pooled connection that is still inside a transaction is closed by the pool rather than
//! reused, so nothing is committed).

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;

use crate::definition::TransactionDefinition;
use crate::error::TransactionError;
use crate::manager::PlatformTransactionManager;
use crate::registry::{SharedTransactionManager, determine_transaction_manager};
use crate::rules::{Thrown, TransactionAttribute};
use crate::status::TransactionStatus;
use crate::sync;

/// The error of a transactional call: the body's own error, or a transaction
/// infrastructure error (begin/commit/rollback failed).
///
/// Spring throws both through the same channel; `#[transactional]` converts
/// `TransactionError` into the method's error type with `From`, so the method signature
/// stays `Result<T, E>`.
#[derive(Debug)]
pub enum TxError<E> {
    /// The callback's own error (after the transaction was committed or rolled back).
    Application(E),
    /// Begin, commit or rollback failed.
    Transaction(TransactionError),
}

impl<E> TxError<E> {
    /// Flattens into `E` when `E: From<TransactionError>`.
    pub fn flatten(self) -> E
    where
        E: From<TransactionError>,
    {
        match self {
            TxError::Application(e) => e,
            TxError::Transaction(t) => E::from(t),
        }
    }
}

impl<E: std::fmt::Display> std::fmt::Display for TxError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TxError::Application(e) => e.fmt(f),
            TxError::Transaction(e) => e.fmt(f),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for TxError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TxError::Application(e) => Some(e),
            TxError::Transaction(e) => Some(e),
        }
    }
}

/// Releases an uncompleted transaction if the future is dropped mid-flight.
struct AbandonGuard<'a> {
    tm: &'a dyn PlatformTransactionManager,
    status: Arc<TransactionStatus>,
}

impl Drop for AbandonGuard<'_> {
    fn drop(&mut self) {
        if !self.status.is_completed() {
            self.tm.abandon(&self.status);
        }
    }
}

/// Runs `body` in a transaction: begin per `attr`, then commit, or roll back when
/// `rollback(&value)` says so or the body panics (the panic is resumed afterwards).
async fn run_in_transaction<T, F, Fut>(
    tm: &dyn PlatformTransactionManager,
    attr: &TransactionAttribute,
    body: F,
    rollback: impl FnOnce(&T) -> bool,
) -> Result<T, TransactionError>
where
    F: FnOnce(Arc<TransactionStatus>) -> Fut,
    Fut: Future<Output = T>,
{
    let status = tm.get_transaction(Some(&attr.definition)).await?;
    let guard = AbandonGuard {
        tm,
        status: status.clone(),
    };
    let info = InfoGuard::push(status.clone(), attr);
    let fut = AssertUnwindSafe(body(status.clone())).catch_unwind();
    let timeout = attr.definition.timeout;
    let caught = if timeout > 0 && status.is_new_transaction() {
        match tokio::time::timeout(Duration::from_secs(timeout as u64), fut).await {
            Ok(r) => r,
            Err(_) => {
                let _ = tm.rollback(&status).await;
                drop(guard);
                return Err(TransactionError::TransactionTimedOut(format!(
                    "Transaction timed out: deadline was {timeout} s"
                )));
            }
        }
    } else {
        fut.await
    };
    let value = match caught {
        Ok(v) => v,
        Err(panic) => {
            // Spring: rollback on RuntimeException | Error, then rethrow.
            let _ = tm.rollback(&status).await;
            drop(guard);
            std::panic::resume_unwind(panic);
        }
    };
    drop(info);
    let r = if rollback(&value) {
        tm.rollback(&status).await
    } else {
        tm.commit(&status).await
    };
    drop(guard);
    r.map(|()| value)
}

/// Keeps the interceptor stack (`current_transaction_status`) balanced, also on panic or
/// cancellation.
struct InfoGuard;

impl InfoGuard {
    fn push(status: Arc<TransactionStatus>, attr: &TransactionAttribute) -> Self {
        sync::with_state(|s| s.info.push((status, Arc::new(attr.clone()))));
        InfoGuard
    }
}

impl Drop for InfoGuard {
    fn drop(&mut self) {
        sync::with_state(|s| s.info.pop());
    }
}

/// Spring: `TransactionInterceptor.currentTransactionStatus()` / `TransactionAspectSupport`:
/// the status of the innermost `#[transactional]` / `TransactionTemplate` call in this task.
/// Lets a method call `set_rollback_only()` without a status parameter.
pub fn current_transaction_status() -> Result<Arc<TransactionStatus>, TransactionError> {
    sync::with_state(|s| s.info.last().map(|i| i.0.clone()))
        .flatten()
        .ok_or_else(|| {
            TransactionError::NoTransaction(
                "No transaction aspect-managed TransactionStatus in scope".into(),
            )
        })
}

/// Spring: `TransactionAspectSupport.currentTransactionInfo().getTransactionAttribute()`.
pub fn current_transaction_attribute() -> Option<Arc<TransactionAttribute>> {
    sync::with_state(|s| s.info.last().map(|i| i.1.clone())).flatten()
}

/// Spring: `TransactionAspectSupport#invokeWithinTransaction` for a method returning
/// `Result<T, E>`; `classify` turns the error into a [`Thrown`] for the rollback rules.
pub async fn invoke_within_transaction<T, E, Fut>(
    tm: &dyn PlatformTransactionManager,
    attr: &TransactionAttribute,
    body: impl FnOnce() -> Fut,
    classify: impl for<'e> FnOnce(&'e E) -> Thrown<'e>,
) -> Result<T, TxError<E>>
where
    Fut: Future<Output = Result<T, E>>,
{
    let decide = |v: &Result<T, E>| match v {
        Ok(_) => false,
        Err(e) => attr.rollback_on(&classify(e)),
    };
    let r = sync::scoped(run_in_transaction(tm, attr, |_s| body(), decide)).await;
    match r {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(TxError::Application(e)),
        Err(t) => Err(TxError::Transaction(t)),
    }
}

/// Same as [`invoke_within_transaction`] for a body that does not return `Result`
/// (only panics roll back).
pub async fn invoke_within_transaction_infallible<T, Fut>(
    tm: &dyn PlatformTransactionManager,
    attr: &TransactionAttribute,
    body: impl FnOnce() -> Fut,
) -> Result<T, TransactionError>
where
    Fut: Future<Output = T>,
{
    sync::scoped(run_in_transaction(tm, attr, |_s| body(), |_v: &T| false)).await
}

/// Entry point of the `#[transactional]` expansion.
///
/// `rollback(&value)` applies the rollback rules to an `Err` (generated where the concrete
/// error type is known); `on_error` turns a transaction infrastructure error into the
/// method's return value (`Err(From::from(e))`, or a panic for non-`Result` methods).
#[doc(hidden)]
pub async fn __transactional<R, Fut>(
    attr: &TransactionAttribute,
    body: impl FnOnce() -> Fut,
    rollback: impl FnOnce(&R) -> bool,
    on_error: impl FnOnce(TransactionError) -> R,
) -> R
where
    Fut: Future<Output = R>,
{
    let tm = match determine_transaction_manager(attr.qualifier.as_deref()) {
        Ok(tm) => tm,
        Err(e) => return on_error(e),
    };
    match sync::scoped(run_in_transaction(&*tm, attr, |_s| body(), rollback)).await {
        Ok(v) => v,
        Err(e) => on_error(e),
    }
}

/// `on_error` for methods that do not return `Result`: Spring would throw.
#[doc(hidden)]
pub fn __panic_on_error<R>(e: TransactionError) -> R {
    panic!("{e}")
}

/// Spring: `org.springframework.transaction.support.TransactionTemplate`.
///
/// Equality follows Spring: same transaction manager (by identity) and same definition.
#[derive(Clone)]
pub struct TransactionTemplate {
    tm: SharedTransactionManager,
    /// The definition applied to every `execute`.
    pub definition: TransactionDefinition,
}

impl TransactionTemplate {
    /// Spring: `new TransactionTemplate(transactionManager)`.
    pub fn new(tm: SharedTransactionManager) -> Self {
        TransactionTemplate {
            tm,
            definition: TransactionDefinition::with_defaults(),
        }
    }

    /// Spring: `new TransactionTemplate(transactionManager, definition)`.
    pub fn with_definition(
        tm: SharedTransactionManager,
        definition: TransactionDefinition,
    ) -> Self {
        TransactionTemplate { tm, definition }
    }

    /// Spring: `getTransactionManager`.
    pub fn transaction_manager(&self) -> &SharedTransactionManager {
        &self.tm
    }

    /// Spring: `TransactionTemplate#execute(TransactionCallback)` for a callback returning
    /// `Result`: commit on `Ok` (unless marked rollback-only), roll back on `Err` or panic.
    ///
    /// Spring's template rolls back on any exception thrown by the callback; a callback that
    /// wants to commit despite an error returns `Ok` and reports the error in its value.
    pub async fn execute<T, E, F, Fut>(&self, callback: F) -> Result<T, TxError<E>>
    where
        F: FnOnce(Arc<TransactionStatus>) -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let attr = TransactionAttribute {
            definition: self.definition.clone(),
            ..Default::default()
        };
        sync::scoped(async {
            let r =
                run_in_transaction(&*self.tm, &attr, callback, |v: &Result<T, E>| v.is_err()).await;
            match r {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(e)) => Err(TxError::Application(e)),
                Err(t) => Err(TxError::Transaction(t)),
            }
        })
        .await
    }

    /// Spring: `TransactionTemplate#executeWithoutResult` (infallible callback; panics roll
    /// back and are resumed).
    pub async fn execute_without_result<F, Fut>(&self, callback: F) -> Result<(), TransactionError>
    where
        F: FnOnce(Arc<TransactionStatus>) -> Fut,
        Fut: Future<Output = ()>,
    {
        let attr = TransactionAttribute {
            definition: self.definition.clone(),
            ..Default::default()
        };
        sync::scoped(run_in_transaction(&*self.tm, &attr, callback, |_: &()| {
            false
        }))
        .await
    }
}

impl PartialEq for TransactionTemplate {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(Arc::as_ptr(&self.tm), Arc::as_ptr(&other.tm))
            && self.definition == other.definition
    }
}

impl std::fmt::Debug for TransactionTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransactionTemplate")
            .field("definition", &self.definition.to_string())
            .finish()
    }
}
