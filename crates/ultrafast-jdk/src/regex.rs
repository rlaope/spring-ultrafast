//! Clean-room Java regex parsing, UTF-16 matching, and translated-heap adapters.
#[cfg(feature = "jdk-regex-data")]
pub mod adapter;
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
