//! Ported from the nested classes of `org.springframework.core.io.ResourceTests`
//! (`$ByteArrayResourceTests`, `$FileSystemResourceTests`, `$AbstractResourceTests`).
//!
//! `AbstractResource` maps to the default methods of the `Resource` trait: the
//! `$AbstractResourceTests` ports implement only the required methods and assert on the
//! trait defaults (`is_readable`, `content_as_string`, `content_length`, `filename`,
//! `create_relative`).
#![allow(non_snake_case)]

use std::io;
use std::path::PathBuf;

use ultrafast_core::{ByteArrayResource, FileSystemResource, Resource};

fn example_file() -> PathBuf {
    PathBuf::from(format!(
        "{}/tests/resources/example.properties",
        env!("CARGO_MANIFEST_DIR")
    ))
}

#[test]
fn byte_array_resource_tests__has_content() {
    let test_bytes = b"testString".to_vec();
    let resource = ByteArrayResource::new(test_bytes.clone());
    assert!(resource.exists());
    assert!(!resource.is_open());
    assert_eq!(resource.content_as_bytes().unwrap(), test_bytes);
    assert_eq!(resource.content_as_string().unwrap(), "testString");
    // Reading twice yields the same content (not a one-shot stream).
    assert_eq!(resource.content_as_string().unwrap(), "testString");
    assert_eq!(ByteArrayResource::new(test_bytes), resource);
}

#[test]
fn byte_array_resource_tests__is_not_open() {
    let resource = ByteArrayResource::new(b"testString".to_vec());
    assert!(resource.exists());
    assert!(!resource.is_open());
}

#[test]
fn byte_array_resource_tests__has_description() {
    let resource = ByteArrayResource::with_description(b"testString".to_vec(), "my description");
    assert!(resource.description().contains("my description"));
}

#[test]
fn file_system_resource_tests__same_resource_is_equal() {
    let file = example_file().to_string_lossy().into_owned();
    let resource = FileSystemResource::new(&file);
    assert_eq!(resource, FileSystemResource::new(&file));
}

#[test]
fn file_system_resource_tests__same_resource_from_file_path_is_equal() {
    let file_path = example_file();
    let resource = FileSystemResource::new(&file_path);
    assert_eq!(resource, FileSystemResource::new(file_path));
}

#[test]
fn file_system_resource_tests__same_resource_from_dot_path_is_equal() {
    let resource = FileSystemResource::new("core/io/ResourceTests.class");
    assert_eq!(
        FileSystemResource::new("core/../core/io/./ResourceTests.class"),
        resource
    );
}

#[test]
fn file_system_resource_tests__relative_resources_are_equal() {
    let resource = FileSystemResource::new("dir/");
    let relative = resource.create_relative("subdir").unwrap();
    let expected = FileSystemResource::new("dir/subdir");
    // `create_relative` returns `Box<dyn Resource>`; compare through the trait.
    assert_eq!(relative.description(), expected.description());
    assert_eq!(relative.filename(), expected.filename());
    assert_eq!(relative.filename().as_deref(), Some("subdir"));
}

/// `AbstractResource` subclass whose `getInputStream` throws `FileNotFoundException`.
#[derive(Debug)]
struct MissingResource {
    name: &'static str,
}

impl Resource for MissingResource {
    fn exists(&self) -> bool {
        // AbstractResource#exists: true iff the content can be opened.
        self.content_as_bytes().is_ok()
    }
    fn content_as_bytes(&self) -> io::Result<Vec<u8>> {
        Err(io::Error::new(io::ErrorKind::NotFound, self.name))
    }
    fn description(&self) -> String {
        self.name.to_string()
    }
}

#[test]
fn abstract_resource_tests__missing_resource_is_not_readable() {
    let name = "test-resource";
    let resource = MissingResource { name };

    assert!(!resource.is_readable());
    let err = resource.create_relative("/testing").unwrap_err();
    assert!(err.to_string().contains(name));
    assert_eq!(
        resource.content_as_bytes().unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(
        resource.content_as_string().unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(resource.filename(), None);
}

/// `AbstractResource` subclass that only provides content and an empty description.
#[derive(Debug)]
struct AbcResource;

impl Resource for AbcResource {
    fn exists(&self) -> bool {
        true
    }
    fn content_as_bytes(&self) -> io::Result<Vec<u8>> {
        Ok(vec![b'a', b'b', b'c'])
    }
    fn description(&self) -> String {
        String::new()
    }
}

#[test]
fn abstract_resource_tests__has_content_length() {
    let resource = AbcResource;
    assert_eq!(resource.content_length().unwrap(), 3);
}
