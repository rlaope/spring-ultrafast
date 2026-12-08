//! SpEL: parse only, evaluate a parsed expression, and parse + evaluate per call.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use ultrafast_expression::{EvaluationContext, SpelExpressionParser};

const SIMPLE: &str = "#a + #b * 2";
const MEDIUM: &str = "#price * #qty > 100 ? #name.toUpperCase() : 'cheap'";
const PROJECTION: &str = "{1,2,3,4,5,6,7,8}.?[#this > 2].![#this * #n]";

fn context() -> EvaluationContext {
    let ctx = EvaluationContext::standard();
    ctx.set_variable("a", 20);
    ctx.set_variable("b", 11);
    ctx.set_variable("n", 3);
    ctx.set_variable("price", 12.5_f64);
    ctx.set_variable("qty", 10);
    ctx.set_variable("name", "widget");
    ctx
}

fn bench(c: &mut Criterion) {
    let parser = SpelExpressionParser::new();
    let ctx = context();
    let mut g = c.benchmark_group("spel");

    for (name, src) in [
        ("simple", SIMPLE),
        ("medium", MEDIUM),
        ("projection", PROJECTION),
    ] {
        let parsed = parser.parse_expression(src).expect("parses");
        parsed.get_value_in(&ctx).expect("evaluates");

        g.bench_function(format!("parse/{name}"), |b| {
            b.iter(|| black_box(parser.parse_expression(black_box(src)).unwrap()))
        });
        g.bench_function(format!("eval_cached/{name}"), |b| {
            b.iter(|| black_box(parsed.get_value_in(black_box(&ctx)).unwrap()))
        });
        g.bench_function(format!("parse_and_eval/{name}"), |b| {
            b.iter(|| {
                let e = parser.parse_expression(black_box(src)).unwrap();
                black_box(e.get_value_in(&ctx).unwrap())
            })
        });
    }

    let folded = parser.parse_expression("1 + 2 * 3 - 4").unwrap();
    g.bench_function("eval_cached/literal_only", |b| {
        b.iter(|| black_box(folded.get_value().unwrap()))
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
