//! Native Rust lowering from attributed Java source.
#![forbid(unsafe_code)]

mod codegen;
mod intrinsics;
mod registry;
pub mod runtime;

pub use codegen::{Generated, Resource, generate};

pub use registry::{Diagnostic, Key, Kind, Mapping, Registry, RegistryError, Sam, missing_symbols};
