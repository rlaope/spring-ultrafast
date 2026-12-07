//! End-to-end tests of the dispatcher through the controller macros, the container and the
//! embedded hyper server (spec items not covered by ported Spring tests: body limit,
//! invalid UTF-8 / JSON, interceptor callback order, `Query<T>`, foreign method attributes,
//! panic safety, graceful stop).

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use ultrafast_context::ApplicationContext;
use ultrafast_web::{HttpStatus, ProblemDetail, ResponseEntity};
use ultrafast_webmvc::{
    HandlerError, HandlerInterceptor, HandlerMethod, InterceptorRegistry, MappedInterceptor, Query,
    Request, Response, WebMvcConfigurer, WebServer, rest_controller, rest_controller_advice,
};

static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log(e: &str) {
    EVENTS.lock().unwrap().push(e.to_string());
}

#[derive(Debug, Deserialize, Serialize, validator::Validate)]
pub struct Item {
    #[validate(length(min = 1))]
    name: String,
    qty: u32,
}

#[derive(Debug, Deserialize)]
pub struct Page {
    page: u32,
    size: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
#[error("teapot: {0}")]
pub struct Teapot(String);

#[rest_controller]
#[ultrafast_webmvc::request_mapping("/api")]
pub struct ApiController;

#[rest_controller]
impl ApiController {
    #[get_mapping("/page")]
    fn page(&self, q: Query<Page>) -> String {
        format!("page={} size={}", q.page, q.size.unwrap_or(20))
    }

    // `#[allow]` / `#[inline]` stand in for another crate's method attribute (e.g.
    // `#[transactional]` from `ultrafast-tx`): the controller macro leaves them on the method.
    #[post_mapping(path = "/items", consumes = "application/json")]
    #[response_status(CREATED)]
    #[allow(clippy::unused_async)]
    async fn create(
        &self,
        #[valid]
        #[request_body]
        item: Item,
    ) -> Item {
        log("handler");
        item
    }

    #[put_mapping("/text")]
    #[inline(never)]
    fn text(&self, #[request_body] body: String) -> String {
        format!("len={}", body.len())
    }

    #[get_mapping("/panic")]
    fn panic(&self) -> String {
        panic!("handler panicked")
    }

    #[get_mapping("/teapot")]
    fn teapot(&self) -> Result<String, Teapot> {
        Err(Teapot("short and stout".into()))
    }

    #[get_mapping("/local")]
    fn local(&self) -> Result<String, std::fmt::Error> {
        Err(std::fmt::Error)
    }

    #[get_mapping(path = "/v", params = "version=2")]
    fn v2(&self) -> &'static str {
        "two"
    }

    #[get_mapping("/v")]
    fn v_any(&self) -> &'static str {
        "any"
    }

    #[get_mapping("/files/{*path}")]
    fn files(&self, #[path_variable] path: String) -> String {
        path
    }

    #[get_mapping("/opt")]
    fn opt(
        &self,
        #[request_param] n: Option<i64>,
        #[request_header("X-N")] h: Option<u8>,
    ) -> String {
        format!("{n:?} {h:?}")
    }

    #[delete_mapping("/items/{id}")]
    fn delete(&self, #[path_variable] id: u64) -> ResponseEntity<()> {
        let _ = id;
        ResponseEntity::no_content().build()
    }

    /// Local handler: checked before the advice.
    #[exception_handler]
    fn local_error(&self, _e: &std::fmt::Error) -> ResponseEntity<String> {
        ResponseEntity::status(HttpStatus::SERVICE_UNAVAILABLE).body("local".to_string())
    }
}

#[rest_controller_advice]
pub struct Advice;

#[rest_controller_advice]
impl Advice {
    #[exception_handler(Teapot)]
    #[response_status(I_AM_A_TEAPOT)]
    fn teapot(&self, e: &Teapot, req: &Request) -> ProblemDetail {
        let mut p = ProblemDetail::for_status_and_detail(418, &e.to_string());
        p.set_instance(req.path());
        p
    }
}

struct Recorder;

impl HandlerInterceptor for Recorder {
    fn pre_handle(
        &self,
        _r: &Request,
        _s: &mut Response,
        h: &HandlerMethod,
    ) -> Result<bool, HandlerError> {
        log(&format!("pre {}", h.name));
        Ok(true)
    }
    fn post_handle(
        &self,
        _r: &Request,
        _s: &mut Response,
        _h: &HandlerMethod,
    ) -> Result<(), HandlerError> {
        log("post");
        Ok(())
    }
    fn after_completion(
        &self,
        _r: &Request,
        res: &Response,
        _h: &HandlerMethod,
        e: Option<&HandlerError>,
    ) {
        log(&format!("after {} {}", res.status().value(), e.is_some()));
    }
}

#[ultrafast_webmvc::__private::component(provides(dyn WebMvcConfigurer))]
pub struct Config;

impl WebMvcConfigurer for Config {
    fn add_interceptors(&self, registry: &mut InterceptorRegistry) {
        registry.add(MappedInterceptor::new(Arc::new(Recorder)).add_path_patterns(&["/api/items"]));
    }
}

struct Server {
    ctx: ApplicationContext,
    base: String,
    client: reqwest::Client,
}

fn start() -> Server {
    let env = ultrafast_context::StandardEnvironment::new();
    env.property_sources().add_first(
        ultrafast_context::MapPropertySource::new("test")
            .with_property("server.port", "0")
            .with_property("server.address", "127.0.0.1")
            .with_property("server.max-body-size", "1024"),
    );
    let ctx = ApplicationContext::builder()
        .environment(env)
        .scan(module_path!())
        .refresh()
        .expect("context refreshes");
    let server = ctx.get_bean::<WebServer>().expect("web server bean");
    let addr = server.local_addr().expect("server started");
    Server {
        ctx,
        base: format!("http://{addr}"),
        client: reqwest::Client::new(),
    }
}

async fn send(
    s: &Server,
    method: &str,
    path: &str,
    ct: Option<&str>,
    body: Vec<u8>,
) -> (u16, String, String) {
    let mut rb = s.client.request(
        reqwest::Method::from_bytes(method.as_bytes()).unwrap(),
        format!("{}{path}", s.base),
    );
    if let Some(ct) = ct {
        rb = rb.header("Content-Type", ct);
    }
    let res = rb.body(body).send().await.expect("request");
    let status = res.status().as_u16();
    let ct = res
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    (status, ct, res.text().await.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn dispatcher_end_to_end() {
    let s = tokio::task::spawn_blocking(start).await.unwrap();

    // Query<T> binding.
    let (st, _, body) = send(&s, "GET", "/api/page?page=3", None, vec![]).await;
    assert_eq!((st, body.as_str()), (200, "page=3 size=20"));
    let (st, ct, _) = send(&s, "GET", "/api/page?page=x", None, vec![]).await;
    assert_eq!((st, ct.as_str()), (400, "application/problem+json"));

    // Interceptor order, #[response_status], foreign attribute (#[track_caller]) kept.
    EVENTS.lock().unwrap().clear();
    let (st, _, body) = send(
        &s,
        "POST",
        "/api/items",
        Some("application/json"),
        br#"{"name":"a","qty":2}"#.to_vec(),
    )
    .await;
    assert_eq!(st, 201);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({"name":"a","qty":2})
    );
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [
            "pre ApiController::create",
            "handler",
            "post",
            "after 201 false"
        ]
    );

    // Validation failure reaches afterCompletion with the error.
    EVENTS.lock().unwrap().clear();
    let (st, _, body) = send(
        &s,
        "POST",
        "/api/items",
        Some("application/json"),
        br#"{"name":"","qty":2}"#.to_vec(),
    )
    .await;
    assert_eq!(st, 400);
    assert!(body.contains("Invalid request content."));
    assert_eq!(
        *EVENTS.lock().unwrap(),
        ["pre ApiController::create", "after 400 true"]
    );

    // Invalid JSON and invalid UTF-8 are 400s, never panics.
    let (st, _, body) = send(
        &s,
        "POST",
        "/api/items",
        Some("application/json"),
        b"{not json".to_vec(),
    )
    .await;
    assert_eq!(st, 400);
    assert!(body.contains("Failed to read request"));
    let (st, _, _) = send(
        &s,
        "PUT",
        "/api/text",
        Some("text/plain"),
        vec![0xff, 0xfe, 0x41],
    )
    .await;
    assert_eq!(st, 400);
    let (st, _, body) = send(
        &s,
        "PUT",
        "/api/text",
        Some("text/plain"),
        "héllo".as_bytes().to_vec(),
    )
    .await;
    assert_eq!((st, body.as_str()), (200, "len=6"));

    // consumes mismatch is a 415.
    let (st, _, _) = send(
        &s,
        "POST",
        "/api/items",
        Some("application/xml"),
        b"<a/>".to_vec(),
    )
    .await;
    assert_eq!(st, 415);

    // Body limit: 413 problem detail.
    let (st, ct, body) = send(&s, "PUT", "/api/text", Some("text/plain"), vec![b'a'; 4096]).await;
    assert_eq!((st, ct.as_str()), (413, "application/problem+json"));
    assert!(body.contains("\"status\":413"));

    // A panicking handler is a 500 and the server keeps serving.
    let (st, _, body) = send(&s, "GET", "/api/panic", None, vec![]).await;
    assert_eq!(st, 500);
    assert!(body.contains("\"instance\":\"/api/panic\""));
    let (st, _, _) = send(&s, "GET", "/api/page?page=1", None, vec![]).await;
    assert_eq!(st, 200);

    // Advice with #[response_status] and a request parameter; local handler wins.
    let (st, _, body) = send(&s, "GET", "/api/teapot", None, vec![]).await;
    assert_eq!(st, 418);
    assert!(body.contains("\"instance\":\"/api/teapot\""));
    let (st, _, body) = send(&s, "GET", "/api/local", None, vec![]).await;
    assert_eq!((st, body.as_str()), (503, "local"));

    // params condition picks the more specific mapping.
    let (_, _, body) = send(&s, "GET", "/api/v?version=2", None, vec![]).await;
    assert_eq!(body, "two");
    let (_, _, body) = send(&s, "GET", "/api/v?version=1", None, vec![]).await;
    assert_eq!(body, "any");

    // Capture-the-rest variable and optional arguments.
    let (_, _, body) = send(&s, "GET", "/api/files/a/b%20c.txt", None, vec![]).await;
    assert_eq!(body, "/a/b c.txt");
    let (_, _, body) = send(&s, "GET", "/api/opt?n=5", None, vec![]).await;
    assert_eq!(body, "Some(5) None");

    // ResponseEntity without body.
    let (st, _, body) = send(&s, "DELETE", "/api/items/7", None, vec![]).await;
    assert_eq!((st, body.as_str()), (204, ""));

    // Graceful stop on close: the port is released.
    let base = s.base.clone();
    tokio::task::spawn_blocking(move || s.ctx.close())
        .await
        .unwrap();
    assert!(
        reqwest::get(format!("{base}/api/page?page=1"))
            .await
            .is_err()
    );
}
