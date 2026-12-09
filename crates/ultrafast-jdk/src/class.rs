//! Class tokens and the translated application's default class-loader identity.
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const CLASS: &str = "java.lang.Class";
const LOADER: &str = "java.lang.ClassLoader";
const APP_LOADER: &str = "jdk.internal.loader.ClassLoaders$AppClassLoader";
const BUILTIN_LOADER: &str = "jdk.internal.loader.BuiltinClassLoader";
const SYSTEM_LOADER: &str = "java.lang.ClassLoader#systemClassLoader";

pub fn class_type(heap: &mut Heap) {
    heap.set_parents(
        CLASS,
        &[
            "java.lang.Object",
            "java.io.Serializable",
            "java.lang.reflect.GenericDeclaration",
            "java.lang.reflect.Type",
            "java.lang.reflect.AnnotatedElement",
            "java.lang.invoke.TypeDescriptor.OfField",
            "java.lang.constant.Constable",
        ],
    );
    heap.register_virtual(CLASS, "toString()", class_text);
}

pub fn loader_type(heap: &mut Heap) {
    heap.set_parents(LOADER, &["java.lang.Object"]);
    heap.set_parents("java.security.SecureClassLoader", &[LOADER]);
    heap.set_parents(BUILTIN_LOADER, &["java.security.SecureClassLoader"]);
    heap.set_parents(APP_LOADER, &[BUILTIN_LOADER]);
    heap.set_class_names(APP_LOADER, APP_LOADER, "AppClassLoader");
}

pub fn system_loader(heap: &mut Heap, _: &[Value]) -> JavaResult {
    if let Ok(value) = heap.get_static(SYSTEM_LOADER) {
        return Ok(value);
    }
    loader_type(heap);
    let loader = heap.object(APP_LOADER, &[]);
    heap.set_static(SYSTEM_LOADER, loader);
    Ok(loader)
}

pub fn object_class(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    class_type(heap);
    heap.object_class(receiver)
}

pub fn assignable(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [actual] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.class_is_assignable_from(receiver, actual)
}

fn represented(heap: &mut Heap, receiver: Value) -> JavaResult<String> {
    if receiver == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    match heap.represented_class(receiver) {
        Some(class) => Ok(class.to_owned()),
        None => Err(heap.throw("java.lang.VerifyError")),
    }
}

fn cached_name(heap: &mut Heap, receiver: Value, simple: bool) -> JavaResult {
    let class = represented(heap, receiver)?;
    let key = format!("{CLASS}#name({simple}):{class}");
    if let Ok(value) = heap.get_static(&key) {
        return Ok(value);
    }
    let value = heap.class_name(receiver, simple)?;
    heap.set_static(&key, value);
    Ok(value)
}

pub fn name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    cached_name(heap, receiver, false)
}

pub fn simple_name(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    cached_name(heap, receiver, true)
}

pub fn class_text(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    let class = represented(heap, receiver)?;
    let primitive = matches!(
        class.as_str(),
        "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double" | "void"
    );
    let interface = heap
        .app_metadata()
        .and_then(|metadata| metadata.classes.iter().find(|item| item.name == class))
        .is_some_and(|item| item.modifiers & 0x0200 != 0);
    let binary = heap.java_class_name(&class, false);
    if primitive {
        return name(heap, receiver, &[]);
    }
    let prefix = if interface { "interface " } else { "class " };
    Ok(heap.string(prefix.encode_utf16().chain(binary.encode_utf16()).collect()))
}
