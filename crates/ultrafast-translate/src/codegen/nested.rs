use super::{Class, Codegen, Emitter, Lower, add, declaration_kind, flags, id, sym, ty};
use crate::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_javac::hir::Node;

#[derive(Clone, Copy)]
pub(super) enum Context<'a> {
    Top,
    Member(&'a str),
    Local(Option<&'a str>),
    Anonymous {
        outer: Option<&'a str>,
        base: &'a str,
        interface: bool,
    },
    EnumConstant(&'a str),
}
impl<'a> Context<'a> {
    pub(super) fn outer(self, node: &Node) -> Option<&'a str> {
        if node.kind != "CLASS" || flags(node, "static") {
            return None;
        }
        match self {
            Self::Member(name) => Some(name),
            Self::Local(name) | Self::Anonymous { outer: name, .. } => name,
            _ => None,
        }
    }
}

fn capture_kind(kind: &str) -> bool {
    matches!(
        kind,
        "PARAMETER"
            | "LOCAL_VARIABLE"
            | "EXCEPTION_PARAMETER"
            | "RESOURCE_VARIABLE"
            | "BINDING_VARIABLE"
    )
}

pub(super) fn capture_set(node: &Node) -> BTreeMap<&str, &str> {
    let declared = node
        .walk()
        .filter(|n| !n.reference)
        .filter_map(id)
        .collect::<BTreeSet<_>>();
    node.walk()
        .filter(|n| n.reference)
        .filter_map(|n| {
            let binding = sym(n)?;
            (capture_kind(&binding.kind) && !declared.contains(binding.id.as_str()))
                .then_some((binding.id.as_str(), "java.lang.Object"))
        })
        .collect()
}

fn outer_key(class: &str) -> String {
    format!("$outer:{class}")
}
fn capture_key(key: &str) -> String {
    format!("$capture:{key}")
}

pub(super) fn fields(name: &str, class: &Class<'_>, fields: &mut Vec<String>) {
    if class.outer.is_some() {
        let key = outer_key(name);
        fields.push(format!("runtime::Field::new({key:?},\"java.lang.Object\")"));
    }
    for (capture, ty) in &class.captures {
        let key = capture_key(capture);
        fields.push(format!("runtime::Field::new({key:?},{ty:?})"));
    }
}

impl<'a> Codegen<'a> {
    pub(super) fn discover_nested(
        &mut self,
        node: &'a Node,
        file: &'a str,
        outer: Option<&'a str>,
    ) -> Lower<()> {
        if declaration_kind(node) {
            return self.add_class(node, file, Context::Local(outer));
        }
        if node.kind == "NEW_CLASS"
            && let Some(class) = node.child("ClassBody")
        {
            let base = node
                .child("Identifier")
                .ok_or_else(|| Diagnostic::at(node, file, "anonymous base type"))?;
            let kind = sym(base)
                .or_else(|| base.child("Type").and_then(sym))
                .map(|s| s.kind.as_str());
            self.add_class(
                class,
                file,
                Context::Anonymous {
                    outer,
                    base: ty(base),
                    interface: kind == Some("INTERFACE"),
                },
            )?;
        }
        for edge in &node.children {
            if edge.role != "ClassBody" {
                self.discover_nested(&edge.node, file, outer)?;
            }
        }
        Ok(())
    }

    fn owns_receiver(&self, class: &str, owner: &str, seen: &mut BTreeSet<String>) -> bool {
        if class == owner || owner == "java.lang.Object" {
            return true;
        }
        if !seen.insert(class.into()) {
            return false;
        }
        self.classes.get(class).is_some_and(|def| {
            def.parent
                .into_iter()
                .chain(def.interfaces.iter().copied())
                .any(|p| self.owns_receiver(p, owner, seen))
        })
    }
}

impl Emitter<'_, '_> {
    pub(super) fn enclosing(&self, node: &Node, owner: &str, include_ancestors: bool) -> Lower {
        let mut class = self.class;
        let mut receiver = "this".to_owned();
        loop {
            if class == owner
                || include_ancestors && self.cg.owns_receiver(class, owner, &mut BTreeSet::new())
            {
                return Ok(receiver);
            }
            let Some(outer) = self.cg.classes.get(class).and_then(|def| def.outer) else {
                return Err(self.unsupported(node, format!("missing lexical receiver for {owner}")));
            };
            let key = outer_key(class);
            receiver = format!("{{ let recv = {receiver}; h.get(recv,{key:?})? }}");
            class = outer;
        }
    }

    pub(super) fn captured_from_this(&self, key: &str) -> Option<String> {
        let mut class = self.class;
        let mut receiver = "this".to_owned();
        while let Some(def) = self.cg.classes.get(class) {
            if def.captures.contains_key(key) {
                let key = capture_key(key);
                return Some(format!("{{ let recv = {receiver}; h.get(recv,{key:?})? }}"));
            }
            let enclosing = def.outer?;
            let key = outer_key(class);
            receiver = format!("{{ let recv = {receiver}; h.get(recv,{key:?})? }}");
            class = enclosing;
        }
        None
    }

    pub(super) fn construct_nested(
        &mut self,
        node: &Node,
        class: &str,
        key: &str,
        arguments: &str,
    ) -> Lower {
        let Some(def) = self.cg.classes.get(class) else {
            if node.child("EnclosingExpression").is_some() || node.child("ClassBody").is_some() {
                return Err(self.unsupported(node, "external enclosing construction"));
            }
            return Ok(format!(
                "{{ let object = allocate(h,{class:?})?; let args = {arguments}; call(h,object,{key:?},&args,false)?; object }}"
            ));
        };
        let mut before = String::new();
        let mut setup = String::new();
        if let Some(outer) = def.outer {
            let enclosing = match node.child("EnclosingExpression") {
                Some(expression) => self.expr(expression)?,
                None => self.enclosing(node, outer, true)?,
            };
            let field = outer_key(class);
            add(
                &mut before,
                format_args!(
                    "let outer = {enclosing}; if outer == Value::Null {{ return Err(h.throw(\"java.lang.NullPointerException\")); }}"
                ),
            );
            add(&mut setup, format_args!("h.put(object,{field:?},outer)?;"));
        } else if node.child("EnclosingExpression").is_some() {
            return Err(self.unsupported(node, "qualified allocation without an enclosing layout"));
        }
        for capture in def.captures.keys() {
            let value = self
                .locals
                .get(*capture)
                .cloned()
                .or_else(|| self.captured_from_this(capture))
                .ok_or_else(|| self.unsupported(node, format!("unavailable capture {capture}")))?;
            let field = capture_key(capture);
            add(
                &mut setup,
                format_args!("let captured = {value}; h.put(object,{field:?},captured)?;"),
            );
        }
        let body = if def.anonymous {
            let parent = def.parent.unwrap_or("java.lang.Object");
            let signature = key
                .split_once('#')
                .ok_or_else(|| self.unsupported(node, "anonymous constructor symbol"))?
                .1;
            let parent = format!("{parent}#{signature}");
            let number = self
                .cg
                .classes
                .keys()
                .position(|name| *name == class)
                .ok_or_else(|| self.unsupported(node, "anonymous class layout"))?;
            format!("call(h,object,{parent:?},&args,false)?; fields_{number}(h,object)?;")
        } else {
            format!("call(h,object,{key:?},&args,false)?;")
        };
        Ok(format!(
            "{{ {before} let object = allocate(h,{class:?})?; {setup} let args = {arguments}; {body} object }}"
        ))
    }
}
