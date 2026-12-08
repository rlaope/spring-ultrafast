//! In-process request dispatch through `ultrafast_webmvc::Dispatcher`: no socket, no hyper.
//! Routes are registered programmatically (`DispatcherBuilder::route`) with hand-written
//! handlers, so the controller macros and the application context are not involved.

use std::hint::black_box;
use std::sync::Arc;

use bytes::Bytes;
use criterion::{Criterion, criterion_group, criterion_main};
use serde::{Deserialize, Serialize};
use ultrafast_web::{HttpHeaders, HttpMethod, MediaType};
use ultrafast_webmvc::args::{path_variable, request_body};
use ultrafast_webmvc::{Dispatcher, HandlerMethod, Reply, Request, RequestMappingInfo};

#[derive(Serialize, Deserialize)]
struct Item {
    name: String,
    qty: u32,
}

fn route(
    methods: &[HttpMethod],
    path: &str,
    name: &str,
    f: impl Fn(ultrafast_webmvc::Invocation) -> Result<Reply, ultrafast_webmvc::HandlerError>
    + Send
    + Sync
    + 'static,
) -> (RequestMappingInfo, HandlerMethod) {
    let info = RequestMappingInfo::paths(&[path])
        .methods(methods)
        .build()
        .expect("valid mapping");
    let handler = HandlerMethod {
        name: name.to_string(),
        mapping: info.clone(),
        response_status: None,
        invoke: Arc::new(move |inv| {
            let r = f(inv);
            Box::pin(async move { r })
        }),
    };
    (info, handler)
}

fn dispatcher(extra_routes: usize) -> Dispatcher {
    let mut b = Dispatcher::builder();
    for i in 0..extra_routes {
        let (info, h) = route(
            &[HttpMethod::GET],
            &format!("/other{i}/{{id}}"),
            "filler",
            |_| Ok(Reply::value("filler".to_string())),
        );
        b = b.route(info, h);
    }
    let (info, h) = route(&[HttpMethod::GET], "/hello", "hello", |_| {
        Ok(Reply::value("hello".to_string()))
    });
    b = b.route(info, h);
    let (info, h) = route(&[HttpMethod::GET], "/items/{id}", "get_item", |inv| {
        let id: u64 = path_variable(&inv, "id")?;
        Ok(Reply::value(Item {
            name: "widget".into(),
            qty: id as u32,
        }))
    });
    b = b.route(info, h);
    let (info, h) = route(&[HttpMethod::POST], "/items", "create_item", |inv| {
        let item: Item = request_body(&inv, true)?.expect("required body");
        Ok(Reply::value(item))
    });
    b.route(info, h).build()
}

fn json_post() -> Request {
    let mut headers = HttpHeaders::new();
    headers.set_content_type(&MediaType::application_json());
    Request::new(
        HttpMethod::POST,
        "/items",
        headers,
        Bytes::from_static(br#"{"name":"widget","qty":3}"#),
    )
}

fn bench(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let mut g = c.benchmark_group("dispatch");

    let d = dispatcher(0);
    for (name, make) in [
        ("get_text", (|| Request::get("/hello")) as fn() -> Request),
        ("get_json_path_var", || Request::get("/items/42")),
        ("post_json_body", json_post),
        ("not_found", || Request::get("/missing")),
    ] {
        let probe = rt.block_on(d.dispatch(make()));
        println!("dispatch/{name}: status {}", probe.status().value());
        g.bench_function(name, |b| {
            b.iter(|| black_box(rt.block_on(d.dispatch(black_box(make())))))
        });
    }

    // Route-table size: the target is registered last, after N non-matching routes.
    for n in [10usize, 100, 500] {
        let d = dispatcher(n);
        g.bench_function(format!("get_text/{n}_other_routes"), |b| {
            b.iter(|| black_box(rt.block_on(d.dispatch(black_box(Request::get("/hello"))))))
        });
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
