//! Spring: `org.springframework.r2dbc.connection.R2dbcTransactionManager`, as a
//! [`TransactionManagerSpi`] extension of `ultrafast-tx`. The connection is bound to the
//! task-local transaction state, so a [`crate::DatabaseClient`] on the same connection
//! factory joins it (Spring: `ConnectionFactoryUtils.getConnection`).

use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ultrafast_tx::sync::{self, ResourceKey};
use ultrafast_tx::{
    BoxFuture, ManagerFlags, ManagerSettings, Savepoint, SuspendedObject, TransactionDefinition,
    TransactionError, TransactionManagerSpi, TransactionObject, TransactionStatus, TxObject,
};

use crate::spi::{Connection, ConnectionFactory, StatementBinds, StatementOptions};

/// The key under which a transaction binds the connection of this factory.
pub(crate) fn resource_key(cf: &Arc<dyn ConnectionFactory>) -> ResourceKey {
    ResourceKey(Arc::as_ptr(cf) as *const () as usize)
}

/// Spring: `ConnectionHolder`.
pub struct ConnectionHolder {
    pub(crate) conn: tokio::sync::Mutex<Option<Box<dyn Connection>>>,
    rollback_only: AtomicBool,
    transaction_active: AtomicBool,
    savepoint_counter: AtomicUsize,
}

impl ConnectionHolder {
    /// Whether the transaction was marked rollback-only.
    pub fn is_rollback_only(&self) -> bool {
        self.rollback_only.load(Ordering::SeqCst)
    }

    /// Whether a transaction is active on the connection.
    pub fn is_transaction_active(&self) -> bool {
        self.transaction_active.load(Ordering::SeqCst)
    }

    async fn exec(&self, sql: &str) -> Result<(), ultrafast_jdbc::SqlError> {
        let mut g = self.conn.lock().await;
        let c = g
            .as_mut()
            .ok_or_else(|| ultrafast_jdbc::SqlError::new("Connection closed", Some("08003"), 0))?;
        c.execute(
            sql,
            &StatementBinds::default(),
            &StatementOptions::default(),
        )
        .await
        .map(|_| ())
    }
}

impl Drop for ConnectionHolder {
    fn drop(&mut self) {
        // A connection still inside a transaction must never be reused.
        if let Some(mut c) = self.conn.get_mut().take() {
            if self.transaction_active.load(Ordering::SeqCst) {
                c.discard();
            }
            c.close();
        }
    }
}

/// Spring: `R2dbcTransactionManager.ConnectionFactoryTransactionObject`.
pub struct ConnectionFactoryTransactionObject {
    holder: Mutex<Option<Arc<ConnectionHolder>>>,
    new_holder: AtomicBool,
}

impl ConnectionFactoryTransactionObject {
    fn holder(&self) -> Option<Arc<ConnectionHolder>> {
        self.holder
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl TransactionObject for ConnectionFactoryTransactionObject {
    fn is_rollback_only(&self) -> bool {
        self.holder().is_some_and(|h| h.is_rollback_only())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn txo(tx: &TxObject) -> &ConnectionFactoryTransactionObject {
    tx.as_any()
        .downcast_ref::<ConnectionFactoryTransactionObject>()
        .expect("transaction object created by R2dbcTransactionManager")
}

fn status_holder(status: &TransactionStatus) -> Result<Arc<ConnectionHolder>, TransactionError> {
    status
        .transaction_as::<ConnectionFactoryTransactionObject>()
        .and_then(|t| t.holder())
        .ok_or_else(|| TransactionError::IllegalTransactionState("No ConnectionHolder".into()))
}

fn begin_sql(def: &TransactionDefinition) -> String {
    let mut s = String::from("BEGIN");
    if let Some(level) = def.isolation.sql() {
        s.push_str(" ISOLATION LEVEL ");
        s.push_str(level);
    }
    if def.read_only {
        s.push_str(" READ ONLY");
    }
    s
}

/// Spring: `R2dbcTransactionManager`. Nested transactions use savepoints.
pub struct R2dbcTransactionManager {
    cf: Arc<dyn ConnectionFactory>,
    settings: ManagerSettings,
}

impl R2dbcTransactionManager {
    /// Spring: `new R2dbcTransactionManager(connectionFactory)`.
    pub fn new(cf: Arc<dyn ConnectionFactory>) -> Self {
        R2dbcTransactionManager {
            cf,
            settings: ManagerSettings::with_flags(ManagerFlags {
                nested_transaction_allowed: true,
                ..Default::default()
            }),
        }
    }

    /// Spring: `getConnectionFactory()`.
    pub fn connection_factory(&self) -> &Arc<dyn ConnectionFactory> {
        &self.cf
    }

    /// The manager flags (`setNestedTransactionAllowed`, ...).
    pub fn settings_mut(&self) -> &ManagerSettings {
        &self.settings
    }
}

impl TransactionManagerSpi for R2dbcTransactionManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }

    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        let holder = sync::get_resource_as::<ConnectionHolder>(resource_key(&self.cf));
        Ok(Arc::new(ConnectionFactoryTransactionObject {
            holder: Mutex::new(holder),
            new_holder: AtomicBool::new(false),
        }))
    }

    fn is_existing_transaction(&self, tx: &TxObject) -> bool {
        txo(tx).holder().is_some_and(|h| h.is_transaction_active())
    }

    fn do_begin<'a>(
        &'a self,
        tx: &'a TxObject,
        def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let t = txo(tx);
            let conn = self.cf.create().await.map_err(|e| {
                TransactionError::cannot_create(
                    "Could not open R2DBC Connection for transaction",
                    e,
                )
            })?;
            let holder = Arc::new(ConnectionHolder {
                conn: tokio::sync::Mutex::new(Some(conn)),
                rollback_only: AtomicBool::new(false),
                transaction_active: AtomicBool::new(false),
                savepoint_counter: AtomicUsize::new(0),
            });
            holder.exec(&begin_sql(def)).await.map_err(|e| {
                TransactionError::cannot_create(
                    "Could not open R2DBC Connection for transaction",
                    DriverError(e.message.clone()),
                )
            })?;
            holder.transaction_active.store(true, Ordering::SeqCst);
            sync::bind_resource(resource_key(&self.cf), holder.clone())?;
            *t.holder.lock().unwrap_or_else(|p| p.into_inner()) = Some(holder);
            t.new_holder.store(true, Ordering::SeqCst);
            Ok(())
        })
    }

    fn do_suspend(&self, tx: &TxObject) -> Result<SuspendedObject, TransactionError> {
        *txo(tx).holder.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let r = sync::unbind_resource(resource_key(&self.cf))?;
        Ok(Box::new(r))
    }

    fn do_resume(
        &self,
        _tx: Option<&TxObject>,
        s: SuspendedObject,
    ) -> Result<(), TransactionError> {
        let r = s
            .downcast::<sync::Resource>()
            .map_err(|_| TransactionError::IllegalState("Unexpected suspended resource".into()))?;
        sync::bind_resource(resource_key(&self.cf), *r)
    }

    fn do_commit<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            h.exec("COMMIT").await.map_err(|e| {
                TransactionError::system(
                    "Could not commit R2DBC transaction",
                    DriverError(e.message.clone()),
                )
            })?;
            h.transaction_active.store(false, Ordering::SeqCst);
            Ok(())
        })
    }

    fn do_rollback<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            h.exec("ROLLBACK").await.map_err(|e| {
                TransactionError::system(
                    "Could not roll back R2DBC transaction",
                    DriverError(e.message.clone()),
                )
            })?;
            h.transaction_active.store(false, Ordering::SeqCst);
            Ok(())
        })
    }

    fn do_set_rollback_only(&self, status: &TransactionStatus) -> Result<(), TransactionError> {
        status_holder(status)?
            .rollback_only
            .store(true, Ordering::SeqCst);
        Ok(())
    }

    fn do_cleanup_after_completion(&self, tx: &TxObject) {
        let t = txo(tx);
        if t.new_holder.load(Ordering::SeqCst) {
            let _ = sync::unbind_resource_if_possible(resource_key(&self.cf));
        }
        if let Some(h) = t.holder.lock().unwrap_or_else(|p| p.into_inner()).take() {
            if let Ok(mut g) = h.conn.try_lock() {
                if let Some(mut c) = g.take() {
                    if h.is_transaction_active() {
                        c.discard();
                    }
                    c.close();
                }
            }
        }
    }

    fn create_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<Savepoint, TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let n = h.savepoint_counter.fetch_add(1, Ordering::SeqCst) + 1;
            let name = format!("SAVEPOINT_{n}");
            h.exec(&format!("SAVEPOINT {name}")).await.map_err(|e| {
                TransactionError::cannot_create(
                    "Could not create R2DBC savepoint",
                    DriverError(e.message.clone()),
                )
            })?;
            Ok(Box::new(name) as Savepoint)
        })
    }

    fn rollback_to_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
        savepoint: &'a Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let name = savepoint
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            h.exec(&format!("ROLLBACK TO SAVEPOINT {name}"))
                .await
                .map_err(|e| {
                    TransactionError::system(
                        "Could not roll back to R2DBC savepoint",
                        DriverError(e.message.clone()),
                    )
                })?;
            h.rollback_only.store(false, Ordering::SeqCst);
            Ok(())
        })
    }

    fn release_savepoint<'a>(
        &'a self,
        status: &'a TransactionStatus,
        savepoint: Savepoint,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async move {
            let h = status_holder(status)?;
            let name = savepoint
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            let _ = h.exec(&format!("RELEASE SAVEPOINT {name}")).await;
            Ok(())
        })
    }
}

/// A driver failure carried as the cause of a [`TransactionError`].
#[derive(Debug)]
struct DriverError(String);

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DriverError {}
