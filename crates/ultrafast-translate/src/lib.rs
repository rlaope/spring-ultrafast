//! Native Rust lowering from attributed Java source.
#![forbid(unsafe_code)]

mod registry;
pub mod runtime;

pub use registry::{Diagnostic, Key, Kind, Mapping, Registry, RegistryError, missing_symbols};
