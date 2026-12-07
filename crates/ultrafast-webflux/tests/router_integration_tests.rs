#![allow(non_snake_case)]
//! Ports of Spring's router function integration tests (`NestedRouteIntegrationTests`,
//! `SseHandlerFunctionIntegrationTests`, `PublisherHandlerFunctionIntegrationTests`): the
//! routes run on the real hyper server and are called over HTTP.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::{HttpMethod, MediaType};
use ultrafast_webflux::{
    HandlerFunction, RequestPredicates, RouterFunction, RouterFunctions, ServerRequest,
    ServerResponse, ServerSentEvent, WebClient, text_event_stream, to_http_handler,
};

fn start(router: RouterFunction) -> (BoundServer, String) {
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    (server, base)
}

// --------------------------------------------------------------- NestedRouteIntegrationTests

/// Spring: `NestedHandler#pattern`.
fn pattern() -> HandlerFunction {
    HandlerFunction::sync(|req: ServerRequest| {
        let p = req
            .matching_pattern()
            .map(|p| p.get_pattern_string().to_string())
            .unwrap_or_default();
        Ok(ServerResponse::ok().body_value(p))
    })
}

/// Java's `Map#toString` for the path variables (sorted, as the tests only check `contains`
/// except for one-entry maps).
fn java_map(m: &std::collections::HashMap<String, String>) -> String {
    let sorted: BTreeMap<_, _> = m.iter().collect();
    let parts: Vec<String> = sorted.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{{{}}}", parts.join(", "))
}

/// Spring: `NestedHandler#variables`.
fn variables() -> HandlerFunction {
    HandlerFunction::sync(|req: ServerRequest| {
        let vars = req.path_variables();
        let p = req
            .matching_pattern()
            .map(|p| p.get_pattern_string().to_string())
            .unwrap_or_default();
        let items: Vec<String> = if p.is_empty() {
            vec![java_map(&vars)]
        } else {
            vec![p, "\n".to_string(), java_map(&vars)]
        };
        Ok(ServerResponse::ok()
            .content_type(&MediaType::text_plain())
            .body_stream(futures_util::stream::iter(items)))
    })
}

fn nested_router() -> RouterFunction {
    use RequestPredicates as P;
    RouterFunctions::nest(
        P::path("/foo/"),
        RouterFunctions::route(P::GET("/bar"), pattern()).and_route(P::GET("/baz"), pattern()),
    )
    .and_nest(
        P::GET("{foo}"),
        RouterFunctions::route(P::GET("/bar"), variables()).and(RouterFunctions::nest(
            P::GET("/{bar}"),
            RouterFunctions::route(P::GET("/{baz}"), variables()),
        )),
    )
    .and_route(
        P::path("/{qux}/quux").and(P::method(HttpMethod::GET)),
        variables(),
    )
    .and_route(P::all(), variables())
}

async fn get(base: &str, path: &str) -> (u16, String) {
    let r = reqwest::get(format!("{base}{path}")).await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__bar() {
    let (_s, base) = start(nested_router());
    assert_eq!(get(&base, "/foo/bar").await, (200, "/foo/bar".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__baz() {
    let (_s, base) = start(nested_router());
    assert_eq!(get(&base, "/foo/baz").await, (200, "/foo/baz".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__variables() {
    let (_s, base) = start(nested_router());
    let (status, body) = get(&base, "/1/2/3").await;
    assert_eq!(status, 200);
    assert!(body.starts_with("/{foo}/{bar}/{baz}"), "{body}");
    assert!(
        body.contains("foo=1") && body.contains("bar=2") && body.contains("baz=3"),
        "{body}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__parent_variables() {
    let (_s, base) = start(nested_router());
    assert_eq!(
        get(&base, "/1/bar").await,
        (200, "/{foo}/bar\n{foo=1}".to_string())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__remove_failed_nested_path_variables() {
    let (_s, base) = start(nested_router());
    assert_eq!(
        get(&base, "/qux/quux").await,
        (200, "/{qux}/quux\n{qux=qux}".to_string())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_route_integration_tests__remove_failed_path_variables_and() {
    let (_s, base) = start(nested_router());
    let r = reqwest::Client::new()
        .post(format!("{base}/qux/quux"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.text().await.unwrap(), "{}");
}

// --------------------------------------------------------- SseHandlerFunctionIntegrationTests

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Person {
    name: String,
}

/// Spring: `testInterval(Duration.ofMillis(1), 2)`.
fn interval() -> impl futures_util::Stream<Item = u64> + Send + 'static {
    futures_util::stream::iter(0..2u64).then(|i| async move {
        tokio::time::sleep(Duration::from_millis(1)).await;
        i
    })
}

fn sse_router() -> RouterFunction {
    RouterFunctions::route(
        RequestPredicates::GET("/string"),
        HandlerFunction::sync(|_| {
            Ok(ServerResponse::ok()
                .content_type(&text_event_stream())
                .body_stream(interval().map(|i| format!("foo {i}"))))
        }),
    )
    .and(RouterFunctions::route(
        RequestPredicates::GET("/person"),
        HandlerFunction::sync(|_| {
            Ok(ServerResponse::ok()
                .content_type(&text_event_stream())
                .body_stream(interval().map(|i| Person {
                    name: format!("foo {i}"),
                })))
        }),
    ))
    .and(RouterFunctions::route(
        RequestPredicates::GET("/event"),
        HandlerFunction::sync(|_| {
            Ok(ServerResponse::ok().sse(interval().map(|i| {
                ServerSentEvent::builder_data("foo".to_string())
                    .id(i.to_string())
                    .comment("bar")
                    .build()
            })))
        }),
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn sse_handler_function_integration_tests__sse_as_string() {
    let (_s, base) = start(sse_router());
    let client = WebClient::create_with(&base);
    let result: Vec<String> = client
        .get()
        .uri("/string", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_flux::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(result, vec!["foo 0".to_string(), "foo 1".to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn sse_handler_function_integration_tests__sse_as_person() {
    let (_s, base) = start(sse_router());
    let client = WebClient::create_with(&base);
    let result: Vec<Person> = client
        .get()
        .uri("/person", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_flux::<Person>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(
        result,
        vec![
            Person {
                name: "foo 0".into()
            },
            Person {
                name: "foo 1".into()
            }
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sse_handler_function_integration_tests__sse_as_event() {
    let (_s, base) = start(sse_router());
    let client = WebClient::create_with(&base);
    let events: Vec<ServerSentEvent<String>> = client
        .get()
        .uri("/event", &[])
        .accept(&[text_event_stream()])
        .retrieve()
        .body_to_sse::<String>()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(events.len(), 2);
    for (i, e) in events.iter().enumerate() {
        assert_eq!(e.id(), Some(i.to_string().as_str()));
        assert_eq!(e.data().map(String::as_str), Some("foo"));
        assert_eq!(e.comment(), Some("bar"));
        assert_eq!(e.event(), None);
        assert_eq!(e.retry(), None);
    }
}

// --------------------------------------------------- PublisherHandlerFunctionIntegrationTests

fn person_router() -> RouterFunction {
    RouterFunctions::route(
        RequestPredicates::GET("/mono"),
        HandlerFunction::sync(|_| {
            Ok(ServerResponse::ok().body_future(async {
                Ok(Person {
                    name: "John".into(),
                })
            }))
        }),
    )
    .and(RouterFunctions::route(
        RequestPredicates::POST("/mono"),
        HandlerFunction::sync(|req: ServerRequest| {
            Ok(ServerResponse::ok().body_future(async move { req.body_to_mono::<Person>().await }))
        }),
    ))
    .and(RouterFunctions::route(
        RequestPredicates::GET("/flux"),
        HandlerFunction::sync(|_| {
            Ok(
                ServerResponse::ok().body_stream(futures_util::stream::iter(vec![
                    Person {
                        name: "John".into(),
                    },
                    Person {
                        name: "Jane".into(),
                    },
                ])),
            )
        }),
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn publisher_handler_function_integration_tests__mono() {
    let (_s, base) = start(person_router());
    let r = reqwest::get(format!("{base}/mono")).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let p: Person = r.json().await.unwrap();
    assert_eq!(p.name, "John");
}

#[tokio::test(flavor = "multi_thread")]
async fn publisher_handler_function_integration_tests__flux() {
    let (_s, base) = start(person_router());
    let r = reqwest::get(format!("{base}/flux")).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let body: Vec<Person> = r.json().await.unwrap();
    assert_eq!(body.len(), 2);
    assert_eq!(body[0].name, "John");
    assert_eq!(body[1].name, "Jane");
}

#[tokio::test(flavor = "multi_thread")]
async fn publisher_handler_function_integration_tests__post_mono() {
    let (_s, base) = start(person_router());
    let r = reqwest::Client::new()
        .post(format!("{base}/mono"))
        .header("Content-Type", "application/json")
        .body(r#"{"name":"Jack"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let p: Person = r.json().await.unwrap();
    assert_eq!(p.name, "Jack");
}
