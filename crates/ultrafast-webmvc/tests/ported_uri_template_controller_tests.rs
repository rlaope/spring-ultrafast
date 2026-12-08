//! Ports of Spring's `UriTemplateServletAnnotationControllerHandlerMethodTests`
//! (`mvc.method.annotation`): `@RequestMapping` URI templates on annotated controllers,
//! dispatched in-process through `Dispatcher::dispatch`.
#![allow(non_snake_case)]

use std::sync::Arc;

use bytes::Bytes;
use ultrafast_web::{HttpHeaders, HttpMethod};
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

fn call(d: &Dispatcher, method: &str, uri: &str) -> Response {
    let r = Request::new(
        HttpMethod::value_of(method),
        uri,
        HttpHeaders::new(),
        Bytes::new(),
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(d.dispatch(r))
}

// ---------------------------------------------------------------------------------- controllers

#[rest_controller]
pub struct MultipleUriTemplateController;

#[rest_controller]
impl MultipleUriTemplateController {
    #[request_mapping("/data")]
    fn handle_with_literal_mapping(&self) -> &'static str {
        "test"
    }
}

#[rest_controller]
#[request_mapping("/hotels/{hotel}")]
pub struct RelativePathUriTemplateController;

#[rest_controller]
impl RelativePathUriTemplateController {
    #[request_mapping("bookings/{booking}")]
    fn handle(&self, #[path_variable] hotel: String, #[path_variable] booking: i32) -> String {
        format!("test-{hotel}-{booking}")
    }
}

#[rest_controller]
#[request_mapping("/hotels")]
pub struct AmbiguousUriTemplateController;

#[rest_controller]
impl AmbiguousUriTemplateController {
    #[request_mapping("/{hotel}")]
    fn handle_vars(&self, #[path_variable] hotel: String) -> &'static str {
        let _ = hotel;
        "variables"
    }

    #[request_mapping("/new")]
    fn handle_specific(&self) -> &'static str {
        "specific"
    }

    #[request_mapping("/*")]
    fn handle_wild_card(&self) -> &'static str {
        "wildcard"
    }
}

#[rest_controller]
pub struct SimpleRootController;

#[rest_controller]
impl SimpleRootController {
    #[request_mapping("/{root}")]
    fn handle(&self, #[path_variable] root: i32) -> String {
        format!("test-{root}")
    }
}

#[rest_controller]
#[request_mapping("/hotels/*")]
pub struct ExplicitSubPathController;

#[rest_controller]
impl ExplicitSubPathController {
    #[request_mapping("{hotel}")]
    fn handle_hotel(&self, #[path_variable] hotel: String) -> String {
        format!("test-{hotel}")
    }
}

#[rest_controller]
#[request_mapping("hotels")]
pub struct ImplicitSubPathController;

#[rest_controller]
impl ImplicitSubPathController {
    #[request_mapping("{hotel}")]
    fn handle_hotel(&self, #[path_variable] hotel: String) -> String {
        format!("test-{hotel}")
    }
}

#[rest_controller]
#[request_mapping("hotels")]
pub struct CrudController;

#[rest_controller]
impl CrudController {
    #[request_mapping(method = GET)]
    fn list(&self) -> &'static str {
        "list"
    }

    #[request_mapping(method = POST)]
    fn create(&self) -> &'static str {
        "create"
    }

    #[request_mapping(value = "/{hotel}", method = GET)]
    fn show(&self, #[path_variable] hotel: String) -> String {
        format!("show-{hotel}")
    }

    #[request_mapping(value = "{hotel}", method = PUT)]
    fn create_or_update(&self, #[path_variable] hotel: String) -> String {
        format!("createOrUpdate-{hotel}")
    }

    #[request_mapping(value = "{hotel}", method = DELETE)]
    fn remove(&self, #[path_variable] hotel: String) -> String {
        format!("remove-{hotel}")
    }
}

#[rest_controller]
#[request_mapping("/hotels")]
pub struct MethodNotAllowedController;

#[rest_controller]
impl MethodNotAllowedController {
    #[request_mapping(method = GET)]
    fn list(&self) {}

    #[request_mapping(method = GET, value = "{hotelId}")]
    fn show(&self, #[path_variable(name = "hotelId")] hotel_id: i64) {
        let _ = hotel_id;
    }

    #[request_mapping(method = PUT, value = "{hotelId}")]
    fn create_or_update(&self, #[path_variable(name = "hotelId")] hotel_id: i64) {
        let _ = hotel_id;
    }

    #[request_mapping(method = DELETE, value = "/{hotelId}")]
    fn remove(&self, #[path_variable(name = "hotelId")] hotel_id: i64) {
        let _ = hotel_id;
    }
}

#[rest_controller]
#[request_mapping("/category")]
pub struct MultiPathController;

#[rest_controller]
impl MultiPathController {
    #[request_mapping(value = ["/{category}/page/{page}", "/*/{category}/page/{page}"])]
    fn category_page(
        &self,
        #[path_variable] category: String,
        #[path_variable] page: i32,
    ) -> String {
        format!("handle1-category-{category}page-{page}")
    }

    #[request_mapping(value = ["/{category}", "/*/{category}"])]
    fn category(&self, #[path_variable] category: String) -> String {
        format!("handle2-category-{category}")
    }

    #[request_mapping(value = [""])]
    fn category_root(&self) -> &'static str {
        "handle3"
    }

    #[request_mapping(value = ["/page/{page}"])]
    fn page(&self, #[path_variable] page: i32) -> String {
        format!("handle4-page-{page}")
    }
}

#[rest_controller]
#[request_mapping("/*/menu/")]
pub struct MenuTreeController;

#[rest_controller]
impl MenuTreeController {
    #[request_mapping("type/{var}")]
    fn get_first_level_function_nodes(&self, #[path_variable("var")] v: String) -> String {
        v
    }
}

#[rest_controller]
#[request_mapping("/test")]
pub struct VariableNamesController;

#[rest_controller]
impl VariableNamesController {
    #[request_mapping(value = "/{foo}", method = GET)]
    fn foo(&self, #[path_variable("foo")] value: String) -> String {
        format!("foo-{value}")
    }

    #[request_mapping(value = "/{bar}", method = DELETE)]
    fn bar(&self, #[path_variable("bar")] value: String) -> String {
        format!("bar-{value}")
    }
}

#[rest_controller]
pub struct Spr6978Controller;

#[rest_controller]
impl Spr6978Controller {
    #[request_mapping(value = "/{type}/{id}", method = GET)]
    fn load_entity(&self, #[path_variable("type")] ty: String, #[path_variable] id: i64) -> String {
        format!("loadEntity:{ty}:{id}")
    }

    #[request_mapping(value = "/module/{id}", method = GET)]
    fn load_module(&self, #[path_variable] id: i64) -> String {
        format!("loadModule:{id}")
    }

    #[request_mapping(value = "/{type}/{id}", method = POST)]
    fn publish(&self, #[path_variable("type")] ty: String, #[path_variable] id: i64) -> String {
        format!("publish:{ty}:{id}")
    }
}

// ---------------------------------------------------------------------------------------- tests

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__literal_mapping_with_path_params()
 {
    let d = mvc(MultipleUriTemplateController);
    let res = call(&d, "GET", "/data");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "test");

    let res = call(&d, "GET", "/data;jsessionid=123");
    assert_eq!(res.status().value(), 200);
    assert_eq!(res.body_text(), "test");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__ambiguous() {
    let d = mvc(AmbiguousUriTemplateController);
    assert_eq!(call(&d, "GET", "/hotels/new").body_text(), "specific");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__relative() {
    let d = mvc(RelativePathUriTemplateController);
    assert_eq!(
        call(&d, "GET", "/hotels/42/bookings/21").body_text(),
        "test-42-21"
    );
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__type_conversion_error() {
    let d = mvc(SimpleRootController);
    assert_eq!(call(&d, "GET", "/foo.xml").status().value(), 400);
    assert_eq!(call(&d, "GET", "/42").body_text(), "test-42");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__explicit_sub_path() {
    let d = mvc(ExplicitSubPathController);
    assert_eq!(call(&d, "GET", "/hotels/42").body_text(), "test-42");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__implicit_sub_path() {
    let d = mvc(ImplicitSubPathController);
    assert_eq!(call(&d, "GET", "/hotels/42").body_text(), "test-42");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__crud() {
    let d = mvc(CrudController);
    assert_eq!(call(&d, "GET", "/hotels").body_text(), "list");
    assert_eq!(call(&d, "POST", "/hotels").body_text(), "create");
    assert_eq!(call(&d, "GET", "/hotels/42").body_text(), "show-42");
    assert_eq!(
        call(&d, "PUT", "/hotels/42").body_text(),
        "createOrUpdate-42"
    );
    assert_eq!(call(&d, "DELETE", "/hotels/42").body_text(), "remove-42");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__method_not_supported() {
    let d = mvc(MethodNotAllowedController);
    assert_eq!(call(&d, "GET", "/hotels/1").status().value(), 200);
    assert_eq!(call(&d, "POST", "/hotels/1").status().value(), 405);
    assert_eq!(call(&d, "GET", "/hotels").status().value(), 200);
    assert_eq!(call(&d, "POST", "/hotels").status().value(), 405);
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__multi_paths() {
    let d = mvc(MultiPathController);
    assert_eq!(
        call(&d, "GET", "/category/page/5").body_text(),
        "handle4-page-5"
    );
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__menu_tree() {
    let d = mvc(MenuTreeController);
    assert_eq!(call(&d, "GET", "/book/menu/type/M5").body_text(), "M5");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__variable_names() {
    let d = mvc(VariableNamesController);
    assert_eq!(call(&d, "GET", "/test/foo").body_text(), "foo-foo");
    assert_eq!(call(&d, "DELETE", "/test/bar").body_text(), "bar-bar");
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__variable_names_with_url_extension()
 {
    let d = mvc(VariableNamesController);
    assert_eq!(
        call(&d, "GET", "/test/foo.json").body_text(),
        "foo-foo.json"
    );
}

#[test]
fn uri_template_servlet_annotation_controller_handler_method_tests__do_it() {
    let d = mvc(Spr6978Controller);
    assert_eq!(
        call(&d, "GET", "/foo/100").body_text(),
        "loadEntity:foo:100"
    );
    assert_eq!(call(&d, "POST", "/foo/100").body_text(), "publish:foo:100");
    assert_eq!(call(&d, "GET", "/module/100").body_text(), "loadModule:100");
    assert_eq!(
        call(&d, "POST", "/module/100").body_text(),
        "publish:module:100"
    );
}
