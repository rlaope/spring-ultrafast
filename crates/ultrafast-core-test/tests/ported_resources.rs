//! Spring: `ResourceFileTests` and `ResourceFilesTests` from v7.0.11.
#![allow(non_snake_case)]

use std::hash::{DefaultHasher, Hash, Hasher};
use ultrafast_core_test::{ResourceFile, ResourceFiles, SingleResourceError};

fn fixture() -> [ResourceFile; 2] {
    [
        ResourceFile::new("path1", "resource1"),
        ResourceFile::new("path2", "resource2"),
    ]
}

#[test]
fn resource_file_tests__of_path_and_writable_content_creates_resource() {
    let file = ResourceFile::write("path", |out| out.write_str("test")).unwrap();
    assert_eq!(file.path(), "path");
    assert_eq!(file.content(), "test");
}

#[test]
fn resource_files_tests__and_adds_resource_files() {
    let [one, two] = fixture();
    let original = ResourceFiles::from_files([one.clone()]);
    let extended = original.with([two.clone()]);
    assert!(original.iter().eq([&one]));
    assert!(extended.iter().eq([&one, &two]));
}

#[test]
fn resource_files_tests__and_resource_files_adds_resource_files() {
    let [one, two] = fixture();
    let original = ResourceFiles::from_files([one.clone()]);
    let extended = original.with(ResourceFiles::from_files([two.clone()]));
    assert!(original.iter().eq([&one]));
    assert!(extended.iter().eq([&one, &two]));
}

#[test]
fn resource_files_tests__iterator_iterates_resource_files() {
    let [one, two] = fixture();
    let files = ResourceFiles::from_files([one.clone(), two.clone()]);
    let mut iter = files.iter();
    assert_eq!(iter.next(), Some(&one));
    assert_eq!(iter.next(), Some(&two));
    assert_eq!(iter.next(), None);
}

#[test]
fn resource_files_tests__get_when_missing_file_returns_null() {
    let [_, two] = fixture();
    assert_eq!(ResourceFiles::from_files([two]).get("path1"), None);
}

#[test]
fn resource_files_tests__get_single_when_has_no_files_throws_exception() {
    assert_eq!(
        ResourceFiles::default().single(),
        Err(SingleResourceError::Empty)
    );
}

#[test]
fn resource_files_tests__get_single_when_has_multiple_files_throws_exception() {
    assert_eq!(
        ResourceFiles::from_files(fixture()).single(),
        Err(SingleResourceError::Multiple(2))
    );
}

#[test]
fn resource_files_tests__get_single_when_has_single_file_returns_file() {
    let [one, _] = fixture();
    assert_eq!(ResourceFiles::from_files([one.clone()]).single(), Ok(&one));
}

#[test]
fn resource_files_tests__equals_and_hash_code() {
    fn digest(files: &ResourceFiles) -> u64 {
        let mut h = DefaultHasher::new();
        files.hash(&mut h);
        h.finish()
    }
    let first = ResourceFiles::from_files(fixture());
    let same = ResourceFiles::from_files(fixture());
    let [one, two] = fixture();
    let reversed = ResourceFiles::from_files([two, one.clone()]);
    let other = ResourceFiles::from_files([one]);
    assert_eq!(first, same);
    assert_eq!(first, reversed);
    assert_eq!(digest(&first), digest(&same));
    assert_eq!(digest(&first), digest(&reversed));
    assert_ne!(first, other);
}
