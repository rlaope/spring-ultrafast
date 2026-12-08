//! Ports of Spring's `RequestMappingHandlerMappingTests` (`mvc.method.annotation`): the
//! `RequestMappingInfo` built for `@GetMapping`-style annotated methods, combined with the
//! type-level `@RequestMapping` (Spring: `getMappingForMethod`).
#![allow(non_snake_case)]

use std::sync::Arc;

use ultrafast_web::{HttpMethod, MediaType};
use ultrafast_webmvc::{Controller, RequestMappingInfo, rest_controller};

#[derive(Debug, Default, serde::Deserialize)]
pub struct Foo {}

/// Spring's `ComposedAnnotationController` (type-level `consumes = application/json`).
#[rest_controller]
#[ultrafast_webmvc::request_mapping(consumes = "application/json")]
pub struct ComposedAnnotationController;

#[rest_controller]
impl ComposedAnnotationController {
    #[request_mapping]
    fn handle(&self) {}

    #[get_mapping("/get")]
    fn get(&self) {}

    #[post_mapping(path = "/post", consumes = "application/xml")]
    fn post(&self, #[request_body(required = false)] body: Option<Foo>) {
        let _ = body;
    }

    #[put_mapping("/put")]
    fn put(&self) {}

    #[delete_mapping("/delete")]
    fn delete(&self) {}

    #[patch_mapping("/patch")]
    fn patch(&self) {}
}

/// `getMappingForMethod`: the method-level info combined with the type-level one.
fn mapping_for(method: &str) -> RequestMappingInfo {
    let c = Arc::new(ComposedAnnotationController);
    let type_info = c.type_mapping();
    let h = c
        .handler_methods()
        .into_iter()
        .find(|h| h.name == format!("ComposedAnnotationController::{method}"))
        .expect("handler method");
    type_info.combine(&h.mapping).expect("combine")
}

fn assert_composed_annotation_mapping(method: HttpMethod) -> RequestMappingInfo {
    let name = method.name().to_lowercase();
    let info = mapping_for(&name);
    assert_eq!(info.patterns.get_pattern_values(), vec![format!("/{name}")]);
    assert_eq!(info.methods.get_methods(), &[method]);
    info
}

#[test]
fn request_mapping_handler_mapping_tests__post_mapping_overrides_consumes_from_type_level_annotation()
 {
    let info = assert_composed_annotation_mapping(HttpMethod::POST);
    assert_eq!(
        info.consumes.get_consumable_media_types(),
        vec![MediaType::parse_media_type("application/xml").unwrap()]
    );
}

#[test]
fn request_mapping_handler_mapping_tests__consumes_with_optional_request_body() {
    let info = mapping_for("post");
    assert_eq!(info.patterns.get_pattern_values(), vec!["/post"]);
    assert!(!info.consumes.is_body_required());
}

#[test]
fn request_mapping_handler_mapping_tests__get_mapping() {
    assert_composed_annotation_mapping(HttpMethod::GET);
}

#[test]
fn request_mapping_handler_mapping_tests__post_mapping() {
    assert_composed_annotation_mapping(HttpMethod::POST);
}

#[test]
fn request_mapping_handler_mapping_tests__put_mapping() {
    assert_composed_annotation_mapping(HttpMethod::PUT);
}

#[test]
fn request_mapping_handler_mapping_tests__delete_mapping() {
    assert_composed_annotation_mapping(HttpMethod::DELETE);
}

#[test]
fn request_mapping_handler_mapping_tests__patch_mapping() {
    assert_composed_annotation_mapping(HttpMethod::PATCH);
}
