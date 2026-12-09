use std::{error::Error, io, path::Path};
use ultrafast_translate::Registry;

include!(concat!(env!("OUT_DIR"), "/java_registry.rs"));

pub(super) fn load(args: &super::Args) -> Result<Registry, Box<dyn Error>> {
    let mut registry = Registry::standard();
    for (name, source) in SHIPPED {
        registry
            .extend_toml(source)
            .map_err(|error| io::Error::other(format!("shipped mappings/{name}: {error}")))?;
    }
    let shipped = registry.adapter_packages();
    for dir in &args.mappings {
        registry.extend_directory_additions(dir)?;
    }
    for dependency in &args.adapter_crate {
        let (name, path) = dependency
            .split_once('=')
            .filter(|(name, path)| !name.is_empty() && !path.is_empty())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--adapter-crate requires NAME=DIR",
                )
            })?;
        registry.bind_package(name, Path::new(path))?;
    }
    if RELEASE {
        let version = env!("CARGO_PKG_VERSION");
        registry.use_registry_runtime(version)?;
        for package in shipped {
            registry.bind_shipped_version(&package, version)?;
        }
    } else {
        let workspace_crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        registry.bind_checkout_adapters(&workspace_crates, &shipped)?;
    }
    Ok(registry)
}
