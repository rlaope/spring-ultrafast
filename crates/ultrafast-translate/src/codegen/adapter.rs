use super::{Lower, add, id};
use crate::{Diagnostic, Kind, Mapping, Registry, intrinsics, registry::external_symbols};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
use ultrafast_javac::hir::{Node, Program};

#[derive(Default)]
pub(super) struct Links<'a> {
    packages: BTreeMap<&'a str, (PathBuf, BTreeSet<&'a str>)>,
    pub(super) methods: String,
    pub(super) virtuals: String,
    pub(super) setup: String,
}

impl<'a> Links<'a> {
    pub(super) fn new(program: &Program, registry: &'a Registry) -> Result<Self, Vec<Diagnostic>> {
        let builtins = Registry::standard();
        let mut out = Self::default();
        let mut errors = Vec::new();
        let mut mapped_types = BTreeMap::new();
        let mut used = BTreeSet::new();
        for (key, mut diagnostic) in external_symbols(program) {
            if let Some(mapping) = registry.get(&key) {
                if intrinsics::abi(registry, &builtins, &key) {
                    continue;
                }
                if out.bind(registry, mapping) {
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
        for unit in &program.units {
            if let Err(error) = annotations(&unit.tree, &unit.path, None, registry, &mut out.setup)
            {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(out)
        } else {
            Err(errors)
        }
    }

    fn bind(&mut self, registry: &'a Registry, mapping: &'a Mapping) -> bool {
        let Some(package) = mapping.package.as_deref() else {
            return false;
        };
        let Some(path) = registry.package(package) else {
            return false;
        };
        let (_, features) = self
            .packages
            .entry(package)
            .or_insert_with(|| (path.to_path_buf(), BTreeSet::new()));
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
                &mut self.virtuals,
                format_args!("({owner:?}, {signature:?}) => {key:?},\n"),
            );
        }
    }

    pub(super) fn cargo(&self) -> io::Result<String> {
        let mut manifest = String::new();
        if !self.packages.is_empty() {
            manifest.push_str("\n[dependencies]\n");
            let runtime = Path::new(env!("CARGO_MANIFEST_DIR"));
            add_dependency(
                &mut manifest,
                "ultrafast-translate",
                runtime,
                &BTreeSet::new(),
            )?;
            for (name, (path, features)) in &self.packages {
                add_dependency(&mut manifest, name, path, features)?;
            }
        }
        Ok(manifest)
    }
}

fn add_dependency(
    out: &mut String,
    name: &str,
    path: &Path,
    features: &BTreeSet<&str>,
) -> io::Result<()> {
    let path = path
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Cargo dependency paths must be printable UTF-8",
            )
        })?;
    add(
        out,
        format_args!(
            "{name:?} = {{ path = {path:?}, features = {:?} }}\n",
            features.iter().collect::<Vec<_>>()
        ),
    );
    Ok(())
}

fn annotations(
    node: &Node,
    file: &str,
    target: Option<&str>,
    registry: &Registry,
    setup: &mut String,
) -> Lower<()> {
    let target = if !node.reference
        && matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE" | "VARIABLE" | "METHOD"
        ) {
        id(node).or(target)
    } else {
        target
    };
    if matches!(node.kind.as_str(), "ANNOTATION" | "TYPE_ANNOTATION")
        && let Some(symbol) = &node.symbol
        && let Some(mapping) = registry.adapter(node, symbol)
        && mapping
            .package
            .as_deref()
            .and_then(|name| registry.package(name))
            .is_some()
    {
        let target = target.ok_or_else(|| Diagnostic::at(node, file, "annotation target"))?;
        if node.child("Arguments").is_some() || node.kind == "TYPE_ANNOTATION" {
            return Err(Diagnostic::at(
                node,
                file,
                "mapped annotation arguments or type target",
            ));
        }
        let line = node.span.line;
        let name = &symbol.id;
        let path = &mapping.rust;
        add(
            setup,
            format_args!(
                "{path}(h, AnnotationSite {{ target: {target:?}, name: {name:?}, file: {file:?}, line: {line} }})?;\n"
            ),
        );
    }
    for child in &node.children {
        annotations(&child.node, file, target, registry, setup)?;
    }
    Ok(())
}
