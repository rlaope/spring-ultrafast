#![allow(non_snake_case)]
//! Ports of Spring's `RequestMappingMessageConversionIntegrationTests` (spring-webflux,
//! `org.springframework.web.reactive.result.method.annotation`): annotated controllers served
//! over HTTP. Only the JSON variants; RxJava, XML (JAXB) and raw `ByteBuffer`/`Resource`
//! return values are recorded in the ledger or the gaps file.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use ultrafast_webflux::controller::controller_router;
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::ResponseEntity;
use ultrafast_webflux::{RouterFunction, ServerRequest, rest_controller, to_http_handler};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    name: String,
}

fn person(name: &str) -> Person {
    Person {
        name: name.to_string(),
    }
}

fn upper(p: Person) -> Person {
    person(&p.name.to_uppercase())
}

// ------------------------------------------------------------------------- controllers

#[rest_controller]
#[request_mapping("/person-response")]
pub struct PersonResponseBodyController;

#[rest_controller]
impl PersonResponseBodyController {
    #[get_mapping("/person")]
    fn get_person(&self) -> Person {
        person("Robert")
    }

    /// Spring: `CompletableFuture<Person>` (an already completed future).
    #[get_mapping("/completable-future")]
    fn get_completable_future(&self) -> impl Future<Output = Person> + Send + use<> {
        std::future::ready(person("Robert"))
    }

    /// Spring: `Mono<Person>`.
    #[get_mapping("/mono")]
    async fn get_mono(&self) -> Person {
        tokio::time::sleep(Duration::from_millis(1)).await;
        person("Robert")
    }

    /// Spring: `ResponseEntity<Mono<Person>>`.
    #[get_mapping("/mono-response-entity")]
    async fn get_mono_response_entity(&self) -> ResponseEntity<Person> {
        ResponseEntity::ok_body(person("Robert"))
    }

    #[get_mapping("/list")]
    fn get_list(&self) -> Vec<Person> {
        vec![person("Robert"), person("Marie")]
    }

    /// Spring: `Publisher<Person>`.
    #[get_mapping("/publisher")]
    fn get_publisher(&self) -> impl Stream<Item = Person> + Send + use<> {
        stream::iter(vec![person("Robert"), person("Marie")])
    }

    /// Spring: `Flux<Person>`.
    #[get_mapping("/flux")]
    fn get_flux(&self) -> impl Stream<Item = Person> + Send + use<> {
        stream::iter(vec![person("Robert"), person("Marie")]).then(|p| async move {
            tokio::task::yield_now().await;
            p
        })
    }
}

#[rest_controller]
#[request_mapping("/person-transform")]
pub struct PersonTransformationController;

fn persons_of(request: ServerRequest) -> impl Stream<Item = Person> + Send + use<> {
    request
        .body_to_flux::<Person>()
        .filter_map(|r| async move { r.ok() })
}

#[rest_controller]
impl PersonTransformationController {
    #[post_mapping("/person")]
    fn transform_person(&self, #[request_body] person: Person) -> Person {
        upper(person)
    }

    /// Spring: `CompletableFuture<Person> transform(@RequestBody CompletableFuture<Person>)`.
    #[post_mapping("/completable-future")]
    fn transform_completable_future(
        &self,
        request: ServerRequest,
    ) -> impl Future<Output = Result<Person, ultrafast_webflux::HandlerError>> + Send + use<> {
        async move { request.body_to_mono::<Person>().await.map(upper) }
    }

    /// Spring: `Mono<Person> transform(@RequestBody Mono<Person>)`.
    #[post_mapping("/mono")]
    async fn transform_mono(&self, #[request_body] person: Person) -> Person {
        upper(person)
    }

    /// Spring: `Publisher<Person> transform(@RequestBody Publisher<Person>)`.
    #[post_mapping("/publisher")]
    fn transform_publisher(
        &self,
        request: ServerRequest,
    ) -> impl Stream<Item = Person> + Send + use<> {
        persons_of(request).map(upper)
    }

    /// Spring: `Flux<Person> transform(@RequestBody Flux<Person>)`.
    #[post_mapping("/flux")]
    fn transform_flux(&self, request: ServerRequest) -> impl Stream<Item = Person> + Send + use<> {
        persons_of(request).map(upper)
    }

    /// Spring: `transformFlux(persons).delayElements(Duration.ofMillis(10))`.
    #[post_mapping("/flux-delayed")]
    fn transform_delayed(
        &self,
        request: ServerRequest,
    ) -> impl Stream<Item = Person> + Send + use<> {
        persons_of(request).map(upper).then(|p| async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            p
        })
    }
}

/// Spring: `PersonCreateController#persons`, one list per endpoint so parallel tests do not
/// see each other's entries.
static CREATED_PUBLISHER: Mutex<Vec<Person>> = Mutex::new(Vec::new());
static CREATED_MONO: Mutex<Vec<Person>> = Mutex::new(Vec::new());
static CREATED_FLUX: Mutex<Vec<Person>> = Mutex::new(Vec::new());

async fn collect_into(request: ServerRequest, into: &'static Mutex<Vec<Person>>) {
    let mut items = request.body_to_flux::<Person>();
    while let Some(Ok(p)) = items.next().await {
        into.lock().unwrap().push(p);
    }
}

#[rest_controller]
#[request_mapping("/person-create")]
pub struct PersonCreateController;

#[rest_controller]
impl PersonCreateController {
    /// Spring: `Publisher<Void> create(@RequestBody Publisher<Person>)`.
    #[post_mapping("/publisher")]
    async fn create_with_publisher(&self, request: ServerRequest) {
        collect_into(request, &CREATED_PUBLISHER).await;
    }

    /// Spring: `Mono<Void> create(@RequestBody Mono<Person>)`.
    #[post_mapping("/mono")]
    async fn create_with_mono(&self, #[request_body] person: Person) {
        CREATED_MONO.lock().unwrap().push(person);
    }

    /// Spring: `Mono<Void> create(@RequestBody Flux<Person>)`.
    #[post_mapping("/flux")]
    async fn create_with_flux(&self, request: ServerRequest) {
        collect_into(request, &CREATED_FLUX).await;
    }
}

// ----------------------------------------------------------------------------- harness

fn start() -> (BoundServer, String) {
    let router: RouterFunction = controller_router(Arc::new(PersonResponseBodyController))
        .and(controller_router(Arc::new(PersonTransformationController)))
        .and(controller_router(Arc::new(PersonCreateController)));
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    (server, base)
}

struct Fetched {
    status: u16,
    content_length: Option<u64>,
    body: String,
}

/// Spring: `performGet(url, Accept: application/json, ..)`.
async fn perform_get(path: &str) -> Fetched {
    let (_server, base) = start();
    let res = reqwest::Client::new()
        .get(format!("{base}{path}"))
        .header("Accept", "application/json")
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    let content_length = res.content_length();
    let body = res.text().await.unwrap();
    Fetched {
        status,
        content_length,
        body,
    }
}

/// Spring: `performPost(url, Content-Type: application/json, body, Accept, ..)`.
async fn perform_post<T: Serialize>(path: &str, body: &T, accept: &str) -> Fetched {
    let (_server, base) = start();
    let res = reqwest::Client::new()
        .post(format!("{base}{path}"))
        .header("Content-Type", "application/json")
        .header("Accept", accept)
        .body(serde_json::to_vec(body).unwrap())
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    let content_length = res.content_length();
    let body = res.text().await.unwrap();
    Fetched {
        status,
        content_length,
        body,
    }
}

fn as_person(f: &Fetched) -> Person {
    assert_eq!(f.status, 200, "body: {}", f.body);
    serde_json::from_str(&f.body).unwrap()
}

fn as_persons(f: &Fetched) -> Vec<Person> {
    assert_eq!(f.status, 200, "body: {}", f.body);
    serde_json::from_str(&f.body).unwrap()
}

// -------------------------------------------------- RequestMappingMessageConversionIntegrationTests

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body() {
    let f = perform_get("/person-response/person").await;
    assert_eq!(f.content_length, Some(17));
    assert_eq!(as_person(&f), person("Robert"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_completable_future()
 {
    let f = perform_get("/person-response/completable-future").await;
    assert_eq!(f.content_length, Some(17));
    assert_eq!(as_person(&f), person("Robert"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_mono() {
    let f = perform_get("/person-response/mono").await;
    assert_eq!(f.content_length, Some(17));
    assert_eq!(as_person(&f), person("Robert"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_mono_response_entity()
 {
    let f = perform_get("/person-response/mono-response-entity").await;
    assert_eq!(f.content_length, Some(17));
    assert_eq!(as_person(&f), person("Robert"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_list() {
    let f = perform_get("/person-response/list").await;
    assert_eq!(f.content_length, Some(36));
    assert_eq!(as_persons(&f), vec![person("Robert"), person("Marie")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_publisher()
{
    let f = perform_get("/person-response/publisher").await;
    // Spring: `getContentLength() == -1` (streamed, no Content-Length).
    assert_eq!(f.content_length, None);
    assert_eq!(as_persons(&f), vec![person("Robert"), person("Marie")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_response_body_with_flux() {
    let f = perform_get("/person-response/flux").await;
    assert_eq!(as_persons(&f), vec![person("Robert"), person("Marie")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform() {
    let f = perform_post(
        "/person-transform/person",
        &person("Robert"),
        "application/json",
    )
    .await;
    assert_eq!(as_person(&f), person("ROBERT"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform_with_completable_future()
 {
    let f = perform_post(
        "/person-transform/completable-future",
        &person("Robert"),
        "application/json",
    )
    .await;
    assert_eq!(as_person(&f), person("ROBERT"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform_with_mono() {
    let f = perform_post(
        "/person-transform/mono",
        &person("Robert"),
        "application/json",
    )
    .await;
    assert_eq!(as_person(&f), person("ROBERT"));
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform_with_publisher() {
    let req = vec![person("Robert"), person("Marie")];
    let f = perform_post("/person-transform/publisher", &req, "application/json").await;
    assert_eq!(as_persons(&f), vec![person("ROBERT"), person("MARIE")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform_with_flux() {
    let req = vec![person("Robert"), person("Marie")];
    let f = perform_post("/person-transform/flux", &req, "application/json").await;
    assert_eq!(as_persons(&f), vec![person("ROBERT"), person("MARIE")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_transform_with_flux_delayed()
{
    let req = vec![person("Robert"), person("Marie")];
    let f = perform_post("/person-transform/flux-delayed", &req, "application/json").await;
    assert_ne!(f.content_length, Some(0));
    assert_eq!(as_persons(&f), vec![person("ROBERT"), person("MARIE")]);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_create_with_publisher_json() {
    let req = vec![person("Robert"), person("Marie")];
    let f = perform_post("/person-create/publisher", &req, "*/*").await;
    assert_eq!(f.status, 200);
    assert_eq!(CREATED_PUBLISHER.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_create_with_mono() {
    let f = perform_post("/person-create/mono", &person("Robert"), "*/*").await;
    assert_eq!(f.status, 200);
    assert_eq!(CREATED_MONO.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn request_mapping_message_conversion_integration_tests__person_create_with_flux_json() {
    let req = vec![person("Robert"), person("Marie")];
    let f = perform_post("/person-create/flux", &req, "*/*").await;
    assert_eq!(f.status, 200);
    assert_eq!(CREATED_FLUX.lock().unwrap().len(), 2);
}
