use super::{Codegen, add};
use ultrafast_javac::hir::{
    AnnotationArgument, Declaration, DeclarationOrigin, Program, ResolvedAnnotation,
};

pub(super) fn emit(cg: &Codegen<'_>, program: &Program) -> String {
    let mut classes = String::new();
    let mut classpath = String::new();
    for class in &program.declarations {
        let name = &class.name;
        let binary_name = &class.binary_name;
        let common = common(&class.declaration, name);
        let superclass = &class.superclass;
        let interfaces = &class.interfaces;
        let layout = cg.classes.get(name.as_str());
        let enclosing = layout.and_then(|class| class.outer);
        let captures = layout
            .iter()
            .flat_map(|c| c.captures.keys())
            .collect::<Vec<_>>();
        if let DeclarationOrigin::Classpath { entry } = &class.declaration.origin {
            add(
                &mut classpath,
                format_args!(
                    "runtime::ClasspathClass {{ binary_name:{binary_name:?},entry:{entry:?} }},\n"
                ),
            );
        }
        add(
            &mut classes,
            format_args!(
                "runtime::ClassMetadata {{ name:{name:?},binary_name:{binary_name:?},{common}superclass:{superclass:?},interfaces:&{interfaces:?},enclosing:{enclosing:?},captures:&{captures:?},methods:&[\n"
            ),
        );
        for method in &class.methods {
            let member = &method.name;
            let descriptor = &method.descriptor;
            let id = format!(
                "runtime::MemberId {{class:{name:?},name:{member:?},descriptor:{descriptor:?}}}"
            );
            let key = format!("{name}#{member}{descriptor}");
            let common = super::app_metadata::common(&method.declaration, &key);
            add(
                &mut classes,
                format_args!(
                    "runtime::MethodMetadata {{ id:{id},{common}interceptors:&[],parameters:&[\n"
                ),
            );
            for (index, parameter) in method.parameters.iter().enumerate() {
                let name = &parameter.name;
                let descriptor = &parameter.descriptor;
                let modifiers = parameter.modifiers;
                let annotations = annotations(
                    &parameter.annotations,
                    &format!("{key}[{index}]"),
                    &method.declaration.origin,
                );
                add(
                    &mut classes,
                    format_args!(
                        "runtime::ParameterMetadata {{name:{name:?},descriptor:{descriptor:?},modifiers:{modifiers},annotations:&[{annotations}],injection:runtime::Injection::None}},\n"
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
            let common =
                super::app_metadata::common(&field.declaration, &format!("{name}#{member}"));
            add(
                &mut classes,
                format_args!(
                    "runtime::FieldMetadata {{id:{id},{common}injection:runtime::Injection::None}},\n"
                ),
            );
        }
        classes.push_str("]},\n");
    }
    format!(
        "/// Declarations and classpath facts captured at translation time.\npub static APP_METADATA: runtime::AppMetadata = runtime::AppMetadata {{ classes:&[{classes}],classpath:&[{classpath}],resources:&[] }};\n"
    )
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
