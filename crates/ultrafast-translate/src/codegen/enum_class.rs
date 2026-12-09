use super::{Class, Emitter, Lower, add, flags, id, sym};
use ultrafast_javac::hir::Node;

pub(super) fn is_constant(node: &Node) -> bool {
    sym(node).is_some_and(|symbol| symbol.kind == "ENUM_CONSTANT")
}

pub(super) fn static_field(node: &Node) -> bool {
    flags(node, "static") || is_constant(node)
}

pub(super) fn initialize(emitter: &mut Emitter<'_, '_>, field: &Node, ordinal: usize) -> Lower {
    let (class, signature, fields, arguments) = if let Some(init) = field.child("Initializer") {
        let constructor =
            sym(init).ok_or_else(|| emitter.unsupported(init, "unbound enum constructor"))?;
        let (_, signature) = constructor
            .id
            .split_once('#')
            .ok_or_else(|| emitter.unsupported(init, "enum constructor signature"))?;
        let fields = if let Some(body) = init.child("ClassBody") {
            let name =
                id(body).ok_or_else(|| emitter.unsupported(body, "unbound enum constant body"))?;
            let number = emitter
                .cg
                .classes
                .keys()
                .position(|key| *key == name)
                .ok_or_else(|| emitter.unsupported(body, "enum constant class layout"))?;
            format!("fields_{number}(h,object)?;")
        } else {
            String::new()
        };
        let class = constructor.owner.as_deref().unwrap_or(emitter.class);
        (
            class,
            signature,
            fields,
            emitter.arguments(init, constructor)?,
        )
    } else {
        // A bare constant has no source-positioned `new` tree in javac HIR.
        if !emitter.cg.has_default_constructor(emitter.class) {
            return Err(emitter.unsupported(
                field,
                "enum constant constructor without attributed arguments",
            ));
        }
        (emitter.class, "<init>()", String::new(), "[]".into())
    };
    let key = format!("{}#{signature}", emitter.class);
    let name = field
        .name
        .as_deref()
        .ok_or_else(|| emitter.unsupported(field, "unnamed enum constant"))?;
    let units = name.encode_utf16().collect::<Vec<_>>();
    Ok(format!(
        "{{ let object = allocate(h,{class:?})?; let name = h.intern(&{units:?}); h.put(object,\"$enum_name\",name)?; h.put(object,\"$enum_ordinal\",Value::Int({ordinal}))?; let args = {arguments}; call(h,object,{key:?},&args,false)?; {fields} object }}"
    ))
}

pub(super) fn methods(class: &Class<'_>, name: &str, output: &mut String) {
    let constants = class
        .fields
        .iter()
        .filter(|n| is_constant(n))
        .filter_map(|node| id(node))
        .collect::<Vec<_>>();
    let values = format!("{name}#values()");
    let value_of = format!("{name}#valueOf(java.lang.String)");
    add(
        output,
        format_args!(
            "{values:?} => {{ initialize(h,{name:?})?; enum_values(h,{name:?},&{constants:?}) }},\n"
        ),
    );
    add(
        output,
        format_args!(
            "{value_of:?} => {{ initialize(h,{name:?})?; enum_value_of(h,args[0],&{constants:?}) }},\n"
        ),
    );
}
