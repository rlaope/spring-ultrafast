//! JSON encode / decode through `ultrafast-web`'s `JsonCodec` (the `HttpMessageCodec` path
//! the MVC dispatcher uses), at three payload sizes.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use serde::{Deserialize, Serialize};
use ultrafast_web::MediaType;
use ultrafast_web::codec::{read_value, write_value};
use ultrafast_web::{HttpMessageCodecs, JsonCodec};

#[derive(Serialize, Deserialize, Clone)]
struct Line {
    sku: String,
    qty: u32,
    price: f64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Order {
    id: u64,
    customer: String,
    paid: bool,
    note: Option<String>,
    lines: Vec<Line>,
}

fn order(lines: usize) -> Order {
    Order {
        id: 1234567,
        customer: "Ada Lovelace".into(),
        paid: true,
        note: Some("leave at the door".into()),
        lines: (0..lines)
            .map(|i| Line {
                sku: format!("SKU-{i:05}"),
                qty: (i % 7) as u32 + 1,
                price: 9.99 + i as f64,
            })
            .collect(),
    }
}

fn bench(c: &mut Criterion) {
    let codec = JsonCodec;
    let media = MediaType::application_json();
    let mut g = c.benchmark_group("json_codec");

    for n in [1usize, 20, 500] {
        let value = order(n);
        let bytes = write_value(&codec, &value, &media).expect("encodes");
        let back: Order = read_value(&codec, &bytes, Some(&media)).expect("decodes");
        assert_eq!(back.lines.len(), n);

        g.throughput(Throughput::Bytes(bytes.len() as u64));
        g.bench_with_input(BenchmarkId::new("encode", n), &value, |b, v| {
            b.iter(|| black_box(write_value(&codec, black_box(v), &media).unwrap()))
        });
        g.bench_with_input(BenchmarkId::new("decode", n), &bytes, |b, body| {
            b.iter(|| {
                black_box(read_value::<Order>(&codec, black_box(body), Some(&media)).unwrap())
            })
        });
    }

    // Same decode, but selecting the codec from the default registry by content type.
    let codecs = HttpMessageCodecs::with_defaults();
    let body = write_value(&codec, &order(20), &media).unwrap();
    g.throughput(Throughput::Bytes(body.len() as u64));
    g.bench_function("decode_via_registry/20", |b| {
        b.iter(|| {
            black_box(
                codecs
                    .read::<Order>(
                        ultrafast_web::BodyKind::Object,
                        black_box(&body),
                        Some(&media),
                    )
                    .unwrap(),
            )
        })
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
