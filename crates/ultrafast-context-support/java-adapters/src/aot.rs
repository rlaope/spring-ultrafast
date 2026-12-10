//! Heap-backed Spring runtime hints. Java consumers run against the heap that owns the builders.

use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use ultrafast_jdk::{list, stream};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppHost, AppMetadata, ClassMetadata, Field, Heap, JavaResult,
    MemberId, Origin, Retention, Thrown, Value,
};

const OBJECT: &str = "java.lang.Object";
const STRING: &str = "java.lang.String";
const HINTS: &str = "org.springframework.aot.hint.RuntimeHints";
const REGISTRAR: &str = "org.springframework.aot.hint.RuntimeHintsRegistrar";
const REFLECTION: &str = "org.springframework.aot.hint.ReflectionHints";
const RESOURCES: &str = "org.springframework.aot.hint.ResourceHints";
const TYPE_REF: &str = "org.springframework.aot.hint.TypeReference";
const REFLECTED: &str = "org.springframework.aot.hint.ReflectionTypeReference";
const ABSTRACT_REF: &str = "org.springframework.aot.hint.AbstractTypeReference";
const TYPE_HINT: &str = "org.springframework.aot.hint.TypeHint";
const BUILDER: &str = "org.springframework.aot.hint.TypeHint.Builder";
const EXECUTABLE: &str = "org.springframework.aot.hint.ExecutableHint";
const MEMBER: &str = "org.springframework.aot.hint.MemberHint";
const EXEC_MODE: &str = "org.springframework.aot.hint.ExecutableMode";
const RESOURCE_GROUP: &str = "org.springframework.aot.hint.ResourcePatternHints";
const RESOURCE_PATTERN: &str = "org.springframework.aot.hint.ResourcePatternHint";
const ARRAY_LIST: &str = "java.util.ArrayList";

#[derive(Clone)]
struct TypeRef(String);

#[derive(Clone)]
struct Hint {
    kind: TypeRef,
    serialization: bool,
    methods: BTreeMap<MethodKey, MethodHint>,
}

type MethodKey = (Vec<u16>, Vec<String>);

#[derive(Clone, Copy)]
struct MethodHint {
    name: Value,
    mode: Value,
}

type Reflection = BTreeMap<String, Value>;

fn trace_method_hint(hint: &MethodHint, visit: &mut dyn FnMut(Value)) {
    visit(hint.name);
    visit(hint.mode);
}

fn trace_hint(hint: &Hint, visit: &mut dyn FnMut(Value)) {
    for method in hint.methods.values() {
        trace_method_hint(method, visit);
    }
}

pub fn hints_type(heap: &mut Heap) {
    for class in [
        HINTS,
        REFLECTION,
        RESOURCES,
        BUILDER,
        RESOURCE_GROUP,
        RESOURCE_PATTERN,
        MEMBER,
    ] {
        heap.set_parents(class, &[OBJECT]);
    }
    heap.set_class_names(
        BUILDER,
        "org.springframework.aot.hint.TypeHint$Builder",
        "Builder",
    );
    heap.set_parents(
        TYPE_HINT,
        &[OBJECT, "org.springframework.aot.hint.ConditionalHint"],
    );
    heap.register_virtual(TYPE_HINT, "toString()", hint_text);
    heap.set_parents(EXECUTABLE, &[MEMBER, "java.lang.Comparable"]);
    reference_type(heap);
    mode_type(heap);
}

pub fn registrar_type(heap: &mut Heap) {
    heap.set_parents(REGISTRAR, &[OBJECT]);
}

pub fn reference_type(heap: &mut Heap) {
    heap.set_parents(TYPE_REF, &[OBJECT, "java.lang.Comparable"]);
    heap.set_parents(ABSTRACT_REF, &[OBJECT, TYPE_REF]);
    heap.set_parents(REFLECTED, &[ABSTRACT_REF]);
    heap.register_virtual(REFLECTED, "equals(java.lang.Object)", reference_equals);
    heap.register_virtual(REFLECTED, "hashCode()", reference_hash);
    heap.register_virtual(REFLECTED, "toString()", reference_text);
}

pub fn mode_type(heap: &mut Heap) {
    heap.set_parents(EXEC_MODE, &["java.lang.Enum"]);
}

pub fn hints_init(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let reflection = heap.object(REFLECTION, &[]);
    heap.set_native_traced(reflection, Reflection::new(), |state, visit| {
        state.values().copied().for_each(visit);
    })?;
    let resources = heap.object(RESOURCES, &[]);
    heap.set_native_traced(resources, Vec::<Value>::new(), |state, visit| {
        state.iter().copied().for_each(visit);
    })?;
    heap.set_native_traced(
        receiver,
        (reflection, resources),
        |&(reflection, resources), visit| {
            visit(reflection);
            visit(resources);
        },
    )?;
    Ok(Value::Void)
}

pub fn reflection(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<(Value, Value)>(receiver)?.0)
}

pub fn resources(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<(Value, Value)>(receiver)?.1)
}

fn illegal_argument(heap: &mut Heap, message: &str) -> ultrafast_translate::runtime::Thrown {
    heap.throw_with_message("java.lang.IllegalArgumentException", message)
}

fn class_ref(heap: &mut Heap, class: Value) -> JavaResult<Option<TypeRef>> {
    if class == Value::Null {
        return Err(illegal_argument(heap, "'type' must not be null"));
    }
    let Some(represented) = heap.represented_class(class) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let base = represented.trim_end_matches("[]");
    let binary = heap.java_class_name(base, false);
    if heap.app_metadata().is_some_and(|meta| {
        meta.classes.iter().any(|candidate| {
            candidate.enclosing.is_some()
                && binary.starts_with(candidate.binary_name)
                && binary
                    .strip_prefix(candidate.binary_name)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('$'))
                && candidate
                    .binary_name
                    .rsplit_once('$')
                    .is_some_and(|(_, suffix)| {
                        suffix.starts_with(|first: char| first.is_ascii_digit())
                    })
        })
    }) {
        return Ok(None);
    }
    let (_, name) = binary.rsplit_once('.').unwrap_or(("", &binary));
    let mut canonical = binary[..binary.len() - name.len()].to_owned();
    canonical.push_str(&name.replace('$', "."));
    canonical.push_str(&represented[base.len()..]);
    Ok(Some(TypeRef(canonical)))
}

pub fn type_reference(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [class] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Some(kind) = class_ref(heap, *class)? else {
        return Err(illegal_argument(
            heap,
            "'type.getCanonicalName()' must not be null",
        ));
    };
    let result = heap.object(REFLECTED, &[]);
    // The type reference stores only the binary name, not a Java Class handle.
    heap.set_native_leaf(result, kind)?;
    Ok(result)
}

fn reference_equals(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [other] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if heap.class(*other) != Some(REFLECTED) {
        return Ok(Value::Boolean(false));
    }
    let lhs = heap.native_mut::<TypeRef>(receiver)?.0.clone();
    Ok(Value::Boolean(lhs == heap.native_mut::<TypeRef>(*other)?.0))
}

fn reference_hash(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let hash = heap
        .native_mut::<TypeRef>(receiver)?
        .0
        .encode_utf16()
        .fold(0_i32, |hash, code| {
            hash.wrapping_mul(31).wrapping_add(i32::from(code))
        });
    Ok(Value::Int(hash.wrapping_add(31)))
}

fn reference_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let text = heap
        .native_mut::<TypeRef>(receiver)?
        .0
        .encode_utf16()
        .collect();
    Ok(heap.string(text))
}

pub fn register_class(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [class, callback] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if let Some(kind) = class_ref(heap, *class)? {
        register(heap, receiver, kind, *callback)?;
    }
    Ok(receiver)
}

pub fn register_reference(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [kind, callback] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if *kind == Value::Null {
        return Err(illegal_argument(heap, "'type' must not be null"));
    }
    let kind = heap.native_mut::<TypeRef>(*kind)?.clone();
    register(heap, receiver, kind, *callback)?;
    Ok(receiver)
}

fn register(heap: &mut Heap, receiver: Value, kind: TypeRef, callback: Value) -> JavaResult<()> {
    let key = kind.0.clone();
    let saved = heap.native_mut::<Reflection>(receiver)?.get(&key).copied();
    let builder = if let Some(saved) = saved {
        saved
    } else {
        let created = heap.object(BUILDER, &[]);
        heap.set_native_traced(
            created,
            Hint {
                kind,
                serialization: false,
                methods: BTreeMap::new(),
            },
            trace_hint,
        )?;
        heap.native_mut::<Reflection>(receiver)?
            .insert(key, created);
        created
    };
    heap.invoke_virtual(callback, "accept(java.lang.Object)", &[builder])?;
    Ok(())
}

pub fn get_type_hint(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [class] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Some(kind) = class_ref(heap, *class)? else {
        return Err(illegal_argument(
            heap,
            "'type.getCanonicalName()' must not be null",
        ));
    };
    let Some(builder) = heap
        .native_mut::<Reflection>(receiver)?
        .get(&kind.0)
        .copied()
    else {
        return Ok(Value::Null);
    };
    let snapshot = heap.native_mut::<Hint>(builder)?.clone();
    let result = heap.object(TYPE_HINT, &[]);
    heap.set_native_traced(result, snapshot, trace_hint)?;
    Ok(result)
}

pub fn java_serialization(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Boolean(enabled)] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<Hint>(receiver)?.serialization = *enabled;
    Ok(receiver)
}

pub fn has_serialization(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        heap.native_mut::<Hint>(receiver)?.serialization,
    ))
}

fn hint_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let kind = &heap.native_mut::<Hint>(receiver)?.kind.0;
    let text = format!("TypeHint[type={kind}]").encode_utf16().collect();
    Ok(heap.string(text))
}

pub fn invoke_mode(heap: &mut Heap) -> JavaResult {
    const KEY: &str = "org.springframework.aot.hint.ExecutableMode#INVOKE";
    heap.initialize(EXEC_MODE, |heap| {
        let result = heap.object(
            EXEC_MODE,
            &[
                Field::new("$enum_name", STRING),
                Field::new("$enum_ordinal", "int"),
            ],
        );
        let name = heap.intern(&"INVOKE".encode_utf16().collect::<Vec<_>>());
        heap.put(result, "$enum_name", name)?;
        heap.put(result, "$enum_ordinal", Value::Int(1))?;
        heap.set_static(KEY, result);
        Ok(())
    })?;
    heap.get_static(KEY)
}

pub fn with_method(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, params, mode] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if *mode == Value::Null {
        return Err(illegal_argument(heap, "'mode' must not be null"));
    }
    let Some(name_units) = heap.string_units(*name).map(<[u16]>::to_vec) else {
        return Err(heap.throw("java.lang.NullPointerException"));
    };
    let iterator = heap.invoke_virtual(*params, "iterator()", &[])?;
    let mut parameters = Vec::new();
    loop {
        match heap.invoke_virtual(iterator, "hasNext()", &[])? {
            Value::Boolean(true) => {
                let parameter = heap.invoke_virtual(iterator, "next()", &[])?;
                parameters.push(heap.native_mut::<TypeRef>(parameter)?.0.clone());
            }
            Value::Boolean(false) => break,
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
    }
    heap.native_mut::<Hint>(receiver)?.methods.insert(
        (name_units, parameters),
        MethodHint {
            name: *name,
            mode: *mode,
        },
    );
    Ok(receiver)
}

fn new_list(heap: &mut Heap, elements: impl IntoIterator<Item = Value>) -> JavaResult {
    list::array_list_type(heap);
    let result = heap.object(ARRAY_LIST, &[]);
    list::initialize(heap, result, &[])?;
    for element in elements {
        heap.invoke_virtual(result, "add(java.lang.Object)", &[element])?;
    }
    Ok(result)
}

pub fn hint_methods(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let methods: Vec<_> = heap
        .native_mut::<Hint>(receiver)?
        .methods
        .values()
        .copied()
        .collect();
    let mut elements = Vec::new();
    for method in methods {
        let result = heap.object(EXECUTABLE, &[]);
        heap.set_native_traced(result, method, trace_method_hint)?;
        elements.push(result);
    }
    let list = new_list(heap, elements)?;
    stream::collection_stream(heap, list, &[])
}

pub fn member_name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<MethodHint>(receiver)?.name)
}

pub fn executable_mode(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(heap.native_mut::<MethodHint>(receiver)?.mode)
}

pub fn register_pattern(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [pattern] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Some(units) = heap.string_units(*pattern).map(<[u16]>::to_vec) else {
        return Err(heap.throw("java.lang.NullPointerException"));
    };
    const SLASH: u16 = b'/' as u16;
    const STAR: u16 = b'*' as u16;
    if units.first() == Some(&SLASH) && units.len() > 1 {
        let mut message: Vec<_> = "Resource pattern [".encode_utf16().collect();
        message.extend_from_slice(&units);
        message
            .extend("] must not start with a '/' unless it is the root directory".encode_utf16());
        let message = heap.string(message);
        let error = heap.throw("java.lang.IllegalArgumentException");
        heap.initialize_throwable(error.0, message, None)?;
        return Err(error);
    }
    let mut ordered = vec![vec![SLASH]];
    if units != [SLASH] {
        ordered.push(units.clone());
    }
    if units.contains(&SLASH) {
        let mut prefix = Vec::new();
        for element in units.split(|c| *c == SLASH).filter(|p| !p.is_empty()) {
            if element.contains(&STAR) {
                break;
            }
            if !prefix.is_empty() {
                prefix.push(SLASH);
            }
            prefix.extend_from_slice(element);
            if !ordered.contains(&prefix) {
                ordered.push(prefix.clone());
            }
        }
    }
    let mut includes = Vec::new();
    for pattern in ordered {
        let result = heap.object(RESOURCE_PATTERN, &[Field::new("pattern", STRING)]);
        let pattern = heap.string(pattern);
        heap.put(result, "pattern", pattern)?;
        includes.push(result);
    }
    let includes = new_list(heap, includes)?;
    let group = heap.object(RESOURCE_GROUP, &[Field::new("includes", "java.util.List")]);
    heap.put(group, "includes", includes)?;
    heap.native_mut::<Vec<Value>>(receiver)?.push(group);
    Ok(receiver)
}

pub fn pattern_hints(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let groups = heap.native_mut::<Vec<Value>>(receiver)?.clone();
    let list = new_list(heap, groups)?;
    stream::collection_stream(heap, list, &[])
}

pub fn get_includes(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.get(receiver, "includes")
}

pub fn get_pattern(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    heap.get(receiver, "pattern")
}

pub const IMPORT: &str = "org.springframework.context.annotation.ImportRuntimeHints";
const REGISTER: &str = "(Lorg/springframework/aot/hint/RuntimeHints;Ljava/lang/ClassLoader;)V";

struct Import {
    source: AnnotationSite,
    class: &'static ClassMetadata,
    register: MemberId<'static>,
}

fn import_error(site: &AnnotationSite, reason: &str) -> String {
    ultrafast_translate::Diagnostic {
        what: format!("{IMPORT} ({reason})"),
        file: site.file.into(),
        line: site.line,
        column: 1,
        kind: Some(ultrafast_translate::Kind::Annotation),
        descriptor: None,
    }
    .to_string()
}

fn imports(metadata: &AppMetadata) -> Result<Vec<Import>, String> {
    let mut imports = Vec::new();
    let mut seen = BTreeSet::new();
    for class in metadata
        .classes
        .iter()
        .filter(|c| matches!(c.origin, Origin::Source { .. }))
    {
        if let Some(site) = class
            .methods
            .iter()
            .flat_map(|method| method.annotations)
            .find(|site| site.name == IMPORT && site.retention == Retention::Runtime)
        {
            return Err(import_error(
                site,
                "translated AOT imports require a primary Boot configuration class, not a method",
            ));
        }
        for site in class
            .annotations
            .iter()
            .filter(|site| site.name == IMPORT && site.retention == Retention::Runtime)
        {
            if !metadata
                .boot_calls
                .iter()
                .any(|call| call.primary == class.name)
                || !class.annotations.iter().any(|s| {
                    s.name == "org.springframework.boot.autoconfigure.SpringBootApplication"
                        && s.retention == Retention::Runtime
                })
            {
                return Err(import_error(
                    site,
                    "translated AOT imports require a statically selected primary Boot configuration",
                ));
            }
            let [("value", AnnotationValue::Array(names))] = site.arguments else {
                return Err(import_error(
                    site,
                    "expected attributed registrar class literals",
                ));
            };
            for value in *names {
                let AnnotationValue::Class(name) = value else {
                    return Err(import_error(site, "expected a registrar class literal"));
                };
                let Some(registrar) = metadata
                    .classes
                    .iter()
                    .find(|c| c.name == *name || c.binary_name == *name)
                else {
                    return Err(import_error(site, "registrar has no attributed metadata"));
                };
                if !seen.insert(registrar.name) {
                    continue;
                }
                if !matches!(registrar.origin, Origin::Source { .. })
                    || !registrar.interfaces.contains(&REGISTRAR)
                    || registrar.modifiers & (0x0200 | 0x0400) != 0
                    || !registrar.captures.is_empty()
                    || (registrar.enclosing.is_some() && registrar.modifiers & 0x0008 == 0)
                    || !registrar
                        .methods
                        .iter()
                        .any(|m| m.id.name == "<init>" && m.id.descriptor == "()V")
                {
                    return Err(import_error(
                        site,
                        "registrar must be a translated, concrete RuntimeHintsRegistrar with a no-argument constructor",
                    ));
                }
                let Some(register) = registrar.methods.iter().find(|method| {
                    method.id.name == "registerHints"
                        && method.id.descriptor == REGISTER
                        && method.modifiers & (0x0001 | 0x0008 | 0x0400) == 1
                }) else {
                    return Err(import_error(
                        site,
                        "registrar needs an accessible registerHints method on its translated class",
                    ));
                };
                imports.push(Import {
                    source: *site,
                    class: registrar,
                    register: register.id,
                });
            }
        }
    }
    Ok(imports)
}

pub fn validate_imports(metadata: &AppMetadata) -> Result<(), String> {
    imports(metadata).map(|_| ())
}

pub fn import_annotation(heap: &mut Heap, site: AnnotationSite) -> JavaResult<()> {
    let Some(metadata) = heap.app_metadata() else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    validate_imports(metadata)
        .map_err(|e| heap.throw_with_message("java.lang.IllegalStateException", &e))?;
    heap.set_parents(site.name, &["java.lang.annotation.Annotation"]);
    Ok(())
}

fn text_units(heap: &mut Heap, value: Value) -> JavaResult<String> {
    let Some(units) = heap.string_units(value) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    String::from_utf16(units).map_err(|e| illegal_argument(heap, &e.to_string()))
}

fn snapshot(heap: &mut Heap, hints: Value, imported: &[Import]) -> JavaResult<Json> {
    let reflection = reflection(heap, hints, &[])?;
    let registered: Vec<_> = heap
        .native_mut::<Reflection>(reflection)?
        .values()
        .copied()
        .collect();
    let mut types = Vec::new();
    for value in registered {
        let hint = heap.native_mut::<Hint>(value)?.clone();
        let mut methods = Vec::new();
        for ((_, parameters), method) in hint.methods {
            let name = text_units(heap, method.name)?;
            let mode = heap.get(method.mode, "$enum_name")?;
            let mode = text_units(heap, mode)?;
            methods.push(json!({"name": name, "parameters": parameters, "mode": mode}));
        }
        types.push(
            json!({"type": hint.kind.0, "serialization": hint.serialization, "methods": methods}),
        );
    }
    let resources = resources(heap, hints, &[])?;
    let groups = heap.native_mut::<Vec<Value>>(resources)?.clone();
    let mut patterns = Vec::new();
    for group in groups {
        let values = get_includes(heap, group, &[])?;
        let iterator = heap.invoke_virtual(values, "iterator()", &[])?;
        let mut group = Vec::<String>::new();
        while heap.invoke_virtual(iterator, "hasNext()", &[])? == Value::Boolean(true) {
            let entry = heap.invoke_virtual(iterator, "next()", &[])?;
            let pattern = get_pattern(heap, entry, &[])?;
            group.push(text_units(heap, pattern)?);
        }
        patterns.push(group);
    }
    let registrars: Vec<_> = imported
        .iter()
        .map(|registrar| registrar.class.binary_name)
        .collect();
    Ok(json!({"registrars": registrars, "reflection": types, "resources": patterns}))
}

fn exception(heap: &mut Heap, thrown: Thrown) -> String {
    let text = heap
        .throwable_to_string(thrown.0)
        .and_then(|value| text_units(heap, value));
    text.unwrap_or_else(|_| {
        heap.class(thrown.0)
            .unwrap_or("java.lang.Throwable")
            .to_owned()
    })
}

/// Run on an isolated build-time heap, after static preflight and before compiling the final executable.
pub fn execute_imports(host: &mut dyn AppHost, output: &Path) -> Result<(), String> {
    let imported = imports(host.metadata())?;
    let Some(first) = imported.first() else {
        return Ok(());
    };
    let heap = host.heap();
    hints_type(heap);
    let hints = heap.object(HINTS, &[]);
    hints_init(heap, hints, &[]).map_err(|e| import_error(&first.source, &exception(heap, e)))?;
    heap.set_parents("java.lang.ClassLoader", &[OBJECT]);
    let loader = heap.object("java.lang.ClassLoader", &[]);
    for registration in &imported {
        let result = host
            .construct(registration.class.name, "()V", &[])
            .and_then(|instance| {
                host.invoke(registration.register, Some(instance), &[hints, loader])
            });
        result.map_err(|e| import_error(&registration.source, &exception(host.heap(), e)))?;
    }
    let heap = host.heap();
    let manifest = snapshot(heap, hints, &imported)
        .map_err(|e| import_error(&first.source, &exception(heap, e)))?;
    let mut json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    json.push(b'\n');
    fs::create_dir_all(output).map_err(|e| e.to_string())?;
    fs::write(output.join("runtime-hints.json"), json).map_err(|e| e.to_string())
}
