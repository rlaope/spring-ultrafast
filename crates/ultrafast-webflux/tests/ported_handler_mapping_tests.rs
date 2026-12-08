#![allow(non_snake_case)]
//! Ports of Spring's `SimpleUrlHandlerMappingIntegrationTests`,
//! `MessageWriterResultHandlerTests` and `RequestMappingInfoHandlerMappingTests` (spring-webflux)
//! where the behaviour exists here: URL-mapped handlers are router functions, result writing is `ServerResponse::write_to`,
//! and request-mapping lookup is a `#[rest_controller]` router.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use ultrafast_webflux::controller::controller_router;
use ultrafast_webflux::server::BoundServer;
use ultrafast_webflux::web::MediaType;
use ultrafast_webflux::{
    Context, HandlerFunction, IntoServerResponse, ResponseStatusException, RouterFunction,
    RouterFunctions, ServerHttpRequest, ServerRequest, ServerResponse, ServerWebExchange,
    URI_TEMPLATE_VARIABLES_ATTRIBUTE, rest_controller, to_http_handler,
};

// ------------------------------------------------------ SimpleUrlHandlerMappingIntegrationTests

/// Spring's `WebConfig#handlerMapping`: `/foo`, `/bar` write raw bytes, `/header` sets `foo: bar`.
fn url_router() -> RouterFunction {
    RouterFunctions::builder()
        .get(
            "/foo",
            HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_bytes("foo"))),
        )
        .get(
            "/bar",
            HandlerFunction::sync(|_| Ok(ServerResponse::ok().body_bytes("bar"))),
        )
        .get(
            "/header",
            HandlerFunction::sync(|_| Ok(ServerResponse::ok().header("foo", "bar").build())),
        )
        .build()
}

fn serve(router: RouterFunction) -> (BoundServer, String) {
    let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = BoundServer::start(to_http_handler(router), addr, Duration::from_secs(5)).unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    (server, base)
}

#[tokio::test]
async fn simple_url_handler_mapping_integration_tests__request_to_foo_handler() {
    let (_s, base) = serve(url_router());
    let res = reqwest::get(format!("{base}/foo")).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert_eq!(&res.bytes().await.unwrap()[..], b"foo");
}

#[tokio::test]
async fn simple_url_handler_mapping_integration_tests__request_to_bar_handler() {
    let (_s, base) = serve(url_router());
    let res = reqwest::get(format!("{base}/bar")).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert_eq!(&res.bytes().await.unwrap()[..], b"bar");
}

#[tokio::test]
async fn simple_url_handler_mapping_integration_tests__request_to_header_setting_handler() {
    let (_s, base) = serve(url_router());
    let res = reqwest::get(format!("{base}/header")).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    assert_eq!(res.headers()["foo"].to_str().unwrap(), "bar");
}

#[tokio::test]
async fn simple_url_handler_mapping_integration_tests__handler_not_found() {
    let (_s, base) = serve(url_router());
    let res = reqwest::get(format!("{base}/oops")).await.unwrap();
    assert_eq!(res.status().as_u16(), 404);
}

// ------------------------------------------------------------ MessageWriterResultHandlerTests

async fn write_body(response: ServerResponse) -> ServerWebExchange {
    let exchange = ServerWebExchange::from(ServerHttpRequest::get("/path").build());
    response
        .write_to(&exchange, &Context::default())
        .await
        .unwrap();
    exchange
}

#[tokio::test]
async fn message_writer_result_handler_tests__void_return_type() {
    // Spring: `void`, `Mono<Void>`, `Flux<Void>`: no content type, nothing written.
    let exchange = write_body(().into_server_response().unwrap()).await;
    assert_eq!(exchange.response().headers().get("Content-Type"), None);
    assert_eq!(exchange.response().body_as_string().await.unwrap(), "");
}

#[derive(Serialize)]
struct SimpleBean {
    id: i64,
    name: String,
}

#[tokio::test]
async fn message_writer_result_handler_tests__jackson_type_with_sub_type() {
    let body = SimpleBean {
        id: 123,
        name: "foo".into(),
    };
    let exchange = write_body(ServerResponse::ok().body_value(body)).await;
    assert_eq!(
        exchange.response().headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(
        exchange.response().body_as_string().await.unwrap(),
        "{\"id\":123,\"name\":\"foo\"}"
    );
}

#[tokio::test]
async fn message_writer_result_handler_tests__jackson_type_with_sub_type_of_list_element() {
    let body = vec![
        SimpleBean {
            id: 123,
            name: "foo".into(),
        },
        SimpleBean {
            id: 456,
            name: "bar".into(),
        },
    ];
    let exchange = write_body(ServerResponse::ok().body_value(body)).await;
    assert_eq!(
        exchange.response().headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(
        exchange.response().body_as_string().await.unwrap(),
        "[{\"id\":123,\"name\":\"foo\"},{\"id\":456,\"name\":\"bar\"}]"
    );
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ParentClass {
    Foo {
        #[serde(rename = "parentProperty")]
        parent_property: String,
    },
    Bar {
        #[serde(rename = "parentProperty")]
        parent_property: String,
    },
}

#[tokio::test]
async fn message_writer_result_handler_tests__jackson_type_of_list_element() {
    // Spring: `@JsonTypeInfo(property = "type")` on the parent class; serde's internally
    // tagged enum writes the same shape.
    let body = vec![
        ParentClass::Foo {
            parent_property: "foo".into(),
        },
        ParentClass::Bar {
            parent_property: "bar".into(),
        },
    ];
    let exchange = write_body(ServerResponse::ok().body_value(body)).await;
    assert_eq!(
        exchange.response().headers().get_content_type(),
        Some(MediaType::application_json())
    );
    assert_eq!(
        exchange.response().body_as_string().await.unwrap(),
        "[{\"type\":\"foo\",\"parentProperty\":\"foo\"},{\"type\":\"bar\",\"parentProperty\":\"bar\"}]"
    );
}

// ------------------------------------------------------- RequestMappingInfoHandlerMappingTests

#[rest_controller]
pub struct TestController;

#[rest_controller]
impl TestController {
    #[get_mapping("/foo")]
    fn foo(&self) -> String {
        "foo".into()
    }

    #[request_mapping(path = "/ba*", method = ["GET", "HEAD"])]
    fn bar(&self) -> String {
        "bar".into()
    }

    #[request_mapping("")]
    fn empty(&self) -> String {
        "empty".into()
    }
}

async fn dispatch(request: ServerHttpRequest) -> Result<String, ultrafast_webflux::HandlerError> {
    let router = controller_router(Arc::new(TestController));
    let exchange = ServerWebExchange::from(request);
    let req = ServerRequest::new(exchange.clone(), Default::default());
    let Some(handler) = router.route(&req) else {
        return Err(Box::new(ResponseStatusException::new(
            ultrafast_webflux::web::HttpStatus::NOT_FOUND,
            None,
        )));
    };
    let res = handler.handle(req).await?;
    res.write_to(&exchange, &Context::default()).await?;
    exchange.response().body_as_string().await
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__get_handler_direct_match() {
    assert_eq!(
        dispatch(ServerHttpRequest::get("/foo").build())
            .await
            .unwrap(),
        "foo"
    );
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__get_handler_glob_match() {
    assert_eq!(
        dispatch(ServerHttpRequest::get("/bar").build())
            .await
            .unwrap(),
        "bar"
    );
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__get_handler_empty_path_match() {
    assert_eq!(
        dispatch(ServerHttpRequest::get("").build()).await.unwrap(),
        "empty"
    );
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__handle_match_uri_template_variables() {
    let router = RouterFunctions::builder()
        .get(
            "/{path1}/{path2}",
            HandlerFunction::sync(|_| Ok(ServerResponse::ok().build())),
        )
        .build();
    let req = ServerRequest::from_mock(ServerHttpRequest::get("/1/2").build());
    assert!(router.route(&req).is_some());
    let vars = req
        .attribute::<HashMap<String, String>>(URI_TEMPLATE_VARIABLES_ATTRIBUTE)
        .unwrap();
    assert_eq!(vars.get("path1").map(String::as_str), Some("1"));
    assert_eq!(vars.get("path2").map(String::as_str), Some("2"));
}

#[tokio::test]
async fn request_mapping_info_handler_mapping_tests__handle_match_uri_template_variables_decode() {
    let router = RouterFunctions::builder()
        .get(
            "/{group}/{identifier}",
            HandlerFunction::sync(|req: ServerRequest| {
                let id: String = ultrafast_webflux::controller::path_variable(&req, "identifier")?;
                let group: String = ultrafast_webflux::controller::path_variable(&req, "group")?;
                Ok(ServerResponse::ok().body_value(format!("{group}|{id}")))
            }),
        )
        .build();
    let req = ServerRequest::from_mock(ServerHttpRequest::get("/group/a%2Fb").build());
    let exchange = req.exchange().clone();
    let handler = router.route(&req).expect("matched");
    let res = handler.handle(req).await.unwrap();
    res.write_to(&exchange, &Context::default()).await.unwrap();
    assert_eq!(
        exchange.response().body_as_string().await.unwrap(),
        "group|a/b"
    );
}
