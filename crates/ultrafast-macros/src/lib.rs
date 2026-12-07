//! Attribute macros for the DI container: `#[component]`, `#[service]`, `#[repository]`,
//! `#[configuration]`, `#[bean]`, `#[qualifier]`, `#[primary]`, `#[value]`, `#[profile]`.
//!
//! They replace Spring's classpath scanning and reflection (and absorb
//! `spring-context-indexer` and `spring-instrument`): the bean graph is registered and
//! checked at compile time, so missing or ambiguous beans are compile errors.
