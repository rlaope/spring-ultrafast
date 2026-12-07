//! Replaces Spring Framework's `spring-webmvc` module.
//!
//! A `DispatcherServlet`-shaped pipeline on hyper: handler mappings built from
//! `#[rest_controller]` / `#[controller]` beans and `#[get_mapping]`-style methods (see
//! `ultrafast-web-macros`), argument resolution, `#[valid]` validation, `#[exception_handler]` +
//! `#[controller_advice]`, `HandlerInterceptor`s, static resources, content negotiation through
//! the `ultrafast-web` codecs, RFC 9457 problem details for framework errors, and an embedded
//! server started on context refresh and stopped gracefully on close.
//!
//! Design and extension points: `crates/ultrafast-webmvc/DESIGN.md`.

pub mod args;
pub mod condition;
pub mod dispatcher;
pub mod error;
pub mod handler;
pub mod reply;
pub mod request;
pub mod resource;
pub mod server;

pub use args::{FromRequest, Invocation, Query};
pub use condition::RequestMappingInfo;
pub use dispatcher::{Dispatcher, DispatcherBuilder};
pub use error::{HandlerError, MvcError, ResponseStatusError};
pub use handler::{
    Controller, CorsRegistry, ExceptionHandlerMethod, ExceptionHandlers, HandlerFn, HandlerFuture,
    HandlerInterceptor, HandlerMethod, InterceptorRegistry, MappedInterceptor,
    ResourceHandlerRegistry, WebMvcConfigurer,
};
pub use reply::{IntoReply, ModelAndView, RenderedView, Reply, ReplyBody, ViewResolver};
pub use request::{Request, Response};
pub use server::{WebServer, build_dispatcher};

pub use ultrafast_web as web;

/// Support items for `ultrafast-web-macros` generated code. Not a stable API.
#[doc(hidden)]
pub mod __private {
    pub use crate::reply::{ReplyProbe, ReplyViaInto, ReplyViaSerialize};
    pub use std::boxed::Box;
    pub use std::sync::Arc;
    pub use ultrafast_context;
    pub use ultrafast_macros::component;
    pub use validator;
}

pub use ultrafast_web_macros::{
    controller, controller_advice, delete_mapping, exception_handler, get_mapping, patch_mapping,
    post_mapping, put_mapping, request_mapping, response_status, rest_controller,
    rest_controller_advice,
};
pub use validator::Validate;
