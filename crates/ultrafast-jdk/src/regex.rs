//! Clean-room implementation primitives for Java's documented regex dialect.
//!
//! Parsing is separate from matching. No Java regex symbols are registered by
//! this module: a successful parse alone does not prove executable parity.
pub mod matcher;
pub mod syntax;
