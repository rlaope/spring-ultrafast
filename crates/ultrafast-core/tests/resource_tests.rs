//! Ported from `org.springframework.core.io.ResourceTests` (byte array, file system and
//! abstract resource cases; `classpath:` resources are embedded at compile time).
#![allow(non_snake_case)]

use ultrafast_core::io::ClassPathResource;
use ultrafast_core::{
    ByteArrayResource, DefaultResourceLoader, FileSystemResource, Resource, ResourceLoader,
    classpath_resource,
};

fn loader() -> DefaultResourceLoader {
    let l = DefaultResourceLoader::new();
    l.register(classpath_resource!(
        "org/springframework/core/io/example.properties",
        "tests/resources/example.properties"
    ));
    l.register(classpath_resource!(
        "org/springframework/core/io/support/nested.txt",
        "tests/resources/nested.txt"
    ));
    l.register(classpath_resource!(
        "org/springframework/core/top.txt",
        "tests/resources/top.txt"
    ));
    l
}

fn resource() -> Box<dyn Resource> {
    loader().get_resource("classpath:org/springframework/core/io/example.properties")
}

#[test]
fn resource_tests__resource_is_valid() {
    let r = resource();
    assert_eq!(r.filename().as_deref(), Some("example.properties"));
    assert!(r.exists());
    assert!(r.is_readable());
    assert!(r.content_length().unwrap() > 0);
    assert_eq!(
        r.content_as_bytes().unwrap(),
        include_bytes!("resources/example.properties")
    );
}

#[test]
fn resource_tests__resource_create_relative() {
    let rel = resource().create_relative("example.properties").unwrap();
    assert_eq!(rel.filename().as_deref(), Some("example.properties"));
    assert!(rel.exists());
    assert!(rel.content_length().unwrap() > 0);
}

#[test]
fn resource_tests__resource_create_relative_with_folder() {
    let rel = resource().create_relative("support/nested.txt").unwrap();
    assert_eq!(rel.filename().as_deref(), Some("nested.txt"));
    assert!(rel.exists());
    assert!(rel.is_readable());
    assert!(rel.content_length().unwrap() > 0);
}

#[test]
fn resource_tests__resource_create_relative_with_dot_path() {
    let rel = resource().create_relative("../top.txt").unwrap();
    assert_eq!(rel.filename().as_deref(), Some("top.txt"));
    assert!(rel.exists());
    assert!(rel.content_length().unwrap() > 0);
}

#[test]
fn resource_tests__resource_create_relative_unknown() {
    let rel = resource().create_relative("X.class").unwrap();
    assert!(!rel.exists());
    assert!(!rel.is_readable());
    for err in [
        rel.content_length().unwrap_err(),
        rel.content_as_bytes().unwrap_err(),
        rel.content_as_string().unwrap_err(),
    ] {
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    }
}

#[test]
fn byte_array_resource_tests__has_content() {
    let bytes = b"testString".to_vec();
    let r = ByteArrayResource::new(bytes.clone());
    assert!(r.exists());
    assert!(!r.is_open());
    assert_eq!(r.content_as_bytes().unwrap(), bytes);
    assert_eq!(r.content_as_string().unwrap(), "testString");
    assert_eq!(ByteArrayResource::new(bytes), r);
}

#[test]
fn byte_array_resource_tests__is_not_open() {
    let r = ByteArrayResource::new(b"testString".to_vec());
    assert!(r.exists());
    assert!(!r.is_open());
}

#[test]
fn byte_array_resource_tests__has_description() {
    let r = ByteArrayResource::with_description(b"testString".to_vec(), "my description");
    assert!(r.description().contains("my description"));
}

fn this_file() -> String {
    format!(
        "{}/tests/resources/example.properties",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn file_system_resource_tests__same_resource_is_equal() {
    assert_eq!(
        FileSystemResource::new(this_file()),
        FileSystemResource::new(this_file())
    );
}

#[test]
fn file_system_resource_tests__same_resource_from_file_path_is_equal() {
    let p = std::path::PathBuf::from(this_file());
    assert_eq!(FileSystemResource::new(&p), FileSystemResource::new(p));
}

#[test]
fn file_system_resource_tests__same_resource_from_dot_path_is_equal() {
    let r = FileSystemResource::new("core/io/ResourceTests.class");
    assert_eq!(
        FileSystemResource::new("core/../core/io/./ResourceTests.class"),
        r
    );
}

#[test]
fn file_system_resource_tests__relative_resources_are_equal() {
    let r = FileSystemResource::new("dir/");
    let rel = r.create_relative("subdir").unwrap();
    assert_eq!(
        rel.description(),
        FileSystemResource::new("dir/subdir").description()
    );
}

#[test]
fn file_system_resource_tests__is_readable_checks_exists_first() {
    let r = FileSystemResource::new("/dev/does-not-exist/my.txt");
    assert!(!r.exists());
    assert!(!r.is_readable());
}

#[test]
fn file_system_resource_tests__get_file_path() {
    let r = FileSystemResource::new(this_file());
    assert_eq!(r.file_path(), std::path::Path::new(&this_file()));
    assert!(r.is_readable());
}

#[test]
fn abstract_resource_tests__missing_resource_is_not_readable() {
    let r = loader().get_resource("classpath:test-resource");
    assert!(!r.is_readable());
    let err = r.content_as_bytes().unwrap_err();
    assert!(err.to_string().contains("test-resource"));
    assert!(r.content_as_string().is_err());
}

#[test]
fn abstract_resource_tests__has_content_length() {
    let r = ByteArrayResource::new(b"abc".to_vec());
    assert_eq!(r.content_length().unwrap(), 3);
}

#[test]
fn default_resource_loader_file_prefix() {
    let r = loader().get_resource(&format!("file:{}", this_file()));
    assert!(r.exists());
    let embedded: ClassPathResource = classpath_resource!("a/b.txt", "tests/resources/top.txt");
    assert_eq!(embedded.path(), "a/b.txt");
}
