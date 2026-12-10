//! Ports from Spring Data Commons 4.2.0 PageableExecutionUtilsUnitTests.
use std::cell::Cell;
use ultrafast_orm::{Page, Pageable};

async fn page_and_count_calls(
    content: Vec<i32>,
    page: i64,
    size: i64,
    total: i64,
) -> (Page<i32>, usize) {
    let calls = Cell::new(0);
    let actual = Page::from_content(content, Pageable::new(page, size).unwrap(), async {
        calls.set(calls.get() + 1);
        Ok(total)
    })
    .await
    .unwrap();
    (actual, calls.get())
}

#[tokio::test]
async fn first_page_request_is_less_than_one_full_page_does_not_require_total() {
    let (page, calls) = page_and_count_calls(vec![1, 2, 3], 0, 10, 0).await;
    assert_eq!(page.content, [1, 2, 3]);
    assert_eq!(page.total_elements, 3);
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn subsequent_page_request_is_less_than_one_full_page_does_not_require_total() {
    let (page, calls) = page_and_count_calls(vec![1, 2, 3], 5, 10, 0).await;
    assert_eq!(page.content, [1, 2, 3]);
    assert_eq!(page.total_elements, 53);
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn first_page_request_hits_upper_bound_requires_total() {
    let (page, calls) = page_and_count_calls(vec![1, 2, 3], 0, 3, 4).await;
    assert_eq!(page.content, [1, 2, 3]);
    assert_eq!(page.total_elements, 4);
    assert_eq!(calls, 1);
}

#[tokio::test]
async fn subsequent_page_request_hits_upper_bound_requires_total() {
    let (page, calls) = page_and_count_calls(vec![1, 2, 3], 1, 3, 7).await;
    assert_eq!(page.content, [1, 2, 3]);
    assert_eq!(page.total_elements, 7);
    assert_eq!(calls, 1);
}

#[tokio::test]
async fn subsequent_page_request_without_result_requires_require_total() {
    let (page, calls) = page_and_count_calls(vec![], 5, 10, 7).await;
    assert_eq!(page.total_elements, 7);
    assert_eq!(calls, 1);
}
