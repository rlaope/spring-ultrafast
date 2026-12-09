use super::{Class, Emitter, Lower, add, constructor, flags, id, kids, sym, ty};
use ultrafast_javac::hir::Node;

pub(super) fn components<'a>(class: &Class<'a>) -> Vec<&'a Node> {
    class
        .fields
        .iter()
        .copied()
        .filter(|m| !flags(m, "static"))
        .collect()
}

pub(super) fn canonical(name: &str, parts: &[&Node]) -> String {
    format!(
        "{name}#<init>({})",
        parts.iter().map(|n| ty(n)).collect::<Vec<_>>().join(",")
    )
}

pub(super) fn implicit(
    emitter: &Emitter<'_, '_>,
    class: &Class<'_>,
    methods: &mut String,
    virtuals: &mut String,
) -> Lower<()> {
    let name = emitter.class;
    let parts = components(class);
    for part in &parts {
        if matches!(ty(part), "float" | "double") {
            return Err(emitter.unsupported(part, "floating-point record component"));
        }
    }
    let fields = parts
        .iter()
        .map(|part| id(part).unwrap_or_default())
        .collect::<Vec<_>>();
    let types = parts.iter().map(|part| ty(part)).collect::<Vec<_>>();
    let ctor = canonical(name, &parts);
    let mut names = Vec::new();
    for part in &parts {
        let component = part
            .name
            .as_deref()
            .ok_or_else(|| emitter.unsupported(part, "unnamed record component"))?;
        names.push(component);
        let field =
            id(part).ok_or_else(|| emitter.unsupported(part, "unbound record component"))?;
        let sig = format!("{component}()");
        let key = format!("{name}#{sig}");
        if !emitter.cg.members.contains_key(key.as_str()) {
            add(methods, format_args!("{key:?} => h.get(this,{field:?}),\n"));
            add(virtuals, format_args!("({name:?},{sig:?}) => {key:?},\n"));
        }
    }
    if !emitter.cg.members.contains_key(ctor.as_str()) {
        add(
            methods,
            format_args!(
                "{ctor:?} => {{ for (key, &value) in {fields:?}.into_iter().zip(args) {{h.put(this,key,value)?;}} Ok(Value::Void) }},\n"
            ),
        );
    }
    let short = class
        .node
        .name
        .as_deref()
        .ok_or_else(|| emitter.unsupported(class.node, "unnamed record"))?;
    for (signature, body) in [
        (
            "equals(java.lang.Object)",
            format!("record_equals(h,this,args[0],{name:?},&{fields:?})"),
        ),
        (
            "hashCode()",
            format!("record_hash(h,this,&{fields:?},&{types:?})"),
        ),
        (
            "toString()",
            format!("record_string(h,this,{short:?},&{fields:?},&{names:?})"),
        ),
    ] {
        let key = format!("{name}#{signature}");
        if !emitter.cg.members.contains_key(key.as_str()) {
            add(methods, format_args!("{key:?} => {body},\n"));
            add(
                virtuals,
                format_args!("({name:?},{signature:?}) => {key:?},\n"),
            );
        }
    }
    Ok(())
}

/// The source snapshot omits javac's implicit compact-constructor parameters.
/// Recover their actual binding IDs from attributed references; unreferenced
/// parameters still receive the original argument and store it on normal exit.
pub(super) fn compact(
    emitter: &mut Emitter<'_, '_>,
    class: &Class<'_>,
    method: &Node,
    body: &Node,
    setup: &mut String,
) -> Lower<String> {
    let mut stores = String::new();
    let parts = components(class);
    let key = id(method).unwrap_or_default();
    if !constructor(method)
        || kids(method, "Parameters").next().is_some()
        || key != canonical(emitter.class, &parts)
    {
        return Ok(stores);
    }
    for (i, part) in parts.into_iter().enumerate() {
        let name = part.name.as_deref().unwrap_or_default();
        let field =
            id(part).ok_or_else(|| emitter.unsupported(part, "unbound record component"))?;
        let local = emitter.fresh();
        for reference in body
            .walk()
            .filter_map(sym)
            .filter(|s| s.kind == "PARAMETER" && s.owner.as_deref() == Some(key) && s.name == name)
        {
            emitter.locals.insert(reference.id.clone(), local.clone());
        }
        add(setup, format_args!("let mut {local} = args[{i}];\n"));
        add(
            &mut stores,
            format_args!("h.put(this,{field:?},{local})?;\n"),
        );
    }
    Ok(stores)
}
