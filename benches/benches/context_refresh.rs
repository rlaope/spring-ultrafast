//! `ApplicationContext` refresh with 50 and 500 singleton beans.
//!
//! Beans are registered through the programmatic API (`register_bean`), not `#[component]`
//! scanning, so this measures definition registration, validation and eager singleton
//! creation, not the `inventory` scan. The builder is assembled in the (unmeasured) setup;
//! its registrations are deferred, so the timed part is `refresh()` only (criterion drops the returned context after timing).
//! Beans are independent (no injection graph), so dependency resolution is not exercised.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use ultrafast_context::{ApplicationContext, ApplicationContextBuilder};

struct Bean(#[allow(dead_code)] u64);

fn builder(n: u64) -> ApplicationContextBuilder {
    let mut b = ApplicationContext::builder();
    for i in 0..n {
        b = b.register_bean::<Bean>(&format!("bean{i}"), move || Arc::new(Bean(i)));
    }
    b
}

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("context_refresh");
    g.sample_size(20);
    for n in [50u64, 500] {
        g.bench_with_input(BenchmarkId::new("refresh", n), &n, |b, &n| {
            b.iter_batched(
                || builder(n),
                |bld| black_box(bld.refresh().expect("refresh")),
                BatchSize::LargeInput,
            )
        });
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
