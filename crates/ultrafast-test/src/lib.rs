//! Rust-native equivalents of Spring Framework `spring-test` and Spring Boot test support.
#![forbid(unsafe_code)]

mod context;
mod matchers;
mod mvc;
mod rest;
mod sql;

pub use context::{BeanOverrides, ContextCache};
pub use matchers::{
    ContentMatchers, HeaderMatchers, JsonCompareMode, JsonPathMatchers, MatchError, ResultMatcher,
    StatusMatchers, content, eq, header, json_path, json_path_at, no_redirect, redirected_url,
    status,
};
pub use mvc::{MockMvc, MvcResult, RequestBuilder, RequestError, get, post, request};
pub use rest::{RestTestError, TestRestTemplate};
pub use sql::{SqlError, SqlScript, run_sql};
