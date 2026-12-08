//! `#[transactional]` overhead without a database: a no-op in-memory transaction manager
//! against the same body called directly.

use std::any::Any;
use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use ultrafast_tx::{
    BoxFuture, ManagerSettings, SharedTransactionManager, TransactionDefinition, TransactionError,
    TransactionManagerSpi, TransactionObject, TransactionStatus, TxObject, transactional,
    with_transaction_manager,
};

struct NoopTx;

impl TransactionObject for NoopTx {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Begins, commits and rolls back nothing.
struct NoopTransactionManager {
    settings: ManagerSettings,
}

impl TransactionManagerSpi for NoopTransactionManager {
    fn settings(&self) -> &ManagerSettings {
        &self.settings
    }
    fn do_get_transaction(&self) -> Result<TxObject, TransactionError> {
        Ok(Arc::new(NoopTx))
    }
    fn do_begin<'a>(
        &'a self,
        _tx: &'a TxObject,
        _def: &'a TransactionDefinition,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
    fn do_commit<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
    fn do_rollback<'a>(
        &'a self,
        _s: &'a TransactionStatus,
    ) -> BoxFuture<'a, Result<(), TransactionError>> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Debug)]
struct AppError;

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("app error")
    }
}
impl std::error::Error for AppError {}
impl From<TransactionError> for AppError {
    fn from(_: TransactionError) -> Self {
        AppError
    }
}

struct Service;

impl Service {
    async fn plain(&self, x: u64) -> u64 {
        x.wrapping_mul(31).wrapping_add(7)
    }

    #[transactional]
    async fn required(&self, x: u64) -> u64 {
        x.wrapping_mul(31).wrapping_add(7)
    }

    #[transactional(read_only)]
    async fn read_only(&self, x: u64) -> u64 {
        x.wrapping_mul(31).wrapping_add(7)
    }

    #[transactional]
    async fn fallible(&self, x: u64) -> Result<u64, AppError> {
        if x == u64::MAX {
            return Err(AppError);
        }
        Ok(x.wrapping_mul(31).wrapping_add(7))
    }

    #[transactional]
    async fn fails(&self) -> Result<u64, AppError> {
        Err(AppError)
    }

    #[transactional]
    async fn outer_joins_inner(&self, x: u64) -> u64 {
        self.required(x).await
    }

    #[transactional(propagation = "REQUIRES_NEW")]
    async fn requires_new(&self, x: u64) -> u64 {
        x.wrapping_mul(31).wrapping_add(7)
    }
}

fn bench(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let tm: SharedTransactionManager = Arc::new(NoopTransactionManager {
        settings: ManagerSettings::default(),
    });
    let svc = Service;
    let mut g = c.benchmark_group("transactional");

    // The manager is installed once; each iteration runs a whole call inside the scope.
    // `with_transaction_manager` itself costs one task-local scope per `block_on`, so the
    // untransacted baseline is measured through the same wrapper.
    g.bench_function("baseline_no_annotation", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.plain(black_box(5)).await
            })))
        })
    });
    g.bench_function("required", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.required(black_box(5)).await
            })))
        })
    });
    g.bench_function("read_only", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.read_only(black_box(5)).await
            })))
        })
    });
    g.bench_function("result_ok", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.fallible(black_box(5)).await
            })))
        })
    });
    g.bench_function("result_err_rollback", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.fails().await
            })))
        })
    });
    g.bench_function("nested_required_joins", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.outer_joins_inner(black_box(5)).await
            })))
        })
    });
    g.bench_function("requires_new", |b| {
        b.iter(|| {
            black_box(rt.block_on(with_transaction_manager(tm.clone(), async {
                svc.requires_new(black_box(5)).await
            })))
        })
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
