use crate::{Diagnostic, Key, Kind, Registry};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs, io,
    path::Path,
};
use ultrafast_javac::hir::{Node, Program, Symbol};

mod adapter;
mod app_metadata;
mod enum_class;
mod expr;
mod functional;
mod generic;
mod host;
mod metadata;
mod nested;
mod record;
mod spel;
mod stmt;
mod switch;

type Lower<T = String> = Result<T, Diagnostic>;
const RUNTIME: &str = include_str!("../runtime.rs");
const SUPPORT: &str = include_str!("../generated_support.rs.in");

/// Original project or classpath bytes for a generated application's resource root.
#[derive(Debug)]
pub struct Resource {
    pub path: String,
    pub origin: String,
    pub bytes: Vec<u8>,
}

pub struct Generated {
    lib: String,
    mains: Vec<String>,
    dependencies: String,
    shared_runtime: bool,
    classpath: BTreeMap<String, String>,
    preflight: Vec<String>,
    aot: Vec<String>,
}

impl Generated {
    pub fn entries(&self) -> impl Iterator<Item = &str> {
        self.mains.iter().map(String::as_str)
    }

    /// Write a fresh Cargo workspace. Select a Java main class for an executable,
    /// or pass `None` for a library of the translated classes. Never overwrite an
    /// existing directory or leave previous executable artifacts at this path.
    pub fn write(&self, path: &Path, entry: Option<&str>) -> io::Result<()> {
        self.write_application(path, entry, &[], &BTreeMap::new())
    }

    pub fn needs_preflight(&self) -> bool {
        !self.preflight.is_empty()
    }

    pub fn needs_aot(&self) -> bool {
        !self.aot.is_empty()
    }

    /// Write application resources alongside the generated library and embed
    /// them verbatim in its host metadata.
    pub fn write_application(
        &self,
        path: &Path,
        entry: Option<&str>,
        resources: &[Resource],
        classpath: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let mut facts = self.classpath.clone();
        facts.extend(classpath.clone());
        self.write_runtime_application(path, entry, resources, &facts)
    }

    /// Emit an application with an authoritative runtime classpath inventory.
    /// Compile-only declarations remain in the metadata, but do not enable
    /// runtime auto-configuration or resource lookup.
    pub fn write_runtime_application(
        &self,
        path: &Path,
        entry: Option<&str>,
        resources: &[Resource],
        classpath: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        if let Some(entry) = entry
            && !self.mains.iter().any(|name| name == entry)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no Java main method in {entry}"),
            ));
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(path)?;
        let result = (|| {
            fs::create_dir(path.join("src"))?;
            fs::write(
                path.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"ultrafast-generated\"\nversion = \"0.0.0\"\nedition = \"2024\"\nrust-version = \"1.88\"\npublish = false\n\n[workspace]\n{}",
                    self.dependencies
                ),
            )?;
            // Keep the workspace's vetted dependency versions, including any
            // now-yanked versions Cargo still permits from an existing lock.
            // Cargo prunes unrelated workspace entries when it first builds.
            let seed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
            match fs::read(&seed) {
                Ok(bytes) => fs::write(path.join("Cargo.lock"), bytes)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
            if !self.shared_runtime {
                fs::write(path.join("src/runtime.rs"), RUNTIME)?;
            }
            fs::write(path.join("src/lib.rs"), &self.lib)?;
            self.write_inputs(path, resources, classpath)?;
            if let Some(entry) = entry {
                if self.needs_preflight() || self.needs_aot() {
                    fs::create_dir(path.join("src/bin"))?;
                }
                if self.needs_preflight() {
                    let hooks = self.preflight.join(", ");
                    fs::write(
                        path.join("src/bin/ultrafast-preflight.rs"),
                        format!(
                            r#"use ultrafast_generated::{{APP_METADATA, runtime::AppMetadata}};
fn main() -> std::process::ExitCode {{
    let hooks: &[fn(&AppMetadata) -> Result<(), String>] = &[{hooks}];
    for hook in hooks {{
        if let Err(message) = hook(&APP_METADATA) {{
            eprintln!("{{message}}");
            return std::process::ExitCode::FAILURE;
        }}
    }}
    std::process::ExitCode::SUCCESS
}}
"#
                        ),
                    )?;
                }
                if self.needs_aot() {
                    let hooks = self.aot.join(", ");
                    fs::write(
                        path.join("src/bin/ultrafast-aot.rs"),
                        format!(
                            r#"use std::path::Path;
use ultrafast_generated::{{new_host, runtime::AppHost}};
fn run() -> Result<(), String> {{
    let mut host = new_host().map_err(|error| format!("AOT heap initialization threw {{error:?}}"))?;
    let hooks: &[fn(&mut dyn AppHost, &Path) -> Result<(), String>] = &[{hooks}];
    for hook in hooks {{ hook(host.as_mut(), Path::new("aot"))?; }}
    Ok(())
}}
fn main() -> std::process::ExitCode {{
    match run() {{
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {{ eprintln!("{{message}}"); std::process::ExitCode::FAILURE }}
    }}
}}
"#
                        ),
                    )?;
                }
                fs::write(
                    path.join("src/main.rs"),
                    format!(
                        "fn main() -> std::process::ExitCode {{\n    let args: Vec<String> = std::env::args().skip(1).collect();\n    if let Err(error) = ultrafast_generated::run({entry:?}, &args) {{ eprintln!(\"{{error}}\"); return std::process::ExitCode::FAILURE; }}\n    std::process::ExitCode::SUCCESS\n}}\n"
                    ),
                )?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(path);
        }
        result
    }

    fn write_inputs(
        &self,
        path: &Path,
        resources: &[Resource],
        classpath: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let mut inputs = String::from("const PACKED_RESOURCES: &[runtime::PackedResource] = &[\n");
        let mut seen = BTreeSet::new();
        for resource in resources {
            let name = &resource.path;
            let origin = &resource.origin;
            if name.contains(['\\', ':', '\0'])
                || name.split('/').any(|part| matches!(part, "" | "." | ".."))
                || !seen.insert(name)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid or duplicate resource path {name:?}"),
                ));
            }
            let destination = path.join("resources").join(name);
            let parent = destination
                .parent()
                .ok_or_else(|| io::Error::other("resource path has no parent"))?;
            fs::create_dir_all(parent)?;
            fs::write(destination, &resource.bytes)?;
            let relative = format!("../resources/{name}");
            add(
                &mut inputs,
                format_args!(
                    "runtime::PackedResource {{path:{name:?},origin:{origin:?},bytes:include_bytes!({relative:?})}},\n"
                ),
            );
        }
        inputs.push_str("];\nconst APP_CLASSPATH: &[runtime::ClasspathClass] = &[\n");
        for (binary_name, entry) in classpath {
            add(
                &mut inputs,
                format_args!(
                    "runtime::ClasspathClass {{binary_name:{binary_name:?},entry:{entry:?}}},\n"
                ),
            );
        }
        inputs.push_str("];\n");
        fs::write(path.join("src/app-inputs.rs"), inputs)
    }
}

/// Lower attributed HIR and link the runtime packages used by the program.
pub fn generate(program: &Program, registry: &Registry) -> Result<Generated, Vec<Diagnostic>> {
    let (links, unlinked, mut errors) = adapter::Links::plan(program, registry);
    errors.extend(crate::registry::constant_diagnostics(program, registry));
    let metadata = match metadata::collect(program, registry) {
        Ok(metadata) => metadata,
        Err(diagnostics) => {
            errors.extend(diagnostics);
            metadata::Metadata::default()
        }
    };
    let codegen = Codegen::new(program, registry, &unlinked, &mut errors);
    let lowering = codegen.lower(program, links, metadata, &mut errors);
    match lowering {
        Ok(result) if errors.is_empty() => Ok(result),
        Ok(_) => Err(errors),
        Err(diagnostic) => {
            errors.push(diagnostic);
            Err(errors)
        }
    }
}

struct Class<'a> {
    node: &'a Node,
    file: &'a str,
    parent: Option<&'a str>,
    interfaces: Vec<&'a str>,
    methods: Vec<&'a Node>,
    fields: Vec<&'a Node>,
    blocks: Vec<&'a Node>,
    enum_body: bool,
    outer: Option<&'a str>,
    captures: BTreeMap<&'a str, &'a str>,
    anonymous: bool,
}

struct Codegen<'a> {
    registry: &'a Registry,
    unlinked: &'a BTreeSet<Key>,
    classes: BTreeMap<&'a str, Class<'a>>,
    members: BTreeMap<&'a str, (&'a Node, usize)>,
    class_names: BTreeMap<&'a str, (&'a str, &'a str)>,
}

fn kids<'a>(n: &'a Node, role: &'a str) -> impl Iterator<Item = &'a Node> {
    n.children
        .iter()
        .filter(move |edge| edge.role == role)
        .map(|edge| &edge.node)
}
fn flags(n: &Node, flag: &str) -> bool {
    n.child("Modifiers")
        .unwrap_or(n)
        .properties
        .get("Flags")
        .is_some_and(|s| s.split(',').any(|x| x == flag))
}
fn sym(n: &Node) -> Option<&Symbol> {
    n.symbol.as_ref()
}
fn ty(n: &Node) -> &str {
    n.erased_type.as_deref().unwrap_or("void")
}
fn method_return(n: &Node) -> &str {
    n.child("ReturnType").map_or("void", ty)
}
fn id(n: &Node) -> Option<&str> {
    sym(n).map(|s| s.id.as_str())
}
fn constructor(n: &Node) -> bool {
    sym(n).is_some_and(|symbol| symbol.kind == "CONSTRUCTOR")
}
fn declaration_kind(n: &Node) -> bool {
    matches!(
        n.kind.as_str(),
        "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE"
    )
}

impl<'a> Codegen<'a> {
    fn new(
        program: &'a Program,
        registry: &'a Registry,
        unlinked: &'a BTreeSet<Key>,
        errors: &mut Vec<Diagnostic>,
    ) -> Self {
        let mut this = Self {
            registry,
            unlinked,
            classes: BTreeMap::new(),
            members: BTreeMap::new(),
            class_names: program
                .units
                .iter()
                .flat_map(|unit| unit.tree.walk())
                .filter_map(sym)
                .filter_map(|symbol| {
                    Some((
                        symbol.id.as_str(),
                        (symbol.binary_name.as_deref()?, symbol.name.as_str()),
                    ))
                })
                .collect(),
        };
        for unit in &program.units {
            for n in kids(&unit.tree, "TypeDecls") {
                if n.kind != "EMPTY_STATEMENT"
                    && let Err(error) = this.add_class(n, &unit.path, nested::Context::Top)
                {
                    errors.push(error);
                }
            }
            if let Some(module) = unit.tree.child("Module") {
                errors.push(Diagnostic::at(module, &unit.path, "Java modules"));
            }
        }
        this
    }

    fn symbolic(&self, node: &Node, symbol: &Symbol) -> bool {
        Key::from_node(node, symbol).is_some_and(|key| self.unlinked.contains(&key))
    }

    fn externally_linked_type(&self, name: &str) -> bool {
        let key = Key {
            kind: Kind::Type,
            symbol: name.into(),
            descriptor: None,
        };
        self.registry.get(&key).is_some() || self.unlinked.contains(&key)
    }

    fn add_class(
        &mut self,
        node: &'a Node,
        file: &'a str,
        context: nested::Context<'a>,
    ) -> Lower<()> {
        if node.kind == "ANNOTATION_TYPE" {
            return Ok(());
        }
        if !matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "RECORD" | "ENUM"
        ) {
            return Err(Diagnostic::at(
                node,
                file,
                format!("{} class declaration", node.kind),
            ));
        }
        if flags(node, "sealed") || flags(node, "non-sealed") {
            return Err(Diagnostic::at(node, file, "sealed type lowering"));
        }
        let class =
            id(node).ok_or_else(|| Diagnostic::at(node, file, "unbound class declaration"))?;
        let enum_body = matches!(context, nested::Context::EnumConstant(_));
        let anonymous = matches!(context, nested::Context::Anonymous { .. });
        let parent = match context {
            nested::Context::EnumConstant(parent) => Some(parent),
            nested::Context::Anonymous {
                interface: false,
                base,
                ..
            } => Some(base),
            nested::Context::Anonymous {
                interface: true, ..
            } => Some("java.lang.Object"),
            _ => match node.kind.as_str() {
                "RECORD" => Some("java.lang.Record"),
                "ENUM" => Some("java.lang.Enum"),
                _ => node.child("ExtendsClause").map(ty),
            },
        };
        let mut interfaces: Vec<_> = kids(node, "ImplementsClause").map(ty).collect();
        if let nested::Context::Anonymous {
            interface: true,
            base,
            ..
        } = context
        {
            interfaces.push(base);
        }
        let mut def = Class {
            node,
            file,
            parent,
            interfaces,
            methods: Vec::new(),
            fields: Vec::new(),
            blocks: Vec::new(),
            enum_body,
            outer: context.outer(node),
            captures: if matches!(
                context,
                nested::Context::Local(_) | nested::Context::Anonymous { .. }
            ) {
                nested::capture_set(node)
            } else {
                BTreeMap::new()
            },
            anonymous,
        };
        for m in kids(node, "Members") {
            match m.kind.as_str() {
                "EMPTY_STATEMENT" => (),
                "BLOCK" => {
                    let is_static = m.properties.get("Static").is_some_and(|s| s == "true");
                    self.discover_nested(m, file, (!is_static).then_some(class))?;
                    def.blocks.push(m);
                }
                _ if declaration_kind(m) => {
                    self.add_class(m, file, nested::Context::Member(class))?
                }
                "VARIABLE" | "METHOD" => {
                    let key = id(m)
                        .ok_or_else(|| Diagnostic::at(m, file, "unbound member declaration"))?;
                    let index = self.members.len();
                    if self.members.insert(key, (m, index)).is_some() {
                        return Err(Diagnostic::at(m, file, "duplicate erased member"));
                    }
                    if m.kind == "METHOD" {
                        if let Some(body) = m.child("Body") {
                            self.discover_nested(
                                body,
                                file,
                                (!flags(m, "static")).then_some(class),
                            )?;
                        }
                        def.methods.push(m);
                    } else {
                        if enum_class::is_constant(m)
                            && let Some(body) = m
                                .child("Initializer")
                                .and_then(|init| init.child("ClassBody"))
                        {
                            self.add_class(body, file, nested::Context::EnumConstant(class))?;
                        } else if let Some(init) = m.child("Initializer") {
                            self.discover_nested(
                                init,
                                file,
                                (!enum_class::static_field(m) && node.kind != "INTERFACE")
                                    .then_some(class),
                            )?;
                        }
                        def.fields.push(m);
                    }
                }
                _ => return Err(Diagnostic::at(m, file, format!("class member {}", m.kind))),
            }
        }
        if self.classes.insert(class, def).is_some() {
            return Err(Diagnostic::at(
                node,
                file,
                "non-unique attributed local class identity",
            ));
        }
        Ok(())
    }

    fn lower(
        self,
        program: &Program,
        links: adapter::Links<'_>,
        metadata: metadata::Metadata,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Lower<Generated> {
        let shared_runtime = links.shared_runtime();
        let dependencies = links
            .cargo(self.registry)
            .map_err(|error| Diagnostic::configuration(error.to_string()))?;
        let runtime = if shared_runtime {
            "pub use ultrafast_translate::runtime;"
        } else {
            "pub mod runtime;"
        };
        let annotations = metadata.table;
        let annotation_hooks = metadata.hooks;
        // The template and generated glue use uniform internal signatures so a
        // source program without a feature need not reference its helpers.
        let mut out = format!(
            "#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_mut, unreachable_code, unused_braces)]\n{runtime}\n{SUPPORT}\n"
        );
        out.push_str(&self.spel());
        let mut mains = Vec::new();
        let mut layouts = String::new();
        let mut methods = links.methods;
        let mut virtuals = String::new();
        let mut initializers = String::new();
        let mut starts = String::new();
        let mut parents = links.setup;
        let mut app_host = host::Host::default();
        app_host.anonymous(&self, program);
        let declarations = program
            .declarations
            .iter()
            .map(|decl| (decl.name.as_str(), decl))
            .collect::<BTreeMap<_, _>>();
        for (class, (binary, simple)) in &self.class_names {
            // Most top-level names need no runtime table entry.
            if class != binary || class.rsplit('.').next() != Some(*simple) {
                add(
                    &mut parents,
                    format_args!("h.set_class_names({class:?},{binary:?},{simple:?});\n"),
                );
            }
        }
        for (&name, class) in &self.classes {
            app_host.class(&self, name, class);
            let class_result = (|| -> Lower<()> {
                let mut emitter = Emitter {
                    cg: &self,
                    file: class.file,
                    class: name,
                    ret: "void".into(),
                    yield_type: None,
                    serial: 0,
                    class_number: self
                        .classes
                        .keys()
                        .position(|c| *c == name)
                        .unwrap_or_default(),
                    locals: BTreeMap::new(),
                    closures: Vec::new(),
                };
                if let Some(parent) = class.parent
                    && !self.classes.contains_key(parent)
                    && !self.externally_linked_type(parent)
                    && !matches!(
                        parent,
                        "java.lang.Object"
                            | "java.lang.Record"
                            | "java.lang.Enum"
                            | "java.lang.Throwable"
                            | "java.lang.Exception"
                            | "java.lang.RuntimeException"
                    )
                {
                    return Err(
                        emitter.unsupported(class.node, format!("external superclass {parent}"))
                    );
                }
                for interface in &class.interfaces {
                    if !self.classes.contains_key(interface)
                        && !self.externally_linked_type(interface)
                        && !matches!(
                            *interface,
                            "java.io.Serializable"
                                | "java.lang.Cloneable"
                                | "java.lang.AutoCloseable"
                                | "java.lang.Iterable"
                                | "java.util.Iterator"
                        )
                    {
                        return Err(emitter
                            .unsupported(class.node, format!("external interface {interface}")));
                    }
                }
                if class
                    .parent
                    .and_then(|parent| self.classes.get(parent))
                    .is_some_and(|parent| parent.outer.is_some() || !parent.captures.is_empty())
                {
                    return Err(emitter
                        .unsupported(class.node, "subclass of a captured or enclosing class"));
                }
                let direct_parents = class
                    .parent
                    .into_iter()
                    .chain(class.interfaces.iter().copied())
                    .collect::<Vec<_>>();
                add(
                    &mut parents,
                    format_args!("h.set_parents({name:?}, &{direct_parents:?});\n"),
                );
                let mut fields = Vec::new();
                let mut lineage = Some(name);
                while let Some(current) = lineage.and_then(|p| self.classes.get(p)) {
                    let declaration = id(current.node).unwrap_or_default();
                    nested::fields(declaration, current, &mut fields);
                    if current.node.kind == "ENUM" && !current.enum_body {
                        fields.push(
                            "runtime::Field::new(\"$enum_name\", \"java.lang.String\")".into(),
                        );
                        fields.push("runtime::Field::new(\"$enum_ordinal\", \"int\")".into());
                    }
                    for field in &current.fields {
                        if !enum_class::static_field(field) {
                            fields.push(format!(
                                "runtime::Field::new({:?}, {:?})",
                                id(field).unwrap_or_default(),
                                ty(field)
                            ));
                        }
                    }
                    lineage = current.parent;
                }
                add(
                    &mut layouts,
                    format_args!("{name:?} => h.object({name:?}, &[{}]),\n", fields.join(",")),
                );
                let inum = emitter.class_number;
                add(
                    &mut initializers,
                    format_args!("{name:?} => init_{inum}(h),\n"),
                );
                let mut statics = String::new();
                let mut instance = String::new();
                let mut enum_ordinal = 0;
                // Iterate HIR members in source order, not map order.
                for member in kids(class.node, "Members") {
                    if member.kind == "VARIABLE" {
                        if flags(member, "volatile") {
                            return Err(emitter.unsupported(member, "volatile field"));
                        }
                        let key = id(member).unwrap_or_default();
                        let static_field =
                            enum_class::static_field(member) || class.node.kind == "INTERFACE";
                        if static_field {
                            let default = if let Some(c) = &member.constant {
                                emitter.constant(member, c)?
                            } else {
                                format!("Value::default_for({:?})", ty(member))
                            };
                            add(
                                &mut parents,
                                format_args!("let v = {default}; h.set_static({key:?}, v);\n"),
                            );
                        }
                        let expr = if enum_class::is_constant(member) {
                            let expr = enum_class::initialize(&mut emitter, member, enum_ordinal)?;
                            enum_ordinal += 1;
                            Some(expr)
                        } else if (member.constant.is_none() || !static_field)
                            && let Some(init) = member.child("Initializer")
                        {
                            Some(emitter.value_as(init, ty(member))?)
                        } else {
                            None
                        };
                        if let Some(expr) = expr {
                            if static_field {
                                add(
                                    &mut statics,
                                    format_args!("let v = {expr}; h.set_static({key:?},v);\n"),
                                );
                            } else {
                                add(
                                    &mut instance,
                                    format_args!("let v = {expr}; h.put(this,{key:?},v)?;\n"),
                                );
                            }
                        }
                    } else if member.kind == "BLOCK" {
                        let body = emitter.stmt(member, None)?;
                        let output = if member.properties.get("Static").is_some_and(|s| s == "true")
                        {
                            &mut statics
                        } else {
                            &mut instance
                        };
                        add(output, format_args!("let _ = {body}?;\n"));
                    }
                }
                // JLS 12.4.1: initialization of a class must also initialize all
                // default-bearing superinterfaces (including inherited ones).
                let mut dependencies = String::new();
                if let Some(parent) = class.parent {
                    add(
                        &mut dependencies,
                        format_args!("initialize(h,{parent:?})?;\n"),
                    );
                }
                if class.node.kind != "INTERFACE" {
                    let mut seen = BTreeSet::new();
                    for interface in &class.interfaces {
                        self.default_initializers(interface, &mut seen, &mut dependencies);
                    }
                }
                add(
                    &mut out,
                    format_args!(
                        "fn init_{inum}(h: &mut Heap) -> JavaResult<()> {{\n let this = Value::Null;\n h.initialize({name:?}, |h| {{\n{dependencies}{statics}Ok(())\n}})\n}}\n"
                    ),
                );
                add(
                    &mut out,
                    format_args!(
                        "fn fields_{inum}(h: &mut Heap,this: Value) -> JavaResult<()> {{\n{instance}Ok(())\n}}\n"
                    ),
                );
                let enum_base = class.node.kind == "ENUM" && !class.enum_body;
                if enum_base {
                    enum_class::methods(class, name, &mut methods);
                }
                if (class.node.kind == "CLASS" && !class.anonymous || enum_base)
                    && !class.methods.iter().any(|m| constructor(m))
                {
                    let key = format!("{name}#<init>()");
                    let parent = class.parent.unwrap_or("java.lang.Object");
                    if !self.has_default_constructor(parent) {
                        return Err(
                            emitter.unsupported(class.node, "implicit superclass constructor")
                        );
                    }
                    let parent = format!("{parent}#<init>()");
                    add(
                        &mut methods,
                        format_args!(
                            "{key:?} => {{ call(h,this,{parent:?},&[],false)?; fields_{inum}(h,this)?; Ok(Value::Void) }},\n"
                        ),
                    );
                }
                if class.node.kind == "RECORD" {
                    record::implicit(&emitter, class, &mut methods, &mut virtuals)?;
                }
                for method in &class.methods {
                    let result = (|| -> Lower<()> {
                        let key = id(method).unwrap_or_default();
                        let (_, number) = self.members[key];
                        if flags(method, "native") {
                            return Err(emitter.unsupported(method, "native method"));
                        }
                        let symbol = sym(method);
                        let declaration = declarations.get(name).and_then(|decl| {
                            let symbol = symbol?;
                            decl.methods.iter().find(|meta| {
                                meta.name == symbol.name
                                    && Some(meta.descriptor.as_str())
                                        == symbol.descriptor.as_deref()
                            })
                        });
                        let hooks = declaration.map_or_else(Vec::new, |decl| {
                            app_metadata::interceptors(self.registry, &decl.declaration.annotations)
                        });
                        if !hooks.is_empty()
                            && (constructor(method)
                                || method.child("Body").is_none() && class.node.kind != "INTERFACE")
                        {
                            return Err(emitter.unsupported(
                                method,
                                "interception on a constructor or abstract class declaration",
                            ));
                        }
                        if let Some(body) = method.child("Body") {
                            emitter.locals.clear();
                            emitter.ret = method_return(method).into();
                            let mut setup = String::from("let this = h.proxy_target(this);\n");
                            for (i, p) in kids(method, "Parameters").enumerate() {
                                let binding = emitter.local(p)?;
                                add(&mut setup, format_args!("let mut {binding} = args[{i}];\n"));
                            }
                            let is_static = flags(method, "static");
                            if is_static && hooks.is_empty() {
                                add(&mut setup, format_args!("initialize(h,{name:?})?;\n"));
                            }
                            let stores = if class.node.kind == "RECORD" {
                                record::compact(&mut emitter, class, method, body, &mut setup)?
                            } else {
                                String::new()
                            };
                            let body = if constructor(method) {
                                emitter.ctor_body(
                                    body,
                                    class.parent.unwrap_or("java.lang.Object"),
                                    inum,
                                )?
                            } else {
                                emitter.stmt(body, None)?
                            };
                            let body = if flags(method, "synchronized") {
                                let monitor = if flags(method, "static") {
                                    format!("h.class_object({name:?})")
                                } else {
                                    "this".to_owned()
                                };
                                format!(
                                    "{{ let monitor = {monitor}; h.monitor(monitor,|h| {body}) }}"
                                )
                            } else {
                                body
                            };
                            let function = if let Some(declaration) = declaration
                                && !hooks.is_empty()
                            {
                                let body_fn = format!("intercepted_body_{number}");
                                let parameter_types = host::parameter_types(key);
                                let method_name = &declaration.name;
                                let descriptor = &declaration.descriptor;
                                let initialize = if is_static {
                                    format!("initialize(h,{name:?})?;")
                                } else {
                                    String::new()
                                };
                                let receiver = if is_static {
                                    "if this != Value::Null { return Err(h.throw(\"java.lang.VerifyError\")); }".into()
                                } else {
                                    format!("host_receiver(h,{name:?},Some(this),false)?;")
                                };
                                add(
                                    &mut out,
                                    format_args!(
                                        r#"fn method_{number}(h:&mut Heap,this:Value,args:&[Value])->JavaResult {{
                                    {initialize}
                                    let id = runtime::MemberId {{ class:{name:?},name:{method_name:?},descriptor:{descriptor:?} }};
                                    h.run_interceptors(id,this,args,&{hooks:?},&mut |h,this,args| {{
                                        host_args(h,&{parameter_types:?},args)?;
                                        {receiver}
                                        {body_fn}(h,this,args)
                                    }})
                                }}
                                "#
                                    ),
                                );
                                body_fn
                            } else {
                                format!("method_{number}")
                            };
                            add(
                                &mut out,
                                format_args!(
                                    "fn {function}(h:&mut Heap,this:Value,args:&[Value])->JavaResult {{\n{setup}\nmatch {body}? {{ Flow::Next=>{{ {stores} Ok(Value::Void) }}, Flow::Return(v)=>Ok(v), _=>Err(h.throw(\"java.lang.VerifyError\")) }}\n}}\n"
                                ),
                            );
                            add(
                                &mut methods,
                                format_args!("{key:?} => method_{number}(h, this, args),\n"),
                            );
                            if class.node.kind == "INTERFACE"
                                && flags(method, "default")
                                && let Some((_, slot)) = key.split_once('#')
                            {
                                add(
                                    &mut parents,
                                    format_args!(
                                        "h.register_virtual({name:?},{slot:?},method_{number});\n"
                                    ),
                                );
                            }
                            if flags(method, "public")
                                && flags(method, "static")
                                && sym(method).and_then(|s| s.descriptor.as_deref())
                                    == Some("([Ljava/lang/String;)V")
                                && method.name.as_deref() == Some("main")
                            {
                                mains.push(name.to_owned());
                                add(
                                    &mut starts,
                                    format_args!(
                                        "{name:?} => call(h,Value::Null,{key:?},&[argv],false),\n"
                                    ),
                                );
                            }
                        } else if class.node.kind == "INTERFACE" {
                            let symbol = sym(method).ok_or_else(|| {
                                emitter.unsupported(method, "unbound interface method")
                            })?;
                            let descriptor = symbol.descriptor.as_deref().ok_or_else(|| {
                                emitter.unsupported(method, "interface method without descriptor")
                            })?;
                            let (_, slot) = key.split_once('#').ok_or_else(|| {
                                emitter.unsupported(method, "interface method without erased slot")
                            })?;
                            let method_name = &symbol.name;
                            let id = format!(
                                "runtime::MemberId {{ class:{name:?},name:{method_name:?},descriptor:{descriptor:?} }}"
                            );
                            add(
                                &mut parents,
                                format_args!("h.register_abstract_slot({slot:?},{id});\n"),
                            );
                            add(
                                &mut methods,
                                format_args!("{key:?} => h.invoke_abstract({id},this,args),\n"),
                            );
                        } else if !flags(method, "abstract") {
                            return Err(emitter.unsupported(method, "method without a Java body"));
                        }
                        Ok(())
                    })();
                    if let Err(error) = result {
                        diagnostics.push(error);
                    }
                }
                for functional::Closure {
                    class,
                    method,
                    function,
                    source,
                    defaults,
                } in emitter.closures
                {
                    let key = format!("{class}#{method}");
                    out.push_str(&source);
                    add(
                        &mut virtuals,
                        format_args!("({class:?}, {method:?}) => {key:?},\n"),
                    );
                    add(
                        &mut methods,
                        format_args!("{key:?} => {function}(h,this,args),\n"),
                    );
                    for (signature, implementation) in defaults {
                        add(
                            &mut virtuals,
                            format_args!("({class:?}, {signature:?}) => {implementation:?},\n"),
                        );
                    }
                }
                if matches!(class.node.kind.as_str(), "CLASS" | "RECORD" | "ENUM") {
                    let mut table = self.virtual_table(name)?;
                    self.bridges(name, &mut table, &mut methods, &mut virtuals);
                    for (sig, implementation) in table {
                        add(
                            &mut virtuals,
                            format_args!("({name:?}, {sig:?}) => {implementation:?},\n"),
                        );
                    }
                }
                Ok(())
            })();
            if let Err(error) = class_result {
                diagnostics.push(error);
            }
        }
        out.push_str(&format!(r#"
fn initialize(h: &mut Heap, class: &str) -> JavaResult<()> {{ match class {{ {initializers} _ => Ok(()) }} }}
fn allocate(h: &mut Heap, class: &str) -> JavaResult {{
    initialize(h,class)?;
    Ok(match class {{ {layouts} _ => h.object(class,&[]) }})
}}
fn call(h: &mut Heap, this: Value, id: &str, args: &[Value], virtual_call: bool) -> JavaResult {{
    if virtual_call {{
        let sig = id.split_once('#').map_or(id, |(_,sig)| sig);
        dispatch_virtual(h, this, sig, id, args)
    }} else {{
        call_direct(h, this, id, args)
    }}
}}
fn call_direct(h: &mut Heap, this: Value, id: &str, args: &[Value]) -> JavaResult {{
    match id {{ {methods} _ => intrinsic_call(h,this,id,args) }}
}}
fn dispatch_virtual(h: &mut Heap, this: Value, sig: &str, fallback: &str, args: &[Value]) -> JavaResult {{
    if this == Value::Null {{ return Err(h.throw("java.lang.NullPointerException")); }}
    let Some(class) = h.class(h.proxy_target(this)) else {{ return Err(h.throw("java.lang.VerifyError")); }};
    let id = match (class, sig) {{
        {virtuals}
        ("java.lang.String", "equals(java.lang.Object)") => "java.lang.String#equals(java.lang.Object)",
        ("java.lang.String", "hashCode()") => "java.lang.String#hashCode()",
        ("java.lang.String", "toString()") => "java.lang.String#toString()",
        _ => {{
            if let Some(native) = h.native_virtual(this,sig) {{ return native(h,this,args); }}
            if fallback == sig && let Some(stub) = h.invoke_abstract_slot(this,sig,args) {{ return stub; }}
            if h.is_instance(this, "java.lang.Throwable") {{
                match sig {{
                    "toString()" => "java.lang.Throwable#toString()",
                    "getLocalizedMessage()" => "java.lang.Throwable#getLocalizedMessage()",
                    "getMessage()" => "java.lang.Throwable#getMessage()",
                    "getCause()" => "java.lang.Throwable#getCause()",
                    "getSuppressed()" => "java.lang.Throwable#getSuppressed()",
                    _ => fallback,
                }}
            }} else {{ fallback }}
        }},
    }};
    call_direct(h, this, id, args)
}}
/// Object-safe dispatch for runtime crates that hold an execution's heap.
#[derive(Debug)]
pub struct GeneratedDispatch;
impl runtime::JavaDispatch for GeneratedDispatch {{
    fn invoke_virtual(&self, h: &mut Heap, receiver: Value, slot: &str, args: &[Value]) -> JavaResult {{
        let parameters = slot.split_once('(').and_then(|(_, tail)| tail.strip_suffix(')'));
        if parameters.is_none_or(|p| (if p.is_empty() {{ 0 }} else {{ p.split(',').count() }}) != args.len()) {{
            return Err(h.throw("java.lang.VerifyError"));
        }}
        let fallback = match slot {{
            "equals(java.lang.Object)" => "java.lang.Object#equals(java.lang.Object)",
            "hashCode()" => "java.lang.Object#hashCode()",
            "toString()" => "java.lang.Object#toString()",
            "compareTo(java.lang.Object)" => "java.lang.Comparable#compareTo(java.lang.Object)",
            _ => slot,
        }};
        dispatch_virtual(h, receiver, slot, fallback, args)
    }}
}}
/// Class-file-equivalent declaration metadata, tagged with its retention.
pub const ANNOTATIONS: &[runtime::AnnotationSite] = &[{annotations}];
fn new_heap() -> JavaResult<Heap> {{
    let mut heap = Heap::with_dispatch(&GeneratedDispatch);
    heap.install_app_dispatch(&GeneratedDispatch, &APP_METADATA);
    let h = &mut heap;
    {parents}
    {annotation_hooks}
    Ok(heap)
}}
/// Run one of the public Java main methods in a fresh Java heap.
pub fn run(class:&str,args:&[String]) -> Result<(),String> {{
    let mut host = new_host().map_err(|e| format!("Java heap setup failed: {{e:?}}"))?;
    let h = host.heap();
    let argv = h.array("java.lang.String", i32::try_from(args.len()).map_err(|_| "too many Java arguments")?).map_err(|e| format!("{{:?}}", e))?;
    for (i,arg) in args.iter().enumerate() {{
        let v = h.string(arg.encode_utf16().collect());
        h.array_put(argv,i as i32,v).map_err(|e| format!("{{:?}}",e))?;
    }}
    let result = match class {{ {starts} _ => return Err(format!("No translated main class: {{class}}")) }};
    result.map_err(|Thrown(e)| format!("Uncaught Java exception: {{}}", h.class(e).unwrap_or("java.lang.Throwable")))?;
    if let Some((context, launch)) = h.take_launch() {{ launch(host, context)?; }}
    Ok(())
}}
"#));
        out.push_str(&app_metadata::emit(&self, program, diagnostics));
        out.push_str(&app_host.emit());
        Ok(Generated {
            lib: out,
            mains,
            dependencies,
            shared_runtime,
            classpath: program
                .declarations
                .iter()
                .filter_map(|class| {
                    let ultrafast_javac::hir::DeclarationOrigin::Classpath { entry } =
                        &class.declaration.origin
                    else {
                        return None;
                    };
                    Some((class.binary_name.clone(), entry.clone()))
                })
                .collect(),
            preflight: links.preflight.into_iter().map(str::to_owned).collect(),
            aot: links.aot.into_iter().map(str::to_owned).collect(),
        })
    }

    fn has_default_constructor(&self, class: &str) -> bool {
        self.classes.get(class).is_none_or(|def| {
            !def.methods.iter().any(|m| constructor(m))
                || self
                    .members
                    .contains_key(format!("{class}#<init>()").as_str())
        })
    }

    fn default_initializers(
        &self,
        interface: &str,
        seen: &mut BTreeSet<&'a str>,
        out: &mut String,
    ) {
        if let Some((&name, class)) = self.classes.get_key_value(interface) {
            if !seen.insert(name) {
                return;
            }
            for interface in &class.interfaces {
                self.default_initializers(interface, seen, out);
            }
            if class.methods.iter().any(|m| flags(m, "default")) {
                add(out, format_args!("initialize(h,{name:?})?;\n"));
            }
        }
    }

    fn virtual_table(&self, name: &'a str) -> Lower<BTreeMap<&'a str, &'a str>> {
        let mut result = BTreeMap::new();
        let mut interfaces = BTreeSet::new();
        let mut current = Some(name);
        while let Some(class) = current.and_then(|name| self.classes.get(name)) {
            for method in &class.methods {
                if constructor(method)
                    || flags(method, "static")
                    || flags(method, "private")
                    || method.child("Body").is_none()
                {
                    continue;
                }
                if let Some((_, sig)) = id(method).and_then(|s| s.split_once('#')) {
                    result.entry(sig).or_insert(id(method).unwrap_or_default());
                }
            }
            for interface in &class.interfaces {
                self.collect_interfaces(interface, &mut interfaces);
            }
            current = class.parent;
        }
        let mut candidates = BTreeMap::<&str, Vec<(&str, &str)>>::new();
        for interface in interfaces {
            if let Some(def) = self.classes.get(interface) {
                for method in &def.methods {
                    if flags(method, "default")
                        && let Some((_, sig)) = id(method).and_then(|s| s.split_once('#'))
                    {
                        candidates
                            .entry(sig)
                            .or_default()
                            .push((interface, id(method).unwrap_or_default()));
                    }
                }
            }
        }
        for (sig, methods) in candidates {
            if result.contains_key(sig) {
                continue;
            }
            for &(owner, method) in &methods {
                if !methods.iter().any(|&(other, _)| {
                    let mut ancestors = BTreeSet::new();
                    self.collect_interfaces(other, &mut ancestors);
                    other != owner && ancestors.contains(owner)
                }) {
                    result.insert(sig, method);
                    break;
                }
            }
        }
        Ok(result)
    }

    fn collect_interfaces(&self, name: &'a str, result: &mut BTreeSet<&'a str>) {
        if result.insert(name)
            && let Some(def) = self.classes.get(name)
        {
            for interface in &def.interfaces {
                self.collect_interfaces(interface, result);
            }
        }
    }
}

struct Emitter<'a, 'b> {
    cg: &'b Codegen<'a>,
    file: &'a str,
    class: &'a str,
    ret: String,
    yield_type: Option<String>,
    serial: usize,
    class_number: usize,
    locals: BTreeMap<String, String>,
    closures: Vec<functional::Closure<'a>>,
}

impl Emitter<'_, '_> {
    fn unsupported(&self, n: &Node, what: impl Into<String>) -> Diagnostic {
        Diagnostic::at(n, self.file, what)
    }
    fn required<'n>(&self, n: &'n Node, role: &str) -> Lower<&'n Node> {
        n.child(role)
            .ok_or_else(|| self.unsupported(n, format!("{} without {role}", n.kind)))
    }
    fn fresh(&mut self) -> String {
        let name = format!("v{}", self.serial);
        self.serial += 1;
        name
    }
    fn local(&mut self, n: &Node) -> Lower {
        let key = id(n).ok_or_else(|| self.unsupported(n, "unbound local"))?;
        let v = self.fresh();
        self.locals.insert(key.into(), v.clone());
        Ok(v)
    }
}

fn add(out: &mut String, args: std::fmt::Arguments<'_>) {
    // Writing to String via fmt cannot fail.
    let _ = out.write_fmt(args);
}
