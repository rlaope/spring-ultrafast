use ultrafast_core_test::{ResourceFile, ResourceFiles, SingleResourceError};

#[test]
fn replacements_do_not_change_fixture_order() {
    let files = ResourceFiles::from_files([
        ResourceFile::new("a.txt", "old"),
        ResourceFile::new("b.txt", "second"),
    ]);
    let updated = files.with([ResourceFile::new("a.txt", "new")]);
    assert_eq!(files.get("a.txt").unwrap().content(), "old");
    assert_eq!(
        updated
            .iter()
            .map(|r| (r.path(), r.content()))
            .collect::<Vec<_>>(),
        [("a.txt", "new"), ("b.txt", "second")]
    );
    assert_eq!(updated.single(), Err(SingleResourceError::Multiple(2)));
}
