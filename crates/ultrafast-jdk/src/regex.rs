//! Clean-room implementation primitives for Java's documented regex dialect.
//!
//! Parsing is separate from matching. No Java regex symbols are registered by
//! this module: a successful parse alone does not prove executable parity.
pub mod matcher;
pub mod syntax;

#[cfg(feature = "jdk-regex-data")]
mod canonical;
#[cfg(feature = "jdk-regex-data")]
mod grapheme;
#[cfg(feature = "jdk-regex-data")]
mod unicode;

/// Regex dialect of the producing JDK.
#[cfg(feature = "jdk-regex-data")]
pub fn build_dialect() -> syntax::Dialect {
    unicode::dialect()
}
