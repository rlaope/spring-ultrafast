//! Ports of Spring's exception resolution tests: `DefaultHandlerExceptionResolverTests`
//! (`mvc.support`), `ResponseEntityExceptionHandlerTests` and
//! `ExceptionHandlerExceptionResolverTests` (`mvc.method.annotation`).
//!
//! Spring resolves a framework exception into a status, headers and an `ErrorResponse` body;
//! ultrafast does it for `MvcError` in the dispatcher's default error handling. Each test makes a
//! handler fail with the error and checks the response the dispatcher writes.
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod, MediaType, ProblemDetail};
use ultrafast_webmvc::handler::ExceptionHandlerMethod;
use ultrafast_webmvc::{
    Controller, Dispatcher, DispatcherBuilder, ExceptionHandlers, HandlerError, HandlerFuture,
    HandlerMethod, Invocation, ModelAndView, MvcError, RenderedView, Reply, Request,
    RequestMappingInfo, Response, ViewResolver, rest_controller, rest_controller_advice,
};

fn block<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn request(method: &str, uri: &str) -> Request {
    Request::new(
        HttpMethod::value_of(method),
        uri,
        HttpHeaders::new(),
        Bytes::new(),
    )
}

/// A dispatcher whose only route (any method, `/`) fails with `err()`.
fn failing(err: fn() -> HandlerError) -> DispatcherBuilder {
    let handler = HandlerMethod {
        name: "handle".to_string(),
        mapping: RequestMappingInfo::paths(&["/"]).build().unwrap(),
        response_status: None,
        invoke: Arc::new(move |_inv: Invocation| -> HandlerFuture {
            Box::pin(async move { Err(err()) })
        }),
    };
    Dispatcher::builder().route(RequestMappingInfo::paths(&["/"]).build().unwrap(), handler)
}

fn resolve(err: fn() -> HandlerError) -> Response {
    resolve_with(err, "GET")
}

fn resolve_with(err: fn() -> HandlerError, method: &str) -> Response {
    block(failing(err).build().dispatch(request(method, "/")))
}

fn problem(res: &Response) -> ProblemDetail {
    serde_json::from_slice(res.body()).expect("problem detail body")
}

fn mt(s: &str) -> MediaType {
    MediaType::parse_media_type(s).unwrap()
}

// ---------------------------------------------------------- DefaultHandlerExceptionResolverTests

#[test]
fn default_handler_exception_resolver_tests__handle_http_media_type_not_supported() {
    let res = resolve(|| {
        MvcError::MediaTypeNotSupported {
            content_type: Some("text/plain".into()),
            supported: vec![mt("application/pdf")],
            method: HttpMethod::GET,
        }
        .into()
    });
    assert_eq!(res.status().value(), 415, "Invalid status code");
    assert_eq!(
        res.headers().get_first("Accept"),
        Some("application/pdf"),
        "Invalid Accept header"
    );
}

#[test]
fn default_handler_exception_resolver_tests__patch_http_media_type_not_supported() {
    let res = resolve_with(
        || {
            MvcError::MediaTypeNotSupported {
                content_type: Some("text/plain".into()),
                supported: vec![mt("application/pdf")],
                method: HttpMethod::PATCH,
            }
            .into()
        },
        "PATCH",
    );
    assert_eq!(res.status().value(), 415, "Invalid status code");
    assert_eq!(
        res.headers().get_first("Accept-Patch"),
        Some("application/pdf"),
        "Invalid Accept header"
    );
}

#[test]
fn default_handler_exception_resolver_tests__handle_missing_path_variable() {
    let res = resolve(|| MvcError::MissingPathVariable("foo".into()).into());
    assert_eq!(res.status().value(), 500, "Invalid status code");
    assert_eq!(
        problem(&res).get_detail(),
        Some("Required path variable 'foo' is not present.")
    );
}

#[test]
fn default_handler_exception_resolver_tests__handle_missing_servlet_request_parameter() {
    let res = resolve(|| MvcError::MissingParameter("foo".into()).into());
    assert_eq!(res.status().value(), 400, "Invalid status code");
    assert_eq!(
        problem(&res).get_detail(),
        Some("Required parameter 'foo' is not present.")
    );
}

#[test]
fn default_handler_exception_resolver_tests__handle_servlet_request_binding_exception() {
    // MissingRequestHeaderException / MissingRequestCookieException are the
    // ServletRequestBindingException subtypes ultrafast raises.
    for err in [
        (|| MvcError::MissingHeader("X".into()).into()) as fn() -> HandlerError,
        || MvcError::MissingCookie("c".into()).into(),
    ] {
        assert_eq!(resolve(err).status().value(), 400, "Invalid status code");
    }
}

#[test]
fn default_handler_exception_resolver_tests__handle_type_mismatch() {
    let res = resolve(|| {
        MvcError::TypeMismatch {
            name: "foo".into(),
            value: "bar".into(),
        }
        .into()
    });
    assert_eq!(res.status().value(), 400, "Invalid status code");
}

#[test]
fn default_handler_exception_resolver_tests__handle_http_message_not_readable() {
    let res = resolve(|| MvcError::NotReadable("foo".into()).into());
    assert_eq!(res.status().value(), 400, "Invalid status code");
}

#[test]
fn default_handler_exception_resolver_tests__handle_http_message_not_writable() {
    let res = resolve(|| MvcError::NotWritable("foo".into()).into());
    assert_eq!(res.status().value(), 500, "Invalid status code");
}

#[test]
fn default_handler_exception_resolver_tests__handle_method_argument_not_valid() {
    let res = resolve(|| MvcError::NotValid(vec!["name: invalid".into()]).into());
    assert_eq!(res.status().value(), 400, "Invalid status code");
}

#[test]
fn default_handler_exception_resolver_tests__handle_no_resource_found_exception() {
    let res = resolve(|| {
        MvcError::NoResourceFound {
            method: HttpMethod::GET,
            uri: "/context/resource".into(),
            path: "/resource".into(),
        }
        .into()
    });
    assert_eq!(res.status().value(), 404, "Invalid status code");
}

// ----------------------------------------------------------- ResponseEntityExceptionHandlerTests

#[test]
fn response_entity_exception_handler_tests__http_media_type_not_supported() {
    let res = resolve(|| {
        MvcError::MediaTypeNotSupported {
            content_type: Some("application/json".into()),
            supported: vec![mt("application/atom+xml"), mt("application/xml")],
            method: HttpMethod::GET,
        }
        .into()
    });
    assert_eq!(res.status().value(), 415);
    assert_eq!(
        res.headers().get_first(HttpHeaders::ACCEPT),
        Some("application/atom+xml, application/xml")
    );
    assert!(res.headers().get_first("Accept-Patch").is_none());
}

#[test]
fn response_entity_exception_handler_tests__patch_http_media_type_not_supported() {
    let res = resolve_with(
        || {
            MvcError::MediaTypeNotSupported {
                content_type: Some("application/json".into()),
                supported: vec![mt("application/atom+xml"), mt("application/xml")],
                method: HttpMethod::PATCH,
            }
            .into()
        },
        "PATCH",
    );
    assert_eq!(
        res.headers().get_first(HttpHeaders::ACCEPT),
        Some("application/atom+xml, application/xml")
    );
    assert_eq!(
        res.headers().get_first("Accept-Patch"),
        Some("application/atom+xml, application/xml")
    );
}

#[test]
fn response_entity_exception_handler_tests__http_media_type_not_acceptable() {
    let res = resolve(|| MvcError::NotAcceptable { supported: vec![] }.into());
    assert_eq!(res.status().value(), 406);
    assert_eq!(problem(&res).get_status(), 406);
}

#[test]
fn response_entity_exception_handler_tests__missing_path_variable() {
    let res = resolve(|| MvcError::MissingPathVariable("param".into()).into());
    assert_eq!(res.status().value(), 500);
    assert_eq!(problem(&res).get_status(), 500);
}

#[test]
fn response_entity_exception_handler_tests__missing_servlet_request_parameter() {
    let res = resolve(|| MvcError::MissingParameter("param".into()).into());
    assert_eq!(res.status().value(), 400);
    assert_eq!(problem(&res).get_status(), 400);
}

#[test]
fn response_entity_exception_handler_tests__servlet_request_binding_exception() {
    let res = resolve(|| MvcError::MissingHeader("message".into()).into());
    assert_eq!(res.status().value(), 400);
    assert_eq!(problem(&res).get_status(), 400);
}

#[test]
fn response_entity_exception_handler_tests__type_mismatch() {
    let res = resolve(|| {
        MvcError::TypeMismatch {
            name: "foo".into(),
            value: "x".into(),
        }
        .into()
    });
    assert_eq!(res.status().value(), 400);
    assert_eq!(problem(&res).get_status(), 400);
}

#[test]
fn response_entity_exception_handler_tests__http_message_not_readable() {
    let res = resolve(|| MvcError::NotReadable("message".into()).into());
    assert_eq!(res.status().value(), 400);
    assert_eq!(problem(&res).get_status(), 400);
}

#[test]
fn response_entity_exception_handler_tests__http_message_not_writable() {
    let res = resolve(|| MvcError::NotWritable(String::new()).into());
    assert_eq!(res.status().value(), 500);
    assert_eq!(problem(&res).get_status(), 500);
}

#[test]
fn response_entity_exception_handler_tests__method_argument_not_valid() {
    let res = resolve(|| MvcError::NotValid(vec![]).into());
    assert_eq!(res.status().value(), 400);
    assert_eq!(problem(&res).get_status(), 400);
}

#[test]
fn response_entity_exception_handler_tests__no_resource_found_exception() {
    let res = resolve(|| {
        MvcError::NoResourceFound {
            method: HttpMethod::GET,
            uri: "/context/resource".into(),
            path: "/resource".into(),
        }
        .into()
    });
    assert_eq!(res.status().value(), 404);
    assert_eq!(problem(&res).get_status(), 404);
}

/// Spring's `ApplicationExceptionHandler`: overrides the handling of
/// `ServletRequestBindingException` with a body and a header.
struct ApplicationExceptionHandler;

impl ExceptionHandlers for ApplicationExceptionHandler {
    fn exception_handlers(self: Arc<Self>) -> Vec<ExceptionHandlerMethod> {
        vec![ExceptionHandlerMethod {
            name: "ApplicationExceptionHandler::handleServletRequestBindingException".into(),
            response_status: None,
            handle: Arc::new(
                |e: &HandlerError, _r: &Request| match e.downcast_ref::<MvcError>() {
                    Some(MvcError::MissingHeader(_) | MvcError::MissingCookie(_)) => {
                        Some(Ok(Reply::value("error content".to_string())
                            .with_status(400u16)
                            .with_header("someHeader", "someHeaderValue")))
                    }
                    _ => None,
                },
            ),
        }]
    }
}

#[test]
fn response_entity_exception_handler_tests__controller_advice() {
    let d = failing(|| MvcError::MissingHeader("message".into()).into())
        .advice(Arc::new(ApplicationExceptionHandler))
        .build();
    let res = block(d.dispatch(request("GET", "/")));
    assert_eq!(res.status().value(), 400);
    assert_eq!(res.body_text(), "error content");
    assert_eq!(
        res.headers().get_first("someHeader"),
        Some("someHeaderValue")
    );
}

#[test]
fn response_entity_exception_handler_tests__controller_advice_within_dispatcher_servlet() {
    let d = failing(|| MvcError::MissingCookie("message".into()).into())
        .advice(Arc::new(ApplicationExceptionHandler))
        .build();
    let res = block(d.dispatch(request("GET", "/")));
    assert_eq!(res.status().value(), 400);
    assert_eq!(res.body_text(), "error content");
    assert_eq!(
        res.headers().get_first("someHeader"),
        Some("someHeaderValue")
    );
    // Other MVC errors still get the default handling.
    let d = failing(|| MvcError::MissingParameter("p".into()).into())
        .advice(Arc::new(ApplicationExceptionHandler))
        .build();
    let res = block(d.dispatch(request("GET", "/")));
    assert_eq!(res.status().value(), 400);
    assert!(res.headers().get_first("someHeader").is_none());
}

// --------------------------------------------------------- ExceptionHandlerExceptionResolverTests

/// Java exception stand-ins. `Wrapped` is `new Exception(cause)`.
macro_rules! java_error {
    ($name:ident) => {
        #[derive(Debug)]
        pub struct $name;
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }
        impl std::error::Error for $name {}
    };
}

java_error!(IllegalArgumentException);
java_error!(IllegalStateException);
java_error!(IllegalAccessException);
java_error!(NullPointerException);
java_error!(IOException);

#[derive(Debug)]
pub struct AssertionError(&'static str);

impl std::fmt::Display for AssertionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "java.lang.AssertionError: {}", self.0)
    }
}
impl std::error::Error for AssertionError {}

#[derive(Debug)]
pub struct Wrapped(&'static str, HandlerError);

impl std::fmt::Display for Wrapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Wrapped {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.1.as_ref())
    }
}

fn wrap(cause: impl std::error::Error + Send + Sync + 'static) -> Wrapped {
    Wrapped("java.lang.Exception", Box::new(cause))
}

#[rest_controller]
pub struct ResponseBodyController;

#[rest_controller]
impl ResponseBodyController {
    #[get_mapping("/iae")]
    fn iae(&self) -> Result<String, IllegalArgumentException> {
        Err(IllegalArgumentException)
    }

    #[get_mapping("/iae2")]
    fn iae_level2(&self) -> Result<String, Wrapped> {
        Err(wrap(wrap(IllegalArgumentException)))
    }

    #[get_mapping("/ise")]
    fn ise(&self) -> Result<String, IllegalStateException> {
        Err(IllegalStateException)
    }

    #[get_mapping("/ise2")]
    fn ise_level2(&self) -> Result<String, Wrapped> {
        Err(wrap(wrap(IllegalStateException)))
    }

    #[get_mapping("/iacc")]
    fn iacc(&self) -> Result<String, IllegalAccessException> {
        Err(IllegalAccessException)
    }

    #[get_mapping("/assert")]
    fn assertion(&self) -> Result<String, Wrapped> {
        Err(Wrapped(
            "jakarta.servlet.ServletException: Handler dispatch failed",
            Box::new(AssertionError("argh")),
        ))
    }

    #[get_mapping("/assert-root")]
    fn assertion_root(&self) -> Result<String, Wrapped> {
        Err(wrap(Wrapped(
            "org.springframework.beans.FatalBeanException: wrapped",
            Box::new(AssertionError("argh")),
        )))
    }

    #[exception_handler]
    fn handle_exception(&self, _ex: &IllegalArgumentException) -> String {
        "IllegalArgumentException".to_string()
    }
}

#[rest_controller]
pub struct IOExceptionController;

#[rest_controller]
impl IOExceptionController {
    #[get_mapping("/npe")]
    fn handle(&self) -> Result<String, NullPointerException> {
        Err(NullPointerException)
    }

    #[exception_handler(IOException)]
    fn handle_exception(&self, _e: &IOException) -> String {
        "handled".to_string()
    }
}

#[rest_controller]
pub struct ModelAndViewController;

#[rest_controller]
impl ModelAndViewController {
    #[get_mapping("/mav")]
    fn handle(&self) -> Result<String, IllegalArgumentException> {
        Err(IllegalArgumentException)
    }

    #[exception_handler]
    fn handle_exception(&self, ex: &IllegalArgumentException) -> ModelAndView {
        let _ = ex;
        ModelAndView::new("errorView").add_object("detail", "Bad argument")
    }
}

/// `@RestControllerAdvice @Order(1)`.
#[rest_controller_advice]
pub struct TestExceptionResolver;

#[rest_controller_advice]
impl TestExceptionResolver {
    #[exception_handler]
    fn handle_exception(&self, _ex: &IllegalStateException) -> String {
        "TestExceptionResolver: IllegalStateException".to_string()
    }

    #[exception_handler(AssertionError)]
    fn handle_assertion_error(&self, err: &AssertionError) -> String {
        err.to_string()
    }
}

/// `@RestControllerAdvice @Order(2)`.
#[rest_controller_advice]
pub struct AnotherTestExceptionResolver;

#[rest_controller_advice]
impl AnotherTestExceptionResolver {
    #[exception_handler(IllegalStateException, IllegalAccessException)]
    fn handle_exception(&self, err: &HandlerError) -> String {
        let name = if ultrafast_webmvc::error::find_cause::<IllegalStateException>(err).is_some() {
            "IllegalStateException"
        } else {
            "IllegalAccessException"
        };
        format!("AnotherTestExceptionResolver: {name}")
    }
}

/// Renders `view:<name>` plus the model as JSON.
struct EchoViewResolver;

impl ViewResolver for EchoViewResolver {
    fn render(
        &self,
        mav: &ModelAndView,
        _req: &Request,
    ) -> Option<Result<RenderedView, HandlerError>> {
        Some(Ok(RenderedView {
            body: Bytes::from(format!(
                "view:{} {}",
                mav.view_name,
                serde_json::Value::Object(mav.model.clone())
            )),
            content_type: MediaType::parse_media_type("text/html").unwrap(),
        }))
    }
}

fn controller<C: Controller + ExceptionHandlers + 'static>(c: C) -> DispatcherBuilder {
    let c = Arc::new(c);
    let local = c.clone().exception_handlers();
    Dispatcher::builder()
        .controller(c, local)
        .expect("controller registers")
}

/// `MyConfig`: the two ordered global advices.
fn with_my_config(b: DispatcherBuilder) -> Dispatcher {
    b.advice(Arc::new(TestExceptionResolver))
        .advice(Arc::new(AnotherTestExceptionResolver))
        .build()
}

fn get(d: &Dispatcher, uri: &str) -> Response {
    block(d.dispatch(request("GET", uri)))
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_no_exception_handler_for_exception() {
    let d = controller(IOExceptionController).build();
    let res = get(&d, "/npe");
    assert_eq!(
        res.status().value(),
        500,
        "NPE should not have been handled"
    );
    assert_ne!(res.body_text(), "handled");
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_model_and_view() {
    let d = controller(ModelAndViewController)
        .view_resolver(Arc::new(EchoViewResolver))
        .build();
    assert_eq!(
        get(&d, "/mav").body_text(),
        r#"view:errorView {"detail":"Bad argument"}"#
    );
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_response_body() {
    let d = controller(ResponseBodyController).build();
    let res = get(&d, "/iae");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "IllegalArgumentException");
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_response_body_matching_cause_level2()
 {
    let d = controller(ResponseBodyController).build();
    assert_eq!(get(&d, "/iae2").body_text(), "IllegalArgumentException");
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_global_handler() {
    let d = with_my_config(controller(ResponseBodyController));
    assert_eq!(
        get(&d, "/iacc").body_text(),
        "AnotherTestExceptionResolver: IllegalAccessException"
    );
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_global_handler_ordered() {
    let d = with_my_config(controller(ResponseBodyController));
    assert_eq!(
        get(&d, "/ise").body_text(),
        "TestExceptionResolver: IllegalStateException"
    );
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_global_handler_ordered_matching_cause_level2()
 {
    let d = with_my_config(controller(ResponseBodyController));
    assert_eq!(
        get(&d, "/ise2").body_text(),
        "TestExceptionResolver: IllegalStateException"
    );
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_with_assertion_error() {
    let d = with_my_config(controller(ResponseBodyController));
    assert_eq!(
        get(&d, "/assert").body_text(),
        "java.lang.AssertionError: argh"
    );
}

#[test]
fn exception_handler_exception_resolver_tests__resolve_exception_with_assertion_error_as_root_cause()
 {
    let d = with_my_config(controller(ResponseBodyController));
    assert_eq!(
        get(&d, "/assert-root").body_text(),
        "java.lang.AssertionError: argh"
    );
}
