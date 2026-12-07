//! End-to-end test of the reactive container integration: a `#[rest_controller]` with
//! `Future` / `Stream` / server-sent-event handler methods and a `RouterBean`, served by the
//! `reactiveWebServer` bean of a scanned context. Not a Spring port (not in the ledger).

use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};
use ultrafast_context::ApplicationContext;
use ultrafast_webflux::web::{HttpStatus, MediaType};
use ultrafast_webflux::{
    HandlerFunction, ReactiveWebServer, ResponseStatusException, RouterBean, RouterFunction,
    RouterFunctions, ServerResponse, ServerSentEvent, WebClient, rest_controller,
    text_event_stream,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    id: u32,
    name: String,
}

#[ultrafast_macros::component]
pub struct Catalog;

impl Catalog {
    fn items(&self) -> Vec<Item> {
        (1..=3)
            .map(|id| Item {
                id,
                name: format!("item-{id}"),
            })
            .collect()
    }
}

#[rest_controller]
#[request_mapping("/items")]
pub struct ItemController {
    catalog: Arc<Catalog>,
}

#[rest_controller]
impl ItemController {
    /// Spring: `Mono<Item>` with a 404 `ResponseStatusException`.
    #[get_mapping("/{id}")]
    async fn one(&self, #[path_variable] id: u32) -> Result<Item, ResponseStatusException> {
        tokio::time::sleep(Duration::from_millis(1)).await;
        self.catalog
            .items()
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ResponseStatusException::new(HttpStatus::NOT_FOUND, Some("no item")))
    }

    /// Spring: `Flux<Item>`.
    #[get_mapping]
    fn all(&self) -> impl Stream<Item = Item> + Send + use<> {
        stream::iter(self.catalog.items())
    }

    /// Spring: `Flux<ServerSentEvent<String>>`.
    #[get_mapping(path = "/events", produces = "text/event-stream")]
    fn events(
        &self,
        #[request_param(default_value = "2")] count: u32,
    ) -> impl Stream<Item = ServerSentEvent<String>> + Send + use<> {
        stream::iter(0..count).map(|i| {
            ServerSentEvent::builder_data(format!("tick {i}"))
                .id(i.to_string())
                .build()
        })
    }

    /// Spring: `@PostMapping @ResponseStatus(CREATED) Mono<Item> create(@RequestBody Mono<Item>)`.
    #[post_mapping]
    #[response_status(CREATED)]
    async fn create(&self, #[request_body] item: Item) -> Item {
        item
    }
}

#[ultrafast_macros::configuration]
pub struct Routes;

#[ultrafast_macros::configuration]
impl Routes {
    #[bean]
    fn hello_routes(&self) -> Arc<dyn RouterBean> {
        let r: RouterFunction = RouterFunctions::builder()
            .get(
                "/hello",
                HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_value("Hello, WebFlux!"))),
            )
            .build();
        Arc::new(r)
    }
}

fn start() -> (ApplicationContext, String) {
    let env = ultrafast_context::StandardEnvironment::new();
    env.property_sources().add_first(
        ultrafast_context::MapPropertySource::new("test")
            .with_property("server.port", "0")
            .with_property("server.address", "127.0.0.1"),
    );
    let ctx = ApplicationContext::builder()
        .environment(env)
        .scan(module_path!())
        .refresh()
        .expect("context refreshes");
    let server = ctx
        .get_bean::<ReactiveWebServer>()
        .expect("reactive server bean");
    let base = format!("http://{}", server.local_addr().expect("started"));
    (ctx, base)
}

#[tokio::test(flavor = "multi_thread")]
async fn reactive_controller_end_to_end() {
    let (ctx, base) = tokio::task::spawn_blocking(start).await.unwrap();
    let client = WebClient::create_with(&base);

    let one = client
        .get()
        .uri("/items/{id}", &["2"])
        .retrieve()
        .body_to_mono::<Item>()
        .await
        .unwrap();
    assert_eq!(one.map(|i| i.name).as_deref(), Some("item-2"));

    let missing = client
        .get()
        .uri("/items/9", &[])
        .retrieve()
        .to_bodiless_entity()
        .await
        .unwrap_err();
    assert!(missing.to_string().starts_with("404"));

    let all: Vec<Item> = client
        .get()
        .uri("/items", &[])
        .accept(&[MediaType::application_json()])
        .retrieve()
        .body_to_flux::<Item>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(all.len(), 3);

    let ndjson = reqwest::Client::new()
        .get(format!("{base}/items"))
        .header("Accept", "application/x-ndjson")
        .send()
        .await
        .unwrap();
    assert_eq!(
        ndjson.headers()["content-type"].to_str().unwrap(),
        "application/x-ndjson"
    );
    assert_eq!(ndjson.text().await.unwrap().lines().count(), 3);

    let events: Vec<ServerSentEvent<String>> = client
        .get()
        .uri("/items/events?count=3", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_sse::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(events.len(), 3);
    assert_eq!(events[2].data().map(String::as_str), Some("tick 2"));
    assert_eq!(events[2].id(), Some("2"));

    let created = reqwest::Client::new()
        .post(format!("{base}/items"))
        .json(&Item {
            id: 7,
            name: "new".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(created.status().as_u16(), 201);

    let hello = client
        .get()
        .uri("/hello", &[])
        .retrieve()
        .body_to_mono::<String>()
        .await
        .unwrap();
    assert_eq!(hello.as_deref(), Some("Hello, WebFlux!"));

    let unknown = reqwest::get(format!("{base}/nothing")).await.unwrap();
    assert_eq!(unknown.status().as_u16(), 404);

    tokio::task::spawn_blocking(move || ctx.close())
        .await
        .unwrap();
}
