//! Ports of Spring's `ServletAnnotationControllerHandlerMethodTests`
//! (`mvc.method.annotation`): annotated controllers dispatched in-process through
//! `Dispatcher::dispatch` (Spring: `DispatcherServlet#service` with a `MockHttpServletRequest`).
#![allow(non_snake_case)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod, ResponseEntity};
use ultrafast_webmvc::{
    Controller, Dispatcher, ExceptionHandlers, Request, Response, rest_controller,
};

fn mvc<C: Controller + ExceptionHandlers + 'static>(c: C) -> Dispatcher {
    let c = Arc::new(c);
    let local = c.clone().exception_handlers();
    Dispatcher::builder()
        .controller(c, local)
        .expect("controller registers")
        .build()
}

fn call(d: &Dispatcher, method: &str, uri: &str, headers: &[(&str, &str)], body: &str) -> Response {
    let mut h = HttpHeaders::new();
    for (k, v) in headers {
        h.add(*k, *v);
    }
    let r = Request::new(
        HttpMethod::value_of(method),
        uri,
        h,
        Bytes::from(body.to_string()),
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(r))
}

fn get(d: &Dispatcher, uri: &str) -> Response {
    call(d, "GET", uri, &[], "")
}

// ---------------------------------------------------------------------------------- controllers

#[rest_controller]
pub struct RequiredParamController;

#[rest_controller]
impl RequiredParamController {
    #[request_mapping("/myPath.do")]
    fn my_handle(
        &self,
        #[request_param(value = "id", required = true)] id: i32,
        #[request_header(value = "header", required = true)] header: String,
    ) {
        let _ = (id, header);
    }
}

#[rest_controller]
pub struct OptionalParamController;

#[rest_controller]
impl OptionalParamController {
    #[request_mapping("/myPath.do")]
    fn my_handle(
        &self,
        #[request_param(required = false)] id: Option<String>,
        #[request_param(required = false)] flag: bool,
        #[request_header(value = "header", required = false)] header: Option<String>,
    ) -> String {
        let id = id.unwrap_or_else(|| "null".into());
        let header = header.unwrap_or_else(|| "null".into());
        format!("{id}-{flag}-{header}")
    }
}

#[rest_controller]
pub struct DefaultValueParamController;

#[rest_controller]
impl DefaultValueParamController {
    #[request_mapping("/myPath.do")]
    fn my_handle(
        &self,
        #[request_param(value = "id", default_value = "foo")] id: String,
        #[request_param(value = "otherId", default_value = "")] id2: String,
        #[request_header(default_value = "bar")] header: String,
    ) -> String {
        format!("{id}-{id2}-{header}")
    }
}

#[rest_controller]
pub struct MethodNotAllowedController;

#[rest_controller]
impl MethodNotAllowedController {
    #[request_mapping(value = "/myPath.do", method = DELETE)]
    fn delete(&self) {}
    #[request_mapping(value = "/myPath.do", method = HEAD)]
    fn head(&self) {}
    #[request_mapping(value = "/myPath.do", method = OPTIONS)]
    fn options(&self) {}
    #[request_mapping(value = "/myPath.do", method = POST)]
    fn post(&self) {}
    #[request_mapping(value = "/myPath.do", method = PUT)]
    fn put(&self) {}
    #[request_mapping(value = "/myPath.do", method = TRACE)]
    fn trace(&self) {}
}

static EMPTY_CALLED: AtomicBool = AtomicBool::new(false);

#[rest_controller]
pub struct EmptyParameterListHandlerMethodController;

#[rest_controller]
impl EmptyParameterListHandlerMethodController {
    #[request_mapping("/emptyParameterListHandler")]
    fn empty_parameter_list_handler(&self) {
        EMPTY_CALLED.store(true, Ordering::SeqCst);
    }
}

#[rest_controller]
pub struct UnmappedPathController;

#[rest_controller]
impl UnmappedPathController {
    #[get_mapping]
    fn get(&self) -> &'static str {
        "get"
    }
}

#[rest_controller]
pub struct ExplicitAndEmptyPathsController;

#[rest_controller]
impl ExplicitAndEmptyPathsController {
    #[get_mapping(["/", ""])]
    fn get(&self) -> &'static str {
        "get"
    }
}

#[rest_controller]
pub struct PathOrderingController;

#[rest_controller]
impl PathOrderingController {
    #[request_mapping(value = ["/dir/myPath1.do", "/*/*.do"])]
    fn method1(&self) -> &'static str {
        "method1"
    }

    #[request_mapping("/dir/*.do")]
    fn method2(&self) -> &'static str {
        "method2"
    }
}

#[rest_controller]
pub struct RequestResponseBodyController;

#[rest_controller]
impl RequestResponseBodyController {
    #[request_mapping(value = "/something", method = PUT)]
    fn handle(&self, #[request_body] body: String) -> String {
        body
    }

    #[request_mapping(value = "/something", method = PATCH)]
    fn handle_partial_update(&self, #[request_body] content: String) -> String {
        content
    }
}

#[rest_controller]
pub struct RequestResponseBodyProducesController;

#[rest_controller]
impl RequestResponseBodyProducesController {
    #[request_mapping(value = "/something", method = PUT, produces = "text/plain")]
    fn handle(&self, #[request_body] body: String) -> String {
        body
    }
}

#[rest_controller]
pub struct ContentTypeHeadersController;

#[rest_controller]
impl ContentTypeHeadersController {
    #[request_mapping(value = "/something", headers = "content-type=application/pdf")]
    fn handle_pdf(&self) -> &'static str {
        "pdf"
    }

    #[request_mapping(value = "/something", headers = "content-type=text/*")]
    fn handle_html(&self) -> &'static str {
        "text"
    }
}

#[rest_controller]
pub struct ConsumesController;

#[rest_controller]
impl ConsumesController {
    #[request_mapping(value = "/something", consumes = "application/pdf")]
    fn handle_pdf(&self) -> &'static str {
        "pdf"
    }

    #[request_mapping(value = "/something", consumes = "text/*")]
    fn handle_html(&self) -> &'static str {
        "text"
    }
}

#[rest_controller]
pub struct NegatedContentTypeHeadersController;

#[rest_controller]
impl NegatedContentTypeHeadersController {
    #[request_mapping(value = "/something", headers = "content-type=application/pdf")]
    fn handle_pdf(&self) -> &'static str {
        "pdf"
    }

    #[request_mapping(value = "/something", headers = "content-type!=application/pdf")]
    fn handle_non_pdf(&self) -> &'static str {
        "non-pdf"
    }
}

#[rest_controller]
pub struct AcceptHeadersController;

#[rest_controller]
impl AcceptHeadersController {
    #[request_mapping(value = "/something", headers = "accept=text/html")]
    fn handle_html(&self) -> &'static str {
        "html"
    }

    #[request_mapping(value = "/something", headers = "accept=application/xml")]
    fn handle_xml(&self) -> &'static str {
        "xml"
    }
}

#[rest_controller]
pub struct AmbiguousParamsController;

#[rest_controller]
impl AmbiguousParamsController {
    #[request_mapping(value = "/test", method = GET)]
    fn no_params(&self) -> &'static str {
        "noParams"
    }

    #[request_mapping(value = "/test", params = "myParam")]
    fn param(&self, #[request_param("myParam")] my_param: i32) -> String {
        format!("myParam-{my_param}")
    }
}

#[rest_controller]
pub struct AmbiguousPathAndRequestMethodController;

#[rest_controller]
impl AmbiguousPathAndRequestMethodController {
    #[request_mapping(value = "/bug/EXISTING", method = POST)]
    fn direct_match(&self) -> &'static str {
        "Direct"
    }

    #[request_mapping(value = "/bug/{type}", method = GET)]
    fn pattern_match(&self) -> &'static str {
        "Pattern"
    }
}

#[rest_controller]
pub struct TrailingSlashController;

#[rest_controller]
impl TrailingSlashController {
    #[request_mapping(value = "/", method = GET)]
    fn root(&self) -> &'static str {
        "root"
    }

    #[request_mapping(value = "/{templatePath}/", method = GET)]
    fn template_path(&self) -> &'static str {
        "templatePath"
    }
}

#[rest_controller]
pub struct ThisWillActuallyRun;

#[rest_controller]
impl ThisWillActuallyRun {
    #[request_mapping(value = "/", method = GET)]
    fn home(&self) -> &'static str {
        "Hello World!"
    }
}

#[rest_controller]
pub struct ResponseEntityController;

#[rest_controller]
impl ResponseEntityController {
    #[get_mapping("/bar")]
    fn bar(&self) -> ResponseEntity<()> {
        ResponseEntity::not_found()
            .header("MyResponseHeader", &["MyValue"])
            .build()
    }

    #[get_mapping("/baz")]
    fn baz(&self) -> ResponseEntity<String> {
        ResponseEntity::ok()
            .header("MyResponseHeader", &["MyValue"])
            .body("body".to_string())
    }

    #[request_mapping(path = "/stores", method = HEAD)]
    fn head_resource(&self) -> ResponseEntity<()> {
        ResponseEntity::ok().header("h1", &["v1"]).build()
    }

    #[get_mapping("/stores")]
    fn get_resource(&self) -> ResponseEntity<String> {
        ResponseEntity::ok().body("body".to_string())
    }
}

#[rest_controller]
#[request_mapping("/t1")]
pub struct NoPathGetAndM2PostController;

#[rest_controller]
impl NoPathGetAndM2PostController {
    #[request_mapping(method = GET)]
    fn handle1(&self) -> &'static str {
        "handle1"
    }

    #[request_mapping(value = "/m2", method = POST)]
    fn handle2(&self) -> &'static str {
        "handle2"
    }
}

#[rest_controller]
pub struct MyRelativeMethodPathDispatchingController;

#[rest_controller]
impl MyRelativeMethodPathDispatchingController {
    #[request_mapping("*/myHandle")]
    fn my_handle(&self) -> &'static str {
        "myView"
    }

    #[request_mapping("/*/*Other")]
    fn my_other_handle(&self) -> &'static str {
        "myOtherView"
    }

    #[request_mapping("*/myLang")]
    fn my_lang_handle(&self) -> &'static str {
        "myLangView"
    }

    #[request_mapping("/*/surprise")]
    fn my_surprise_handle(&self) -> &'static str {
        "mySurpriseView"
    }
}

#[rest_controller]
pub struct ResponseBodyVoidController;

#[rest_controller]
impl ResponseBodyVoidController {
    #[request_mapping("/something")]
    fn handle(&self) {}
}

#[rest_controller]
pub struct MultipartController;

#[rest_controller]
impl MultipartController {
    #[request_mapping(value = "/stringArray", method = POST)]
    fn process_string_array(&self, #[request_param("content")] content: Vec<String>) -> String {
        content.join("-")
    }
}

// ---------------------------------------------------------------------------------------- tests

#[test]
fn servlet_annotation_controller_handler_method_tests__required_param_missing() {
    let d = mvc(RequiredParamController);
    assert_eq!(
        get(&d, "/myPath.do").status().value(),
        400,
        "Invalid response status code"
    );
}

#[test]
fn servlet_annotation_controller_handler_method_tests__type_conversion_error() {
    let d = mvc(RequiredParamController);
    assert_eq!(
        get(&d, "/myPath.do?id=foo").status().value(),
        400,
        "Invalid response status code"
    );
}

#[test]
fn servlet_annotation_controller_handler_method_tests__optional_param_present() {
    let d = mvc(OptionalParamController);
    let res = call(
        &d,
        "GET",
        "/myPath.do?id=val&flag=true",
        &[("header", "otherVal")],
        "",
    );
    assert_eq!(res.body_text(), "val-true-otherVal");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__optional_param_missing() {
    let d = mvc(OptionalParamController);
    assert_eq!(get(&d, "/myPath.do").body_text(), "null-false-null");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__default_parameters() {
    let d = mvc(DefaultValueParamController);
    assert_eq!(get(&d, "/myPath.do").body_text(), "foo--bar");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__method_not_allowed() {
    let d = mvc(MethodNotAllowedController);
    let res = get(&d, "/myPath.do");
    assert_eq!(res.status().value(), 405, "Invalid response status");
    let allow = res.headers().get_first("Allow").expect("No Allow header");
    let allowed: BTreeSet<&str> = allow.split(',').map(str::trim).collect();
    assert_eq!(allowed.len(), 6, "Invalid amount of supported methods");
    for m in ["PUT", "DELETE", "HEAD", "TRACE", "OPTIONS", "POST"] {
        assert!(allowed.contains(m), "{m} not allowed");
    }
}

#[test]
fn servlet_annotation_controller_handler_method_tests__empty_parameter_list_handle_method() {
    let d = mvc(EmptyParameterListHandlerMethodController);
    EMPTY_CALLED.store(false, Ordering::SeqCst);
    let res = get(&d, "/emptyParameterListHandler");
    assert!(EMPTY_CALLED.load(Ordering::SeqCst));
    assert!(res.body().is_empty());
}

#[test]
fn servlet_annotation_controller_handler_method_tests__unmapped_path_mapping() {
    let d = mvc(UnmappedPathController);
    assert_eq!(get(&d, "/bogus-unmapped").status().value(), 404);
    let res = get(&d, "");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "get");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__explicit_and_empty_paths_controller_mapping()
{
    let d = mvc(ExplicitAndEmptyPathsController);
    assert_eq!(get(&d, "/").body_text(), "get");
    assert_eq!(get(&d, "").body_text(), "get");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__path_ordering() {
    let d = mvc(PathOrderingController);
    assert_eq!(get(&d, "/dir/myPath1.do").body_text(), "method1");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__request_body_response_body() {
    let d = mvc(RequestResponseBodyController);
    let res = call(
        &d,
        "PUT",
        "/something",
        &[
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Accept", "text/*, */*"),
        ],
        "Hello World",
    );
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "Hello World");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__http_patch() {
    let d = mvc(RequestResponseBodyController);
    let res = call(
        &d,
        "PATCH",
        "/something",
        &[
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Accept", "text/*, */*"),
        ],
        "Hello world!",
    );
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "Hello world!");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__response_body_no_acceptable_media_type() {
    let d = mvc(RequestResponseBodyProducesController);
    let res = call(
        &d,
        "PUT",
        "/something",
        &[
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Accept", "application/pdf, application/msword"),
        ],
        "Hello World",
    );
    assert_eq!(res.status().value(), 406);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__response_body_no_accept_header() {
    let d = mvc(RequestResponseBodyController);
    let res = call(
        &d,
        "PUT",
        "/something",
        &[("Content-Type", "text/plain; charset=utf-8")],
        "Hello World",
    );
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "Hello World");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__response_body_void() {
    let d = mvc(ResponseBodyVoidController);
    let res = call(&d, "GET", "/something", &[("Accept", "text/*, */*")], "");
    assert_eq!(res.status().value(), 200);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__content_type_headers() {
    let d = mvc(ContentTypeHeadersController);
    let ct = |c: &str| call(&d, "POST", "/something", &[("Content-Type", c)], "");
    assert_eq!(ct("application/pdf").body_text(), "pdf");
    assert_eq!(ct("text/html").body_text(), "text");
    assert_eq!(ct("application/xml").status().value(), 415);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__consumes() {
    let d = mvc(ConsumesController);
    let ct = |c: &str| call(&d, "POST", "/something", &[("Content-Type", c)], "");
    assert_eq!(ct("application/pdf").body_text(), "pdf");
    assert_eq!(ct("text/html").body_text(), "text");
    assert_eq!(ct("application/xml").status().value(), 415);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__negated_content_type_headers() {
    let d = mvc(NegatedContentTypeHeadersController);
    let ct = |c: &str| call(&d, "POST", "/something", &[("Content-Type", c)], "");
    assert_eq!(ct("application/pdf").body_text(), "pdf");
    assert_eq!(ct("text/html").body_text(), "non-pdf");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__accept_headers() {
    let d = mvc(AcceptHeadersController);
    let acc = |a: &str| call(&d, "GET", "/something", &[("Accept", a)], "");
    assert_eq!(acc("text/html").body_text(), "html");
    assert_eq!(acc("application/xml").body_text(), "xml");
    assert_eq!(acc("application/xml, text/html").body_text(), "xml");
    assert_eq!(acc("text/html;q=0.9, application/xml").body_text(), "xml");
    assert_eq!(acc("application/msword").status().value(), 406);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__ambiguous_params() {
    let d = mvc(AmbiguousParamsController);
    assert_eq!(get(&d, "/test").body_text(), "noParams");
    assert_eq!(get(&d, "/test?myParam=42").body_text(), "myParam-42");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__ambiguous_path_and_request_method() {
    let d = mvc(AmbiguousPathAndRequestMethodController);
    let res = get(&d, "/bug/EXISTING");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "Pattern");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__trailing_slash() {
    let d = mvc(TrailingSlashController);
    assert_eq!(get(&d, "/foo/").body_text(), "templatePath");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__rest_controller() {
    let d = mvc(ThisWillActuallyRun);
    assert_eq!(get(&d, "/").body_text(), "Hello World!");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__http_head() {
    let d = mvc(ResponseEntityController);
    let res = call(&d, "HEAD", "/baz", &[], "");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.headers().get_first("MyResponseHeader"), Some("MyValue"));
    assert_eq!(res.headers().get_first("Content-Length"), Some("4"));
    assert!(res.body().is_empty());

    let res = get(&d, "/baz");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.headers().get_first("MyResponseHeader"), Some("MyValue"));
    assert_eq!(res.body().len(), 4);
    assert_eq!(res.body_text(), "body");
}

#[test]
fn servlet_annotation_controller_handler_method_tests__http_head_explicit() {
    let d = mvc(ResponseEntityController);
    let res = call(&d, "HEAD", "/stores", &[], "");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.headers().get_first("h1"), Some("v1"));
}

#[test]
fn servlet_annotation_controller_handler_method_tests__http_options() {
    let d = mvc(ResponseEntityController);
    let res = call(&d, "OPTIONS", "/baz", &[], "");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.headers().get_first("Allow"), Some("GET,HEAD,OPTIONS"));
    assert!(res.body().is_empty());
}

#[test]
fn servlet_annotation_controller_handler_method_tests__match_without_method_level_path() {
    let d = mvc(NoPathGetAndM2PostController);
    assert_eq!(get(&d, "/t1/m2").status().value(), 405);
}

#[test]
fn servlet_annotation_controller_handler_method_tests__relative_method_path_dispatching_controller()
{
    let d = mvc(MyRelativeMethodPathDispatchingController);
    assert_eq!(get(&d, "/myApp/myHandle").body_text(), "myView");
    assert_eq!(get(&d, "/yourApp/myOther").body_text(), "myOtherView");
    assert_eq!(get(&d, "/hisApp/myLang").body_text(), "myLangView");
    assert_eq!(
        get(&d, "/herApp/surprise.do").status().value(),
        404,
        "Suffixes pattern matching is not supported"
    );
}

#[test]
fn servlet_annotation_controller_handler_method_tests__regular_parameter_as_string_array() {
    let d = mvc(MultipartController);
    let res = call(&d, "POST", "/stringArray?content=Juergen", &[], "");
    assert_eq!(res.body_text(), "Juergen");
}
