use super::{Class, Codegen, add, constructor, enum_class, flags, id, record, sym, ty};

const SUPPORT: &str = include_str!("../generated_host.rs.in");

#[derive(Default)]
pub(super) struct Host {
    constructors: String,
    methods: String,
    fields: String,
    non_instantiable: Vec<String>,
}

impl Host {
    pub(super) fn class(&mut self, cg: &Codegen<'_>, name: &str, class: &Class<'_>) {
        let instantiable = matches!(class.node.kind.as_str(), "CLASS" | "RECORD")
            && !flags(class.node, "abstract")
            && !class.enum_body;
        if !instantiable {
            self.non_instantiable.push(name.to_owned());
        }
        for method in &class.methods {
            let Some(symbol) = sym(method) else { continue };
            let Some(descriptor) = symbol.descriptor.as_deref() else {
                continue;
            };
            if constructor(method) {
                if instantiable {
                    self.constructor(name, class, descriptor, &symbol.id);
                }
            } else {
                let is_static = flags(method, "static");
                self.method(
                    name,
                    &symbol.name,
                    descriptor,
                    &symbol.id,
                    is_static,
                    !is_static && !flags(method, "private"),
                );
            }
        }
        if instantiable
            && class.node.kind == "CLASS"
            && !class.anonymous
            && !class.methods.iter().any(|node| constructor(node))
        {
            self.constructor(name, class, "()V", &format!("{name}#<init>()"));
        }
        if class.node.kind == "RECORD" {
            let parts = record::components(class);
            let key = record::canonical(name, &parts);
            if !cg.members.contains_key(key.as_str()) {
                let descriptors = parts
                    .iter()
                    .filter_map(|part| sym(part)?.descriptor.as_deref())
                    .collect::<String>();
                self.constructor(name, class, &format!("({descriptors})V"), &key);
            }
            for part in parts {
                if let Some(symbol) = sym(part)
                    && let Some(descriptor) = &symbol.descriptor
                {
                    let key = format!("{name}#{}()", symbol.name);
                    if !cg.members.contains_key(key.as_str()) {
                        self.method(
                            name,
                            &symbol.name,
                            &format!("(){descriptor}"),
                            &key,
                            false,
                            true,
                        );
                    }
                }
            }
            for (method, descriptor, slot) in [
                (
                    "equals",
                    "(Ljava/lang/Object;)Z",
                    "equals(java.lang.Object)",
                ),
                ("hashCode", "()I", "hashCode()"),
                ("toString", "()Ljava/lang/String;", "toString()"),
            ] {
                let key = format!("{name}#{slot}");
                if !cg.members.contains_key(key.as_str()) {
                    self.method(name, method, descriptor, &key, false, true);
                }
            }
        }
        if class.node.kind == "ENUM" && !class.enum_body {
            let binary = cg
                .class_names
                .get(name)
                .map_or(name, |(binary, _)| binary)
                .replace('.', "/");
            self.method(
                name,
                "values",
                &format!("()[L{binary};"),
                &format!("{name}#values()"),
                true,
                false,
            );
            self.method(
                name,
                "valueOf",
                &format!("(Ljava/lang/String;)L{binary};"),
                &format!("{name}#valueOf(java.lang.String)"),
                true,
                false,
            );
        }
        for field in &class.fields {
            let Some(symbol) = sym(field) else { continue };
            let Some(descriptor) = symbol.descriptor.as_deref() else {
                continue;
            };
            let field_name = &symbol.name;
            let key = &symbol.id;
            let is_static = enum_class::static_field(field) || class.node.kind == "INTERFACE";
            let is_final = flags(field, "final")
                || class.node.kind == "INTERFACE"
                || enum_class::is_constant(field)
                || class.node.kind == "RECORD" && !is_static;
            let constant = is_static && is_final && field.constant.is_some();
            let field_type = ty(field);
            add(
                &mut self.fields,
                format_args!(
                    "({name:?},{field_name:?},{descriptor:?}) => ({key:?},{field_type:?},{is_static},{is_final},{constant}),\n"
                ),
            );
        }
    }

    fn method(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        key: &str,
        is_static: bool,
        virtual_call: bool,
    ) {
        let types = parameter_types(key);
        add(
            &mut self.methods,
            format_args!(
                "({class:?},{name:?},{descriptor:?}) => ({key:?},&{types:?},{is_static},{virtual_call}),\n"
            ),
        );
    }

    fn constructor(&mut self, class_name: &str, class: &Class<'_>, descriptor: &str, key: &str) {
        let types = parameter_types(key);
        let outer = class
            .outer
            .map_or_else(|| "None".to_owned(), |outer| format!("Some({outer:?})"));
        let captures = class
            .captures
            .keys()
            .map(|key| {
                (
                    format!("$capture:{key}"),
                    class
                        .node
                        .walk()
                        .filter(|node| id(node) == Some(*key))
                        .find_map(|node| node.erased_type.as_deref())
                        .unwrap_or("java.lang.Object"),
                )
            })
            .collect::<Vec<_>>();
        add(
            &mut self.constructors,
            format_args!(
                "({class_name:?},{descriptor:?}) => ({key:?},&{types:?},{outer},&{captures:?},None),\n"
            ),
        );
    }

    pub(super) fn anonymous(&mut self, cg: &Codegen<'_>, program: &ultrafast_javac::hir::Program) {
        for node in program
            .units
            .iter()
            .flat_map(|unit| unit.tree.walk())
            .filter(|node| node.kind == "NEW_CLASS")
        {
            let Some(name) = node.child("ClassBody").and_then(id) else {
                continue;
            };
            let Some(class) = cg.classes.get(name) else {
                continue;
            };
            if !class.anonymous || class.enum_body {
                continue;
            }
            let Some(ctor) = sym(node) else { continue };
            let Some(descriptor) = ctor.descriptor.as_deref() else {
                continue;
            };
            let Some((_, slot)) = ctor.id.split_once('#') else {
                continue;
            };
            let Some(number) = cg.classes.keys().position(|key| *key == name) else {
                continue;
            };
            let parent = class.parent.unwrap_or("java.lang.Object");
            let key = format!("{parent}#{slot}");
            let types = parameter_types(&key);
            let outer = class
                .outer
                .map_or_else(|| "None".to_owned(), |outer| format!("Some({outer:?})"));
            let captures = class
                .captures
                .keys()
                .map(|key| {
                    (
                        format!("$capture:{key}"),
                        class
                            .node
                            .walk()
                            .filter(|node| id(node) == Some(*key))
                            .find_map(|node| node.erased_type.as_deref())
                            .unwrap_or("java.lang.Object"),
                    )
                })
                .collect::<Vec<_>>();
            add(
                &mut self.constructors,
                format_args!(
                    "({name:?},{descriptor:?}) => ({key:?},&{types:?},{outer},&{captures:?},Some(fields_{number})),\n"
                ),
            );
        }
    }

    pub(super) fn emit(self) -> String {
        let mut impossible = self
            .non_instantiable
            .iter()
            .map(|name| format!("{name:?}"))
            .collect::<Vec<_>>()
            .join(" | ");
        if !impossible.is_empty() {
            impossible.push_str(" => return Err(h.throw(\"java.lang.InstantiationError\")),");
        }
        SUPPORT
            .replace("@@HOST_NON_INSTANTIABLE@@", &impossible)
            .replace("@@HOST_CONSTRUCTORS@@", &self.constructors)
            .replace("@@HOST_METHODS@@", &self.methods)
            .replace("@@HOST_FIELDS@@", &self.fields)
    }
}

pub(super) fn parameter_types(key: &str) -> Vec<&str> {
    key.split_once('(')
        .and_then(|(_, tail)| tail.strip_suffix(')'))
        .filter(|tail| !tail.is_empty())
        .map_or_else(Vec::new, |tail| tail.split(',').collect())
}
