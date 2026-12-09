//! spring-ultrafast: the Spring Framework programming model, re-implemented in Rust.
//!
//! This facade re-exports every framework crate behind a cargo feature of the same short
//! name (`web`, `tx`, `jdbc`, ...). The default feature set is `context`, which pulls in
//! `core` and `beans`. The DI attribute macros are re-exported at the crate root, so
//! `#[ultrafast::component]` works like Spring's `@Component`.

// `ultrafast-macros` is empty until the DI slice lands; the facade is frozen after the
// foundation commit, so the glob re-export is in place now and the allow keeps it quiet.
#[allow(unused_imports)]
pub use ultrafast_macros::*;

/// Spring Boot application and auto-configuration runtime.
#[cfg(feature = "boot")]
pub use ultrafast_boot as boot;

/// Spring Data JPA repositories and JPQL (cargo feature `starter-data-jpa`).
#[cfg(feature = "starter-data-jpa")]
pub use ultrafast_data_jpa as data_jpa;

/// Thymeleaf templates with the Spring MVC view resolver (cargo feature `starter-thymeleaf`).
#[cfg(feature = "starter-thymeleaf")]
pub use ultrafast_thymeleaf as thymeleaf;

/// Spring Security filter chains and method security, experimental (cargo feature `starter-security`).
#[cfg(feature = "starter-security")]
pub use ultrafast_security as security;

/// Spring Boot Actuator endpoints and metrics (cargo feature `starter-actuator`).
#[cfg(feature = "starter-actuator")]
pub use ultrafast_actuator as actuator;

/// Spring module `spring-core` (cargo feature `core`).
#[cfg(feature = "core")]
pub use ultrafast_core as core;

/// Spring module `spring-beans` (cargo feature `beans`).
#[cfg(feature = "beans")]
pub use ultrafast_beans as beans;

/// Spring module `spring-context` (cargo feature `context`).
#[cfg(feature = "context")]
pub use ultrafast_context as context;

/// Spring module `spring-context-support` (cargo feature `context-support`).
#[cfg(feature = "context-support")]
pub use ultrafast_context_support as context_support;

/// Spring module `spring-aop` (cargo feature `aop`).
#[cfg(feature = "aop")]
pub use ultrafast_aop as aop;

/// Spring module `spring-aspects` (cargo feature `aspects`).
#[cfg(feature = "aspects")]
pub use ultrafast_aspects as aspects;

/// Spring module `spring-expression` (cargo feature `expression`).
#[cfg(feature = "expression")]
pub use ultrafast_expression as expression;

/// Spring module `spring-tx` (cargo feature `tx`).
#[cfg(feature = "tx")]
pub use ultrafast_tx as tx;

/// Spring module `spring-jdbc` (cargo feature `jdbc`).
#[cfg(feature = "jdbc")]
pub use ultrafast_jdbc as jdbc;

/// Spring module `spring-r2dbc` (cargo feature `r2dbc`).
#[cfg(feature = "r2dbc")]
pub use ultrafast_r2dbc as r2dbc;

/// Spring module `spring-orm` (cargo feature `orm`).
#[cfg(feature = "orm")]
pub use ultrafast_orm as orm;

/// Spring module `spring-oxm` (cargo feature `oxm`).
#[cfg(feature = "oxm")]
pub use ultrafast_oxm as oxm;

/// Spring module `spring-jms` (cargo feature `jms`).
#[cfg(feature = "jms")]
pub use ultrafast_jms as jms;

/// Spring module `spring-messaging` (cargo feature `messaging`).
#[cfg(feature = "messaging")]
pub use ultrafast_messaging as messaging;

/// Spring module `spring-web` (cargo feature `web`).
#[cfg(feature = "web")]
pub use ultrafast_web as web;

/// Spring module `spring-webmvc` (cargo feature `webmvc`).
#[cfg(feature = "webmvc")]
pub use ultrafast_webmvc as webmvc;

/// Spring module `spring-webflux` (cargo feature `webflux`).
#[cfg(feature = "webflux")]
pub use ultrafast_webflux as webflux;

/// Spring module `spring-websocket` (cargo feature `websocket`).
#[cfg(feature = "websocket")]
pub use ultrafast_websocket as websocket;

/// Spring module `spring-test` (cargo feature `test`).
#[cfg(feature = "test")]
pub use ultrafast_test as test;

/// Spring module `spring-core-test` (cargo feature `core-test`).
#[cfg(feature = "core-test")]
pub use ultrafast_core_test as core_test;
