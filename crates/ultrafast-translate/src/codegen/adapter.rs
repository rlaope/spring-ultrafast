use super::add;
use crate::{
    Diagnostic, Kind, Mapping, Registry, intrinsics,
    registry::{CargoSource, external_symbols},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};
use ultrafast_javac::hir::Program;

#[derive(Default)]
pub(super) struct Links<'a> {
    packages: BTreeMap<&'a str, (&'a CargoSource, BTreeSet<&'a str>)>,
    pub(super) methods: String,
    pub(super) setup: String,
    pub(super) preflight: Option<&'a str>,
}

impl<'a> Links<'a> {
    pub(super) fn plan(
        program: &Program,
        registry: &'a Registry,
    ) -> (Self, BTreeSet<crate::Key>, Vec<Diagnostic>) {
        let builtins = Registry::standard();
        let mut out = Self::default();
        let mut errors = Vec::new();
        let mut mapped_types = BTreeMap::new();
        let mut used = BTreeSet::new();
        let mut unlinked = BTreeSet::new();
        for (key, mut diagnostic) in external_symbols(program) {
            if let Some(mapping) = registry.get(&key) {
                if intrinsics::abi(registry, &builtins, &key) {
                    continue;
                }
                if key
                    .symbol
                    .starts_with("org.springframework.boot.SpringApplication#run(")
                    && mapping.preflight.is_none()
                {
                    diagnostic
                        .what
                        .push_str(" (Spring Boot build preflight not linked)");
                    unlinked.insert(key);
                    errors.push(diagnostic);
                    continue;
                }
                if let Some(hook) = mapping.preflight.as_deref()
                    && out.preflight.is_some_and(|current| current != hook)
                {
                    diagnostic
                        .what
                        .push_str(" (conflicting application build preflight)");
                    unlinked.insert(key);
                    errors.push(diagnostic);
                    continue;
                }
                if out.bind(registry, mapping) {
                    out.preflight = out.preflight.or(mapping.preflight.as_deref());
                    if key.kind == Kind::Type {
                        mapped_types.insert(key.symbol.clone(), diagnostic);
                        add(&mut out.setup, format_args!("({})(h);\n", mapping.rust));
                    }
                    if matches!(key.kind, Kind::Method | Kind::Constructor) {
                        out.method(mapping);
                        used.insert(key);
                    }
                    continue;
                }
                diagnostic
                    .what
                    .push_str(" (mapping adapter package not bound)");
            }
            unlinked.insert(key);
            errors.push(diagnostic);
        }
        // Java dispatch can reach overrides which were not named explicitly in
        // HIR, e.g. println(Object) reaches the mapped receiver's toString.
        for (key, mapping) in registry
            .adapters()
            .filter(|(key, m)| key.kind == Kind::Method && !m.is_static)
        {
            let Some((owner, sig)) = key.symbol.split_once('#') else {
                continue;
            };
            if let Some(diagnostic) = mapped_types.get(owner)
                && matches!(
                    sig,
                    "equals(java.lang.Object)" | "hashCode()" | "toString()"
                )
                && !used.contains(key)
            {
                if out.bind(registry, mapping) {
                    out.method(mapping);
                } else {
                    let mut diagnostic = diagnostic.clone();
                    diagnostic.what = format!("{} (mapping adapter package not bound)", key.symbol);
                    diagnostic.kind = Some(key.kind.clone());
                    diagnostic.descriptor.clone_from(&key.descriptor);
                    errors.push(diagnostic);
                }
            }
        }
        (out, unlinked, errors)
    }

    fn bind(&mut self, registry: &'a Registry, mapping: &'a Mapping) -> bool {
        let Some(package) = mapping.package.as_deref() else {
            return false;
        };
        let Some(source) = registry.package(package) else {
            return false;
        };
        let (_, features) = self
            .packages
            .entry(package)
            .or_insert_with(|| (source, BTreeSet::new()));
        features.extend(mapping.feature.as_deref());
        true
    }

    fn method(&mut self, m: &Mapping) {
        let key = &m.symbol;
        let path = &m.rust;
        let args = if m.is_static { "h,args" } else { "h,this,args" };
        add(
            &mut self.methods,
            format_args!("{key:?} => {path}({args}),\n"),
        );
        if m.kind == Kind::Method
            && !m.is_static
            && let Some((owner, signature)) = key.split_once('#')
        {
            add(
                &mut self.setup,
                format_args!("h.register_virtual({owner:?}, {signature:?}, {path});\n"),
            );
        }
    }

    pub(super) fn shared_runtime(&self) -> bool {
        !self.packages.is_empty()
    }

    pub(super) fn cargo(&self, registry: &Registry) -> io::Result<String> {
        let mut manifest = String::from(
            "\n[features]\ndefault = [\"spel\"]\nspel = [\"dep:ultrafast-expression\"]\n\n[dependencies]\n",
        );
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR"));
        let source = |name: &str| {
            registry.runtime_version().map_or_else(
                || CargoSource::Checkout(runtime.join("..").join(name)),
                |version| CargoSource::Version(version.into()),
            )
        };
        add_dependency(
            &mut manifest,
            "ultrafast-expression",
            &source("ultrafast-expression"),
            &BTreeSet::new(),
            true,
        )?;
        if self.shared_runtime() {
            add_dependency(
                &mut manifest,
                "ultrafast-translate",
                &source("ultrafast-translate"),
                &BTreeSet::new(),
                false,
            )?;
            for (name, (path, features)) in &self.packages {
                add_dependency(&mut manifest, name, path, features, false)?;
            }
        }
        Ok(manifest)
    }
}

fn add_dependency(
    out: &mut String,
    name: &str,
    source: &CargoSource,
    features: &BTreeSet<&str>,
    optional: bool,
) -> io::Result<()> {
    let location = match source {
        CargoSource::Version(version) => format!("version = \"={version}\""),
        CargoSource::Checkout(path) => {
            let path = path
                .to_str()
                .filter(|path| !path.chars().any(char::is_control))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Cargo dependency paths must be printable UTF-8",
                    )
                })?;
            format!("path = {path:?}")
        }
    };
    add(
        out,
        format_args!(
            "{name:?} = {{ {location}, optional = {optional}, features = {:?} }}\n",
            features.iter().collect::<Vec<_>>()
        ),
    );
    Ok(())
}
