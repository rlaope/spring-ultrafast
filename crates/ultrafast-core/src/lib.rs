//! Replaces Spring Framework's `spring-core` module.
//!
//! Core utilities shared by every other crate: type keys (the `ResolvableType` equivalent),
//! `Ordered` and `OrderComparator`, the alias registry, the `ConversionService` and resource
//! loading (`classpath:` resources are embedded at compile time, `file:` resources are read
//! from disk).

pub mod alias;
pub mod convert;
pub mod io;
pub mod order;
pub mod type_key;

pub use alias::{AliasRegistry, SimpleAliasRegistry, StringValueResolver};
pub use convert::{ConversionError, ConversionService, DefaultConversionService};
pub use io::{
    ByteArrayResource, ClassPathResource, DefaultResourceLoader, FileSystemResource, Resource,
    ResourceLoader,
};
pub use order::{Order, OrderComparator, Ordered, PriorityOrdered};
pub use type_key::TypeKey;

/// Boxed error used for user callbacks (init/destroy methods, converters, factories).
///
/// Spring: the checked `Exception` thrown by callbacks such as `InitializingBean#afterPropertiesSet`.
pub type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;
