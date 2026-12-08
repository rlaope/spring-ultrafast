//! `PathPattern` matching: literal, `{var}`, `{*rest}`, `**`, and a table of many patterns.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use ultrafast_web::{PathContainer, PathPattern, PathPatternParser};

fn parse(p: &str) -> PathPattern {
    PathPatternParser::new().parse(p).expect("valid pattern")
}

fn bench(c: &mut Criterion) {
    let mut g = c.benchmark_group("path_pattern");

    let cases = [
        ("literal", "/api/v1/users/list", "/api/v1/users/list"),
        ("var", "/api/v1/users/{id}", "/api/v1/users/42"),
        ("two_vars", "/api/{ver}/users/{id}", "/api/v1/users/42"),
        (
            "capture_rest",
            "/static/{*rest}",
            "/static/css/site/app.css",
        ),
        ("double_star", "/api/**", "/api/v1/users/42/orders/9"),
        ("regex_var", "/users/{id:[0-9]+}", "/users/12345"),
    ];
    for (name, pattern, path) in cases {
        let pp = parse(pattern);
        let pc = PathContainer::parse_path(path);
        assert!(pp.matches(&pc), "{pattern} must match {path}");
        g.bench_function(format!("matches/{name}"), |b| {
            b.iter(|| black_box(pp.matches(black_box(&pc))))
        });
    }

    let pp = parse("/api/{ver}/users/{id}");
    let pc = PathContainer::parse_path("/api/v1/users/42");
    g.bench_function("match_and_extract/two_vars", |b| {
        b.iter(|| black_box(pp.match_and_extract(black_box(&pc))))
    });

    let miss = parse("/api/v1/users/list");
    let other = PathContainer::parse_path("/api/v1/orders/list");
    g.bench_function("matches/literal_miss", |b| {
        b.iter(|| black_box(miss.matches(black_box(&other))))
    });

    // Many patterns: linear scan over a route table until the last one matches.
    for n in [10usize, 100, 1000] {
        let mut table: Vec<PathPattern> = (0..n - 1)
            .map(|i| parse(&format!("/svc{i}/items/{{id}}")))
            .collect();
        table.push(parse("/target/items/{id}"));
        let path = PathContainer::parse_path("/target/items/7");
        g.bench_function(format!("table_scan/{n}_patterns"), |b| {
            b.iter(|| black_box(table.iter().position(|p| p.matches(black_box(&path)))))
        });
    }

    g.bench_function("parse_pattern/two_vars", |b| {
        let parser = PathPatternParser::new();
        b.iter(|| black_box(parser.parse(black_box("/api/{ver}/users/{id}")).unwrap()))
    });
    g.bench_function("parse_path/4_segments", |b| {
        b.iter(|| black_box(PathContainer::parse_path(black_box("/api/v1/users/42"))))
    });
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
