use super::{Lower, add, id, kids, sym, ty};
use crate::{Diagnostic, Registry};
use std::collections::BTreeMap;
use ultrafast_javac::hir::{Node, Program};

type Declarations<'a> = BTreeMap<&'a str, &'a Node>;

#[derive(Default)]
pub(super) struct Metadata {
    pub table: String,
    pub hooks: String,
}

pub(super) fn collect(program: &Program, registry: &Registry) -> Result<Metadata, Vec<Diagnostic>> {
    let declarations = program
        .units
        .iter()
        .flat_map(|u| u.tree.walk())
        .filter(|n| n.kind == "ANNOTATION_TYPE")
        .filter_map(|n| Some((id(n)?, n)))
        .collect();
    let mut table = String::new();
    let mut hooks = String::new();
    let mut errors = Vec::new();
    for unit in &program.units {
        walk(
            &unit.tree,
            &unit.path,
            None,
            registry,
            &declarations,
            &mut table,
            &mut hooks,
            &mut errors,
        );
    }
    if errors.is_empty() {
        Ok(Metadata { table, hooks })
    } else {
        Err(errors)
    }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    node: &Node,
    file: &str,
    target: Option<&str>,
    registry: &Registry,
    declarations: &Declarations<'_>,
    table: &mut String,
    hooks: &mut String,
    errors: &mut Vec<Diagnostic>,
) {
    if matches!(node.kind.as_str(), "ANNOTATION" | "TYPE_ANNOTATION") {
        match site(node, file, target, registry, declarations) {
            Ok(Some((site, hook, visible))) => {
                add(table, format_args!("{site},\n"));
                if visible && let Some(hook) = hook {
                    add(hooks, format_args!("{hook}(h,{site})?;\n"));
                }
            }
            Ok(None) => (),
            Err(e) => errors.push(e),
        }
        // Nested annotation arguments belong to their containing value, not to
        // the annotated declaration as another annotation occurrence.
        return;
    }
    let target = if !node.reference
        && matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "ANNOTATION_TYPE" | "VARIABLE" | "METHOD"
        ) {
        sym(node)
            .filter(|s| {
                !matches!(
                    s.kind.as_str(),
                    "LOCAL_VARIABLE"
                        | "RESOURCE_VARIABLE"
                        | "EXCEPTION_PARAMETER"
                        | "BINDING_VARIABLE"
                )
            })
            .map(|s| s.id.as_str())
    } else {
        target
    };
    for edge in &node.children {
        walk(
            &edge.node,
            file,
            target,
            registry,
            declarations,
            table,
            hooks,
            errors,
        );
    }
}

fn site<'a>(
    node: &Node,
    file: &str,
    target: Option<&str>,
    registry: &'a Registry,
    decls: &Declarations<'_>,
) -> Lower<Option<(String, Option<&'a str>, bool)>> {
    let Some(symbol) = sym(node) else {
        return Err(Diagnostic::at(node, file, "unbound annotation"));
    };
    let name = symbol.id.as_str();
    let (retention, hook) = if let Some(definition) = decls.get(name) {
        let selected = definition
            .child("Modifiers")
            .and_then(|modifiers| {
                kids(modifiers, "Annotations")
                    .find(|a| id(a) == Some("java.lang.annotation.Retention"))
            })
            .and_then(|a| a.child("Arguments"))
            .and_then(|a| {
                if a.kind == "ASSIGNMENT" {
                    a.child("Expression").and_then(sym)
                } else {
                    sym(a)
                }
            })
            .map(|s| s.name.as_str());
        (selected.unwrap_or("CLASS"), None)
    } else if let Some(mapping) = registry.adapter(node, symbol) {
        if mapping
            .package
            .as_deref()
            .and_then(|name| registry.package(name))
            .is_none()
        {
            return Ok(None);
        }
        let retention = mapping.retention.as_deref().ok_or_else(|| {
            Diagnostic::at(node, file, "mapped annotation without a retention contract")
        })?;
        (retention, Some(mapping.rust.as_str()))
    } else if matches!(
        name,
        "java.lang.annotation.Retention"
            | "java.lang.annotation.Target"
            | "java.lang.annotation.Inherited"
            | "java.lang.annotation.Documented"
            | "java.lang.annotation.Repeatable"
    ) {
        ("RUNTIME", None)
    } else {
        return Ok(None);
    };
    if retention == "SOURCE" {
        return Ok(None);
    }
    let Some(target) = target else {
        return Ok(None);
    };
    let visible = retention == "RUNTIME";
    let kind = if visible {
        "runtime::Retention::Runtime"
    } else {
        "runtime::Retention::Class"
    };
    let values = annotation_arguments(node, file, decls)?;
    let line = node.span.line;
    Ok(Some((
        format!(
            "runtime::AnnotationSite {{ target: {target:?}, name: {name:?}, file: {file:?}, line: {line}, retention: {kind}, arguments: &[{values}] }}"
        ),
        hook,
        visible,
    )))
}

fn annotation_arguments(node: &Node, file: &str, decls: &Declarations<'_>) -> Lower {
    let mut values = BTreeMap::new();
    if let Some(decl) = id(node).and_then(|key| decls.get(key)) {
        for method in kids(decl, "Members") {
            if let (Some(name), Some(default)) =
                (method.name.as_deref(), method.child("DefaultValue"))
            {
                values.insert(name, annotation_value(default, file, decls)?);
            }
        }
    }
    for arg in kids(node, "Arguments") {
        let (name, value) = if arg.kind == "ASSIGNMENT" {
            let variable = arg
                .child("Variable")
                .and_then(|var| var.name.as_deref())
                .ok_or_else(|| Diagnostic::at(arg, file, "annotation argument name"))?;
            let value = arg
                .child("Expression")
                .ok_or_else(|| Diagnostic::at(arg, file, "annotation argument value"))?;
            (variable, value)
        } else {
            ("value", arg)
        };
        values.insert(name, annotation_value(value, file, decls)?);
    }
    let mut out = String::new();
    for (name, value) in values {
        add(&mut out, format_args!("({name:?},{value}),"));
    }
    Ok(out)
}

fn annotation_value(node: &Node, file: &str, decls: &Declarations<'_>) -> Lower {
    if let Some(constant) = &node.constant {
        if let Some(units) = &constant.utf16 {
            return Ok(format!("runtime::AnnotationValue::Utf16(&{units:?})"));
        }
        return Ok(format!(
            "runtime::AnnotationValue::Constant({:?},{:?})",
            constant.kind, constant.value
        ));
    }
    match node.kind.as_str() {
        "NEW_ARRAY" => {
            let mut values = String::new();
            for value in kids(node, "Initializers") {
                add(
                    &mut values,
                    format_args!("{},", annotation_value(value, file, decls)?),
                );
            }
            Ok(format!("runtime::AnnotationValue::Array(&[{values}])"))
        }
        "ANNOTATION" | "TYPE_ANNOTATION" => {
            let name =
                id(node).ok_or_else(|| Diagnostic::at(node, file, "unbound nested annotation"))?;
            let args = annotation_arguments(node, file, decls)?;
            Ok(format!(
                "runtime::AnnotationValue::Annotation({name:?},&[{args}])"
            ))
        }
        "MEMBER_SELECT" if node.name.as_deref() == Some("class") => {
            let class = node
                .child("Expression")
                .map(ty)
                .ok_or_else(|| Diagnostic::at(node, file, "annotation class literal"))?;
            Ok(format!("runtime::AnnotationValue::Class({class:?})"))
        }
        "IDENTIFIER" | "MEMBER_SELECT" if sym(node).is_some_and(|s| s.kind == "ENUM_CONSTANT") => {
            let value = id(node).unwrap_or_default();
            Ok(format!("runtime::AnnotationValue::Enum({value:?})"))
        }
        _ => Err(Diagnostic::at(
            node,
            file,
            format!("{} annotation value", node.kind),
        )),
    }
}
