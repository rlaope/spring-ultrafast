//! R1 port of `ServletAnnotationControllerHandlerMethodTests#routerFunction`.
//!
//! Spring registers a `RouterFunction` bean (`route().GET("/foo", ...)`) and dispatches
//! `GET /foo` through `DispatcherServlet`. ultrafast-webmvc has no functional `RouterFunction`
//! type; its programmatic equivalent is `DispatcherBuilder::route` with a closure handler,
//! dispatched in-process the same way.
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod, MediaType};
use ultrafast_webmvc::{
    Dispatcher, HandlerFuture, HandlerMethod, Invocation, Reply, Request, RequestMappingInfo,
};

#[test]
fn servlet_annotation_controller_handler_method_tests__router_function() {
    let info = || {
        RequestMappingInfo::paths(&["/foo"])
            .methods(&[HttpMethod::GET])
            .build()
            .unwrap()
    };
    let handler = HandlerMethod {
        name: "routerFunction".to_string(),
        mapping: info(),
        response_status: None,
        invoke: Arc::new(|_inv: Invocation| -> HandlerFuture {
            Box::pin(async {
                Ok(Reply::bytes(
                    Bytes::from_static(b"foo-body"),
                    Some(MediaType::text_plain()),
                ))
            })
        }),
    };
    let dispatcher = Dispatcher::builder().route(info(), handler).build();
    let request = Request::new(HttpMethod::GET, "/foo", HttpHeaders::new(), Bytes::new());
    let response = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(dispatcher.dispatch(request));
    assert_eq!(response.status().value(), 200);
    assert_eq!(&response.body()[..], b"foo-body");
}
