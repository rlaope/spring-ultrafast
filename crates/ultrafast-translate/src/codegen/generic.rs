use super::{Class, Codegen, add, constructor, flags, id, kids, sym, ty};
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_javac::hir::Node;

type Types<'a> = BTreeMap<&'a str, String>;

fn specialized(node: &Node, types: &Types<'_>) -> String {
    if node.kind == "ARRAY_TYPE"
        && let Some(component) = node.child("Type")
    {
        return format!("{}[]", specialized(component, types));
    }
    id(node)
        .and_then(|key| types.get(key))
        .cloned()
        .unwrap_or_else(|| ty(node).into())
}

pub(super) fn parameter(node: &Node, types: &Types<'_>) -> String {
    node.child("Type")
        .map_or_else(|| ty(node).into(), |node| specialized(node, types))
}

pub(super) fn result(node: &Node, types: &Types<'_>) -> String {
    node.child("ReturnType")
        .map_or_else(|| "void".into(), |node| specialized(node, types))
}

pub(super) fn functional_types<'a>(node: &Node, class: &Class<'a>) -> Option<Types<'a>> {
    let variables = kids(class.node, "TypeParameters").collect::<Vec<_>>();
    let mut types = BTreeMap::new();
    if let Some((_, args)) = node.ty.as_deref()?.split_once('<') {
        let args = args.strip_suffix('>')?;
        let mut parts = Vec::new();
        let mut depth = 0;
        let mut start = 0;
        for (i, c) in args.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(&args[start..i]);
                    start = i + 1;
                }
                _ => (),
            }
        }
        parts.push(&args[start..]);
        if parts.len() != variables.len() {
            return None;
        }
        for (var, arg) in variables.into_iter().zip(parts) {
            if arg.contains('?') {
                return None;
            }
            let raw = arg.find('<').map_or(arg, |at| &arg[..at]);
            // The attributed type text does not carry binding IDs inside its
            // arguments. Reject unresolved type variables instead of casting to
            // their source spelling; class relations use typed argument nodes.
            let tail = raw.strip_suffix("[]").unwrap_or(raw);
            if !tail.contains('.') && tail.chars().count() == 1 {
                return None;
            }
            types.insert(id(var)?, raw.into());
        }
    }
    Some(types)
}

impl<'a> Codegen<'a> {
    pub(super) fn bridges(
        &self,
        name: &'a str,
        declared: &mut BTreeMap<&'a str, &'a str>,
        methods: &mut String,
        virtuals: &mut String,
    ) {
        let mut inherited = Vec::new();
        self.generic_ancestors(name, &BTreeMap::new(), &mut BTreeSet::new(), &mut inherited);
        let mut bridges = BTreeSet::new();
        // Comparable is an intrinsic external interface: unlike source
        // interfaces its erased contract is not present in the class table.
        let comparable = std::iter::once((&self.classes[name], BTreeMap::new()))
            .chain(
                inherited
                    .iter()
                    .map(|(class, types)| (*class, types.clone())),
            )
            .find_map(|(class, types)| {
                kids(class.node, "ImplementsClause")
                    .find(|edge| ty(edge) == "java.lang.Comparable")
                    .and_then(|edge| kids(edge, "TypeArguments").next())
                    .map(|arg| specialized(arg, &types))
            });
        if let Some(ty) = comparable {
            let slot = "compareTo(java.lang.Object)";
            let specialized = format!("compareTo({ty})");
            if specialized != slot
                && let Some(&target) = declared.get(specialized.as_str())
            {
                let key = format!("{name}#<bridge>:{slot}");
                add(
                    methods,
                    format_args!(
                        "{key:?} => {{ let arg = adapt(h,args[0],{ty:?})?; call(h,this,{target:?},&[arg],false) }},\n"
                    ),
                );
                add(virtuals, format_args!("({name:?},{slot:?}) => {key:?},\n"));
                bridges.insert(slot);
                declared.remove(slot);
            }
        }
        for (ancestor, types) in inherited {
            if types.is_empty() {
                continue;
            }
            for contract in &ancestor.methods {
                if constructor(contract) || flags(contract, "static") || flags(contract, "private")
                {
                    continue;
                }
                let Some((_, slot)) = id(contract).and_then(|id| id.split_once('#')) else {
                    continue;
                };
                let Some(symbol) = sym(contract) else {
                    continue;
                };
                let specialized = format!(
                    "{}({})",
                    symbol.name,
                    kids(contract, "Parameters")
                        .map(|p| parameter(p, &types))
                        .collect::<Vec<_>>()
                        .join(",")
                );
                if slot == specialized || bridges.contains(slot) {
                    continue;
                }
                if let Some(&target) = declared.get(specialized.as_str()) {
                    let key = format!("{name}#<bridge>:{slot}");
                    let Some(&(implementation, _)) = self.members.get(target) else {
                        continue;
                    };
                    let mut args = String::from("[");
                    for (i, p) in kids(implementation, "Parameters").enumerate() {
                        let ty = ty(p);
                        add(&mut args, format_args!("adapt(h,args[{i}],{ty:?})?,"));
                    }
                    args.push(']');
                    add(
                        methods,
                        format_args!(
                            "{key:?} => {{ let args = {args}; call(h,this,{target:?},&args,false) }},\n"
                        ),
                    );
                    add(virtuals, format_args!("({name:?},{slot:?}) => {key:?},\n"));
                    bridges.insert(slot);
                    declared.remove(slot);
                }
            }
        }
    }

    fn generic_ancestors<'s>(
        &'s self,
        name: &str,
        current: &Types<'a>,
        seen: &mut BTreeSet<&'a str>,
        out: &mut Vec<(&'s Class<'a>, Types<'a>)>,
    ) {
        let Some(class) = self.classes.get(name) else {
            return;
        };
        let direct = class
            .node
            .child("ExtendsClause")
            .into_iter()
            .chain(kids(class.node, "ImplementsClause"));
        for edge in direct {
            let ancestor = ty(edge);
            let Some(ancestor) = self
                .classes
                .get_key_value(ancestor)
                .filter(|(key, _)| seen.insert(key))
            else {
                continue;
            };
            let (&name, class) = ancestor;
            let mut types = BTreeMap::new();
            for (var, arg) in kids(class.node, "TypeParameters").zip(kids(edge, "TypeArguments")) {
                if let Some(key) = id(var) {
                    types.insert(key, specialized(arg, current));
                }
            }
            self.generic_ancestors(name, &types, seen, out);
            out.push((class, types));
        }
    }
}

/// Descriptor of the value actually loaded from an erased declaration. A
/// generic result is checked only where its consumer requires a narrower type.
pub(super) fn erased_storage(node: &Node) -> Option<String> {
    if node.kind == "PARENTHESIZED" {
        return erased_storage(node.child("Expression")?);
    }
    let descriptor = sym(node)?.descriptor.as_deref()?;
    let value = if node.kind == "METHOD_INVOCATION" {
        descriptor.split_once(')')?.1
    } else if matches!(node.kind.as_str(), "IDENTIFIER" | "MEMBER_SELECT") {
        descriptor
    } else {
        return None;
    };
    let dimensions = value.bytes().take_while(|b| *b == b'[').count();
    let class = value[dimensions..].strip_prefix('L')?.strip_suffix(';')?;
    Some(format!(
        "{}{}",
        class.replace(['/', '$'], "."),
        "[]".repeat(dimensions)
    ))
}
