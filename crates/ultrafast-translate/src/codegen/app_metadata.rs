use super::{Codegen, add, kids, ty};
use crate::{Diagnostic, Key, Kind, Registry};
use ultrafast_javac::hir::{
    AnnotationArgument, Declaration, DeclarationOrigin, Node, Program, ResolvedAnnotation,
};

pub(super) const BOOT_RUN: &str = "org.springframework.boot.SpringApplication#run(";
const BOOT_DESCRIPTOR: &str = "(Ljava/lang/Class;[Ljava/lang/String;)Lorg/springframework/context/ConfigurableApplicationContext;";

fn class_literal(mut node: &Node) -> Option<&str> {
    while node.kind == "PARENTHESIZED" {
        node = node.child("Expression")?;
    }
    (node.kind == "MEMBER_SELECT" && node.name.as_deref() == Some("class"))
        .then(|| node.child("Expression").map(ty))
        .flatten()
}

fn boot_calls(cg: &Codegen<'_>, program: &Program, errors: &mut Vec<Diagnostic>) -> String {
    let mut calls = String::new();
    for unit in &program.units {
        for node in unit
            .tree
            .walk()
            .filter(|node| matches!(node.kind.as_str(), "METHOD_INVOCATION" | "MEMBER_REFERENCE"))
        {
            let Some(symbol) = &node.symbol else { continue };
            if !symbol.id.starts_with(BOOT_RUN) {
                continue;
            }
            let Some(key) = Key::from_node(node, symbol) else {
                continue;
            };
            if cg.unlinked.contains(&key) || cg.registry.get(&key).is_none() {
                continue;
            }
            let primary = kids(node, "Arguments").next().and_then(class_literal);
            let issue = if symbol.descriptor.as_deref() != Some(BOOT_DESCRIPTOR) {
                "unsupported Spring Boot startup overload"
            } else if primary.is_none() {
                "Spring Boot startup requires a direct call with a primary class literal"
            } else {
                let primary = primary.unwrap_or_default();
                let file = &unit.path;
                let line = node.span.line;
                add(
                    &mut calls,
                    format_args!(
                        "runtime::BootCall {{member:runtime::MemberId {{class:\"org.springframework.boot.SpringApplication\",name:\"run\",descriptor:{BOOT_DESCRIPTOR:?}}},primary:{primary:?},file:{file:?},line:{line}}},\n"
                    ),
                );
                continue;
            };
            let mut diagnostic = Diagnostic::external(
                node,
                &unit.path,
                Kind::Method,
                format!("{} ({issue})", key.symbol),
            );
            diagnostic.descriptor = key.descriptor;
            errors.push(diagnostic);
        }
    }
    calls
}

// The Boot host can use the original configuration singleton when no
// translated Java call would require Spring's @Bean method-enhancing subclass.
fn factory_call_diagnostics(program: &Program, errors: &mut Vec<Diagnostic>) {
    const CONFIG: &str = "org.springframework.context.annotation.Configuration";
    const BEAN: &str = "org.springframework.context.annotation.Bean";
    const CHAIN: &str = ")Lorg/springframework/security/web/SecurityFilterChain;";
    let factories: std::collections::BTreeMap<_, _> = program.declarations.iter().filter(|class| {
        matches!(class.declaration.origin, DeclarationOrigin::Source { .. })
            && class.declaration.annotations.iter().any(|site| site.name == CONFIG
                && !matches!(site.values.get("proxyBeanMethods"), Some(AnnotationArgument::Constant(value)) if value.value == "false"))
    }).flat_map(|class| {
        let security = class.methods.iter().any(|method| method.descriptor.ends_with(CHAIN)
            && method.declaration.annotations.iter().any(|site| site.name == BEAN));
        class.methods.iter().filter(|method| method.declaration.modifiers & 0x0008 == 0
            && method.declaration.annotations.iter().any(|site| site.name == BEAN)).map(move |method| {
                ((format!("{}#{}", class.name, method.name), method.descriptor.as_str()), security)
            })
    }).collect();
    if factories.is_empty() {
        return;
    }
    for unit in &program.units {
        for node in unit
            .tree
            .walk()
            .filter(|node| matches!(node.kind.as_str(), "METHOD_INVOCATION" | "MEMBER_REFERENCE"))
        {
            let Some(symbol) = &node.symbol else { continue };
            let (Some((name, _)), Some(descriptor)) =
                (symbol.id.split_once('('), symbol.descriptor.as_deref())
            else {
                continue;
            };
            if let Some(security) = factories.get(&(name.to_owned(), descriptor)) {
                let family = if *security {
                    "Spring Security"
                } else {
                    "Spring"
                };
                errors.push(Diagnostic::external(
                    node,
                    &unit.path,
                    Kind::Method,
                    format!("{name}{descriptor} (direct use of a proxied {family} @Bean factory)"),
                ));
            }
        }
    }
}

pub(super) fn emit(cg: &Codegen<'_>, program: &Program, errors: &mut Vec<Diagnostic>) -> String {
    let mut classes = String::new();
    for class in &program.declarations {
        let name = &class.name;
        let binary_name = &class.binary_name;
        let class_common = common(&class.declaration, name);
        let superclass = &class.superclass;
        let interfaces = &class.interfaces;
        let layout = cg.classes.get(name.as_str());
        let enclosing = layout.and_then(|class| class.outer);
        let captures = layout
            .iter()
            .flat_map(|c| c.captures.keys())
            .collect::<Vec<_>>();
        add(
            &mut classes,
            format_args!(
                "runtime::ClassMetadata {{ name:{name:?},binary_name:{binary_name:?},{class_common}superclass:{superclass:?},interfaces:&{interfaces:?},enclosing:{enclosing:?},captures:&{captures:?},methods:&[\n"
            ),
        );
        for method in &class.methods {
            let member = &method.name;
            let descriptor = &method.descriptor;
            let id = format!(
                "runtime::MemberId {{class:{name:?},name:{member:?},descriptor:{descriptor:?}}}"
            );
            let key = format!("{name}#{member}{descriptor}");
            let common = common(&method.declaration, &key);
            let hooks = interceptors(cg.registry, &method.declaration.annotations);
            add(
                &mut classes,
                format_args!(
                    "runtime::MethodMetadata {{ id:{id},{common}interceptors:&{hooks:?},parameters:&[\n"
                ),
            );
            for (index, parameter) in method.parameters.iter().enumerate() {
                let name = &parameter.name;
                let descriptor = &parameter.descriptor;
                let modifiers = parameter.modifiers;
                let injection = injection(&parameter.annotations, member == "<init>");
                let annotations = annotations(
                    &parameter.annotations,
                    &format!("{key}[{index}]"),
                    &method.declaration.origin,
                );
                add(
                    &mut classes,
                    format_args!(
                        "runtime::ParameterMetadata {{name:{name:?},descriptor:{descriptor:?},modifiers:{modifiers},annotations:&[{annotations}],injection:runtime::Injection::{injection}}},\n"
                    ),
                );
            }
            classes.push_str("]},\n");
        }
        classes.push_str("],fields:&[\n");
        for field in &class.fields {
            let member = &field.name;
            let descriptor = &field.descriptor;
            let id = format!(
                "runtime::MemberId {{class:{name:?},name:{member:?},descriptor:{descriptor:?}}}"
            );
            let common = common(&field.declaration, &format!("{name}#{member}"));
            let injection = injection(&field.declaration.annotations, false);
            add(
                &mut classes,
                format_args!(
                    "runtime::FieldMetadata {{id:{id},{common}injection:runtime::Injection::{injection}}},\n"
                ),
            );
        }
        classes.push_str("]},\n");
    }
    let boot_calls = boot_calls(cg, program, errors);
    if !boot_calls.is_empty() {
        factory_call_diagnostics(program, errors);
    }
    format!(
        "include!(\"app-inputs.rs\");\n/// Declarations and classpath facts captured at translation time.\npub static APP_METADATA: runtime::AppMetadata = runtime::AppMetadata {{ classes:&[{classes}],classpath:APP_CLASSPATH,resources:PACKED_RESOURCES,boot_calls:&[{boot_calls}] }};\n"
    )
}

pub(super) fn interceptors<'a>(
    registry: &Registry,
    annotations: &'a [ResolvedAnnotation],
) -> Vec<&'a str> {
    annotations
        .iter()
        .filter(|site| {
            site.runtime_visible
                && registry
                    .get(&Key {
                        kind: Kind::Annotation,
                        symbol: site.name.clone(),
                        descriptor: None,
                    })
                    .is_some_and(|mapping| mapping.intercept)
        })
        .map(|site| site.name.as_str())
        .collect()
}

fn injection(annotations: &[ResolvedAnnotation], constructor: bool) -> &'static str {
    let has = |name| {
        annotations
            .iter()
            .any(|annotation| annotation.runtime_visible && annotation.name == name)
    };
    if has("org.springframework.beans.factory.annotation.Value") {
        "Value"
    } else if has("org.springframework.beans.factory.annotation.Autowired") {
        "Autowired"
    } else if constructor {
        "Constructor"
    } else {
        "None"
    }
}

fn common(declaration: &Declaration, target: &str) -> String {
    let origin = match &declaration.origin {
        DeclarationOrigin::Source { file, line } => {
            format!("runtime::Origin::Source {{file:{file:?},line:{line}}}")
        }
        DeclarationOrigin::Classpath { entry } => {
            format!("runtime::Origin::Classpath {{entry:{entry:?}}}")
        }
        DeclarationOrigin::Platform => "runtime::Origin::Platform".to_owned(),
    };
    let modifiers = declaration.modifiers;
    let signature = &declaration.signature;
    let annotations = annotations(&declaration.annotations, target, &declaration.origin);
    format!(
        "origin:{origin},modifiers:{modifiers},generic_signature:{signature:?},annotations:&[{annotations}],"
    )
}

fn annotations(
    annotations: &[ResolvedAnnotation],
    target: &str,
    origin: &DeclarationOrigin,
) -> String {
    let (file, line) = match origin {
        DeclarationOrigin::Source { file, line } => (file.as_str(), *line),
        DeclarationOrigin::Classpath { entry } => (entry.as_str(), 1),
        DeclarationOrigin::Platform => ("<platform>", 1),
    };
    let mut out = String::new();
    for annotation in annotations {
        let name = &annotation.name;
        let retention = if annotation.runtime_visible {
            "Runtime"
        } else {
            "Class"
        };
        let values = values(annotation);
        add(
            &mut out,
            format_args!(
                "runtime::AnnotationSite {{target:{target:?},name:{name:?},file:{file:?},line:{line},retention:runtime::Retention::{retention},arguments:&[{values}]}},\n"
            ),
        );
    }
    out
}

fn values(annotation: &ResolvedAnnotation) -> String {
    let mut out = String::new();
    for (key, value) in &annotation.values {
        let expression = argument(value);
        add(&mut out, format_args!("({key:?},{expression}),"));
    }
    out
}

fn argument(value: &AnnotationArgument) -> String {
    let variant = match value {
        AnnotationArgument::Class(class) => format!("Class({class:?})"),
        AnnotationArgument::Enum(constant) => format!("Enum({constant:?})"),
        AnnotationArgument::Constant(constant) => match &constant.utf16 {
            Some(units) => format!("Utf16(&{units:?})"),
            None => format!("Constant({:?},{:?})", constant.kind, constant.value),
        },
        AnnotationArgument::Annotation(annotation) => format!(
            "Annotation({:?},&[{}])",
            annotation.name,
            values(annotation)
        ),
        AnnotationArgument::Array(items) => format!(
            "Array(&[{}])",
            items.iter().map(argument).collect::<Vec<_>>().join(",")
        ),
    };
    format!("runtime::AnnotationValue::{variant}")
}
