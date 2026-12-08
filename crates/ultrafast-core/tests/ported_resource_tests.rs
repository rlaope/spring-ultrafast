//! Ported from `org.springframework.core.io.PathResourceTests`, `ClassPathResourceTests` and the
//! `ResourceTests` nested classes not covered by `resource_tests.rs`.
//!
//! `PathResource` and `FileSystemResource` are both `FileSystemResource` in ultrafast. Spring's
//! `src/test/resources/org/springframework/core/io` is `tests/resources` here.
#![allow(non_snake_case)]

use std::path::Path;

use ultrafast_core::io::ClassPathResource;
use ultrafast_core::{DefaultResourceLoader, FileSystemResource, Resource, ResourceLoader};

const TEST_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/resources/");
const TEST_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/resources/example.properties"
);
const NON_EXISTING_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/resources/doesnotexist.properties"
);

const ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE: &str = "org/springframework/core/io/nonexistent.xml";

fn cp(path: &str) -> Box<dyn Resource> {
    DefaultResourceLoader::new().get_resource(&format!("classpath:{path}"))
}

// ------------------------------------------------------------- PathResourceTests

#[test]
fn path_resource_tests__create_from_path() {
    let r = FileSystemResource::new(Path::new(TEST_FILE));
    assert_eq!(r.file_path(), Path::new(TEST_FILE));
}

#[test]
fn path_resource_tests__create_from_string() {
    let r = FileSystemResource::new(TEST_FILE);
    assert_eq!(r.file_path().to_str(), Some(TEST_FILE));
}

#[test]
fn path_resource_tests__get_path_for_file() {
    let r = FileSystemResource::new(TEST_FILE);
    assert_eq!(r.file_path(), Path::new(TEST_FILE));
}

#[test]
fn path_resource_tests__get_path_for_dir() {
    let r = FileSystemResource::new(TEST_DIR);
    assert_eq!(r.file_path(), Path::new(TEST_DIR.trim_end_matches('/')));
}

#[test]
fn path_resource_tests__file_exists() {
    assert!(FileSystemResource::new(TEST_FILE).exists());
}

#[test]
fn path_resource_tests__dir_exists() {
    assert!(FileSystemResource::new(TEST_DIR).exists());
}

#[test]
fn path_resource_tests__file_does_not_exist() {
    assert!(!FileSystemResource::new(NON_EXISTING_FILE).exists());
}

#[test]
fn path_resource_tests__file_is_readable() {
    assert!(FileSystemResource::new(TEST_FILE).is_readable());
}

#[test]
fn path_resource_tests__non_existing_file_is_not_readable() {
    assert!(!FileSystemResource::new(NON_EXISTING_FILE).is_readable());
}

#[test]
fn path_resource_tests__directory_is_not_readable() {
    assert!(!FileSystemResource::new(TEST_DIR).is_readable());
}

#[test]
fn path_resource_tests__get_input_stream() {
    let bytes = FileSystemResource::new(TEST_FILE)
        .content_as_bytes()
        .unwrap();
    assert!(!bytes.is_empty());
}

#[test]
fn path_resource_tests__get_input_stream_for_dir() {
    assert!(
        FileSystemResource::new(TEST_DIR)
            .content_as_bytes()
            .is_err()
    );
}

#[test]
fn path_resource_tests__get_input_stream_for_non_existing_file() {
    let err = FileSystemResource::new(NON_EXISTING_FILE)
        .content_as_bytes()
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn path_resource_tests__get_file() {
    let r = FileSystemResource::new(TEST_FILE);
    assert_eq!(
        std::path::absolute(r.file_path()).unwrap(),
        std::path::absolute(TEST_FILE).unwrap()
    );
}

#[test]
fn path_resource_tests__content_length() {
    let r = FileSystemResource::new(TEST_FILE);
    let len = std::fs::metadata(TEST_FILE).unwrap().len();
    assert_eq!(r.content_length().unwrap(), len);
}

#[test]
fn path_resource_tests__content_length_for_directory() {
    let r = FileSystemResource::new(TEST_DIR);
    let len = std::fs::metadata(TEST_DIR).unwrap().len();
    assert_eq!(r.content_length().unwrap(), len);
}

#[test]
fn path_resource_tests__create_relative_from_dir() {
    let r = FileSystemResource::new(TEST_DIR)
        .create_relative("example.properties")
        .unwrap();
    assert_eq!(
        r.description(),
        FileSystemResource::new(TEST_FILE).description()
    );
}

#[test]
fn path_resource_tests__create_relative_from_file() {
    let r = FileSystemResource::new(TEST_FILE)
        .create_relative("../resources/example.properties")
        .unwrap();
    assert_eq!(
        r.description(),
        FileSystemResource::new(TEST_FILE).description()
    );
}

#[test]
fn path_resource_tests__filename() {
    assert_eq!(
        FileSystemResource::new(TEST_FILE).filename().as_deref(),
        Some("example.properties")
    );
}

#[test]
fn path_resource_tests__description() {
    let d = FileSystemResource::new(TEST_FILE).description();
    assert!(d.contains("file ["), "{d}");
    assert!(d.contains(TEST_FILE), "{d}");
}

#[test]
fn path_resource_tests__equals_and_hash_code() {
    let r1 = FileSystemResource::new(TEST_FILE);
    let r2 = FileSystemResource::new(TEST_FILE);
    let r3 = FileSystemResource::new(TEST_DIR);
    assert_eq!(r1, r1);
    assert_eq!(r1, r2);
    assert_eq!(r2, r1);
    assert_ne!(r1, r3);
}

#[test]
fn path_resource_tests__get_readable_byte_channel() {
    let r = FileSystemResource::new(TEST_FILE);
    let bytes = r.content_as_bytes().unwrap();
    assert_eq!(bytes.len() as u64, r.content_length().unwrap());
    assert!(!bytes.is_empty());
}

#[test]
fn path_resource_tests__get_readable_byte_channel_for_non_existing_file() {
    assert!(
        FileSystemResource::new(NON_EXISTING_FILE)
            .content_as_bytes()
            .is_err()
    );
}

// ------------------------------------------------------------- ClassPathResourceTests

#[test]
fn class_path_resource_tests__equals_and_hash_code__resources_with_different_input_paths_are_equal()
{
    let r1 = ClassPathResource::embedded("org/springframework/core/io/Resource.class", b"");
    let r2 =
        ClassPathResource::embedded("org/springframework/core/../core/io/./Resource.class", b"");
    assert_eq!(r2, r1);
}

#[test]
fn class_path_resource_tests__get_input_stream__with_string_constructor_raises_exception_for_nonexistent_resource()
 {
    let err = cp(ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE)
        .content_as_bytes()
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(
        err.to_string()
            .contains(ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE)
    );
}

#[test]
fn class_path_resource_tests__get_description__with_string_constructor() {
    assert_eq!(
        cp(ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE).description(),
        format!("class path resource [{ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE}]")
    );
}

#[test]
fn class_path_resource_tests__get_description__with_string_constructor_and_leading_slash() {
    assert_eq!(
        cp(&format!("/{ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE}")).description(),
        format!("class path resource [{ABSOLUTE_PATH_TO_NONEXISTENT_RESOURCE}]")
    );
}

// ------------------------------------------------------------- ResourceTests (nested)

#[test]
fn resource_tests__file_system_resource_tests__same_resource_from_file_is_equal() {
    let file = Path::new(TEST_FILE).to_path_buf();
    assert_eq!(
        FileSystemResource::new(&file),
        FileSystemResource::new(&file)
    );
}

#[test]
fn resource_tests__file_system_resource_tests__readable_channel_provides_content() {
    let r = FileSystemResource::new(TEST_FILE);
    let bytes = r.content_as_bytes().unwrap();
    assert_eq!(bytes.len() as u64, r.content_length().unwrap());
    assert!(!bytes.is_empty());
}
