//! Bean lookup on a refreshed `ApplicationContext`: by type and by name.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use ultrafast_context::ApplicationContext;

struct Service {
    id: u64,
}

struct Filler(#[allow(dead_code)] u64);

fn context(fillers: u64) -> ApplicationContext {
    let mut b = ApplicationContext::builder();
    b = b.register_bean::<Service>("service", || Arc::new(Service { id: 7 }));
    for i in 0..fillers {
        b = b.register_bean::<Filler>(&format!("filler{i}"), move || Arc::new(Filler(i)));
    }
    b.refresh().expect("context refreshes")
}

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("bean_lookup");
    for fillers in [0u64, 99, 999] {
        let ctx = context(fillers);
        let total = fillers + 1;
        g.bench_function(format!("by_type/{total}_beans"), |b| {
            b.iter(|| black_box(ctx.get_bean::<Service>().unwrap().id))
        });
        g.bench_function(format!("by_name/{total}_beans"), |b| {
            b.iter(|| black_box(ctx.get_bean_named::<Service>("service").unwrap().id))
        });
        g.bench_function(format!("contains_bean/{total}_beans"), |b| {
            b.iter(|| black_box(ctx.contains_bean("service")))
        });
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
