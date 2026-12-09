//! Ports of Spring's return value handling tests through annotated controllers:
//! `HttpEntityMethodProcessorMockTests` (`ResponseEntity` / `ProblemDetail` return values),
//! `ServletInvocableHandlerMethodTests` (`@ResponseStatus`) and further
//! `ServletAnnotationControllerHandlerMethodTests` scenarios (`mvc.method.annotation`).
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod, HttpStatus, ProblemDetail, ResponseEntity};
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

fn ct(res: &Response) -> &str {
    res.headers().get_first("Content-Type").unwrap_or("")
}

// ------------------------------------------------------------ HttpEntityMethodProcessorMockTests

#[rest_controller]
pub struct EntityController;

#[rest_controller]
impl EntityController {
    /// `handle1(HttpEntity<String>)`: the body is read as a String.
    #[post_mapping("/entity")]
    fn entity(&self, #[request_body] body: String) -> String {
        format!("arg:{body}")
    }

    #[get_mapping("/ok")]
    fn ok(&self) -> ResponseEntity<String> {
        ResponseEntity::status(HttpStatus::OK).body("Foo".to_string())
    }

    #[get_mapping("/accepted")]
    fn accepted(&self) -> ResponseEntity<String> {
        ResponseEntity::status(HttpStatus::ACCEPTED).body("Body".to_string())
    }

    #[get_mapping("/header-no-body")]
    fn header_no_body(&self) -> ResponseEntity<String> {
        ResponseEntity::status(HttpStatus::ACCEPTED)
            .header("headerName", &["headerValue"])
            .build()
    }

    #[get_mapping("/header-and-body")]
    fn header_and_body(&self) -> ResponseEntity<String> {
        ResponseEntity::status(HttpStatus::ACCEPTED)
            .header("header", &["headerValue"])
            .body("body".to_string())
    }

    #[get_mapping("/wrapped")]
    fn wrapped(&self) -> ResponseEntity<ProblemDetail> {
        let mut problem = ProblemDetail::for_status_and_detail(400, "detail");
        problem.set_instance("/provided");
        ResponseEntity::status(HttpStatus::CONFLICT)
            .header("X-Test", &["kept"])
            .body(problem)
    }

    #[get_mapping("/some")]
    fn some(&self) -> ResponseEntity<String> {
        ResponseEntity::of(Some("Foo".to_owned()))
    }

    #[get_mapping("/none")]
    fn none(&self) -> ResponseEntity<String> {
        ResponseEntity::of(None)
    }

    #[get_mapping("/vary")]
    fn vary(&self) -> ResponseEntity<String> {
        ResponseEntity::ok()
            .header("Vary", &["Accept-Language", "User-Agent"])
            .body("body".to_string())
    }
}

fn entity_mvc() -> Dispatcher {
    mvc(EntityController)
}

#[test]
fn response_entity_matches_spring_mvc_oracle() {
    let mvc = entity_mvc();
    let wrapped = call(&mvc, "GET", "/wrapped", &[], "");
    let problem: serde_json::Value = serde_json::from_slice(wrapped.body()).unwrap();
    let some = call(&mvc, "GET", "/some", &[], "");
    let none = call(&mvc, "GET", "/none", &[], "");
    let observed = format!(
        "{}|{}|{}|{}|{}|{}\n{}|{}\n{}|{}\n",
        wrapped.status().value(),
        ct(&wrapped),
        wrapped.headers().get_first("X-Test").unwrap(),
        problem["status"],
        problem["detail"].as_str().unwrap(),
        problem["instance"].as_str().unwrap(),
        some.status().value(),
        some.body_text(),
        none.status().value(),
        none.body_text(),
    );
    assert_eq!(observed, include_str!("java/response_entity.stdout"));
}

#[test]
fn http_entity_method_processor_mock_tests__should_resolve_http_entity_argument() {
    let res = call(
        &entity_mvc(),
        "POST",
        "/entity",
        &[("Content-Type", "text/plain")],
        "Foo",
    );
    assert_eq!(res.body_text(), "arg:Foo", "Invalid argument");
}

#[test]
fn http_entity_method_processor_mock_tests__should_fail_resolving_when_content_type_not_supported()
{
    // A bean body without Content-Type (application/octet-stream) has no reader.
    #[derive(serde::Deserialize)]
    pub struct Bean {
        #[allow(dead_code)]
        name: String,
    }
    #[rest_controller]
    pub struct BeanEntityController;
    #[rest_controller]
    impl BeanEntityController {
        #[post_mapping("/bean")]
        fn bean(&self, #[request_body] b: Bean) -> String {
            b.name
        }
    }
    let res = call(
        &mvc(BeanEntityController),
        "POST",
        "/bean",
        &[],
        "some content",
    );
    assert_eq!(
        res.status().value(),
        415,
        "HttpMediaTypeNotSupportedException"
    );
}

#[test]
fn http_entity_method_processor_mock_tests__should_handle_return_value() {
    let res = call(&entity_mvc(), "GET", "/ok", &[("Accept", "text/plain")], "");
    assert_eq!(res.status().value(), 200);
    assert!(ct(&res).starts_with("text/plain"), "{}", ct(&res));
    assert_eq!(res.body_text(), "Foo");
}

#[test]
fn http_entity_method_processor_mock_tests__should_fail_handling_when_accept_header_illegal() {
    let res = call(&entity_mvc(), "GET", "/accepted", &[("Accept", "01")], "");
    assert_eq!(
        res.status().value(),
        406,
        "HttpMediaTypeNotAcceptableException"
    );
}

#[test]
fn http_entity_method_processor_mock_tests__should_handle_response_header_no_body() {
    let res = call(&entity_mvc(), "GET", "/header-no-body", &[], "");
    assert_eq!(res.status().value(), 202);
    assert_eq!(res.headers().get_first("headerName"), Some("headerValue"));
    assert!(res.body().is_empty());
}

#[test]
fn http_entity_method_processor_mock_tests__should_handle_response_header_and_body() {
    let res = call(&entity_mvc(), "GET", "/header-and-body", &[], "");
    assert_eq!(res.status().value(), 202);
    assert_eq!(
        res.headers().get("header").cloned(),
        Some(vec!["headerValue".to_string()])
    );
    assert!(ct(&res).starts_with("text/plain"));
    assert_eq!(res.body_text(), "body");
}

#[test]
fn http_entity_method_processor_mock_tests__vary_header() {
    let res = call(&entity_mvc(), "GET", "/vary", &[], "");
    let vary: Vec<String> = res
        .headers()
        .get("Vary")
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(vary, vec!["Accept-Language", "User-Agent"]);
}

// -------------------------------------------------------------- ServletInvocableHandlerMethodTests

#[rest_controller]
pub struct StatusHandler;

#[rest_controller]
impl StatusHandler {
    /// `@ResponseStatus(HttpStatus.BAD_REQUEST) void responseStatus()`.
    #[get_mapping("/responseStatus")]
    #[response_status(BAD_REQUEST)]
    fn response_status(&self) {}

    /// `void handle()` with a body-less 200.
    #[get_mapping("/handle")]
    fn handle(&self) {}

    /// `Object dynamicReturnValue(@RequestParam(required = false) String param)`.
    #[get_mapping("/dynamic")]
    fn dynamic(&self, #[request_param(required = false)] param: Option<String>) -> String {
        match param {
            Some(_) => "view".to_string(),
            None => "redirect".to_string(),
        }
    }
}

#[test]
fn servlet_invocable_handler_method_tests__invoke_and_handle__void_with_response_status() {
    let res = call(&mvc(StatusHandler), "GET", "/responseStatus", &[], "");
    assert_eq!(res.status().value(), 400);
    assert!(res.body().is_empty());
}

#[test]
fn servlet_invocable_handler_method_tests__invoke_and_handle__dynamic_return_value() {
    let d = mvc(StatusHandler);
    assert_eq!(call(&d, "GET", "/dynamic", &[], "").body_text(), "redirect");
    assert_eq!(
        call(&d, "GET", "/dynamic?param=value", &[], "").body_text(),
        "view"
    );
}

// -------------------------------------------------- ServletAnnotationControllerHandlerMethodTests

#[rest_controller]
pub struct RequestResponseBodyController;

#[rest_controller]
impl RequestResponseBodyController {
    #[request_mapping(value = "/something", method = PUT)]
    fn handle(&self, #[request_body] body: String) -> String {
        body
    }
}

#[test]
fn servlet_annotation_controller_handler_method_tests__response_body_wild_card_media_type() {
    let res = call(
        &mvc(RequestResponseBodyController),
        "PUT",
        "/something",
        &[
            ("Content-Type", "text/plain; charset=utf-8"),
            ("Accept", "*/*"),
        ],
        "Hello World",
    );
    assert_eq!(res.body_text(), "Hello World");
}

#[rest_controller]
#[ultrafast_webmvc::request_mapping("/myApp")]
pub struct RelativeTypeLevel;

#[rest_controller]
impl RelativeTypeLevel {
    #[request_mapping("/myHandle")]
    fn my_handle(&self) -> &'static str {
        "myView"
    }

    #[request_mapping("/*Other")]
    fn my_other_handle(&self) -> &'static str {
        "myOtherView"
    }

    #[request_mapping("/myLang")]
    fn my_lang_handle(&self) -> &'static str {
        "myLangView"
    }
}

#[test]
fn servlet_annotation_controller_handler_method_tests__relative_path_dispatching_controller() {
    let d = mvc(RelativeTypeLevel);
    assert_eq!(
        call(&d, "GET", "/myApp/myHandle", &[], "").body_text(),
        "myView"
    );
    assert_eq!(
        call(&d, "GET", "/myApp/myOther", &[], "").body_text(),
        "myOtherView"
    );
    assert_eq!(
        call(&d, "GET", "/myApp/myLang", &[], "").body_text(),
        "myLangView"
    );
}

#[derive(Debug, thiserror::Error)]
#[error("test")]
pub struct ErrorThrown;

#[rest_controller]
pub struct ControllerWithErrorThrown;

#[rest_controller]
impl ControllerWithErrorThrown {
    #[request_mapping("/foo")]
    fn handle(&self) -> Result<String, ErrorThrown> {
        Err(ErrorThrown)
    }

    #[exception_handler]
    fn handle_error(&self, err: &ErrorThrown) -> String {
        err.to_string()
    }
}

#[test]
fn servlet_annotation_controller_handler_method_tests__error_thrown_from_handler_method() {
    let res = call(&mvc(ControllerWithErrorThrown), "GET", "/foo", &[], "");
    assert_eq!(res.body_text(), "test");
}

#[rest_controller]
pub struct ChildController;

#[rest_controller]
impl ChildController {
    #[request_mapping("/doIt")]
    fn do_it(&self) {}

    #[request_mapping("/doIt")]
    fn do_it_again(&self) {}
}

#[test]
fn servlet_annotation_controller_handler_method_tests__equivalent_mappings_with_same_method_name() {
    let c = Arc::new(ChildController);
    let Err(err) = Dispatcher::builder().controller(c, Vec::new()) else {
        panic!("equivalent mappings must be rejected");
    };
    assert!(err.contains("Ambiguous mapping"), "{err}");
}

#[rest_controller]
pub struct CustomAnnotationController;

#[rest_controller]
impl CustomAnnotationController {
    #[request_mapping("/myPath.do")]
    fn my_handle(&self) {}
}

#[test]
fn servlet_annotation_controller_handler_method_tests__custom_annotation_controller() {
    let res = call(
        &mvc(CustomAnnotationController),
        "GET",
        "/myPath.do",
        &[],
        "",
    );
    assert_eq!(res.status().value(), 200, "Invalid response status code");
}
