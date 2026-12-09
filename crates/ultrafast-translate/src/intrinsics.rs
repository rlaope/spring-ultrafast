use crate::{Key, Kind, Registry};

// Keep these owned by the lowering runtime, without requiring a JDK shim for
// language-level primitives, Java's launch ABI, and oracle stdout.
pub(crate) fn standard() -> Registry {
    let mut registry = Registry::default();
    for ty in [
        "java.lang.Object",
        "java.lang.String",
        "java.lang.System",
        "java.io.PrintStream",
        "java.lang.Throwable",
        "java.lang.Exception",
        "java.lang.RuntimeException",
        "java.lang.Record",
        "java.lang.Enum",
        "java.lang.ArithmeticException",
        "java.lang.NullPointerException",
        "java.lang.IndexOutOfBoundsException",
        "java.lang.ArrayIndexOutOfBoundsException",
        "java.lang.ArrayStoreException",
        "java.lang.NegativeArraySizeException",
        "java.lang.ClassCastException",
        "java.lang.IllegalArgumentException",
        "java.lang.IllegalStateException",
        "java.lang.Error",
        "java.lang.AssertionError",
        "java.lang.AutoCloseable",
        "java.lang.Iterable",
        "java.util.Iterator",
        "java.lang.Cloneable",
        "java.io.Serializable",
    ] {
        registry.intrinsic(Kind::Type, ty, None, "type");
    }
    for (name, descriptor) in [
        ("ordinal()", "()I"),
        ("name()", "()Ljava/lang/String;"),
        ("toString()", "()Ljava/lang/String;"),
        ("equals(java.lang.Object)", "(Ljava/lang/Object;)Z"),
        ("hashCode()", "()I"),
    ] {
        registry.intrinsic(
            Kind::Method,
            &format!("java.lang.Enum#{name}"),
            Some(descriptor),
            "enum_method",
        );
    }
    for (name, descriptor) in [
        ("java.lang.Iterable#iterator()", "()Ljava/util/Iterator;"),
        ("java.util.Iterator#hasNext()", "()Z"),
        ("java.util.Iterator#next()", "()Ljava/lang/Object;"),
    ] {
        registry.intrinsic(Kind::Method, name, Some(descriptor), "iterator_dispatch");
    }
    for wrapper in ["Boolean", "Byte", "Short", "Character", "Integer", "Long"] {
        let owner = format!("java.lang.{wrapper}");
        registry.intrinsic(Kind::Type, &owner, None, "type");
        for (sig, desc, handler) in [
            (
                "equals(java.lang.Object)",
                "(Ljava/lang/Object;)Z",
                "box_equals",
            ),
            ("hashCode()", "()I", "box_hash"),
            ("toString()", "()Ljava/lang/String;", "box_string"),
        ] {
            registry.intrinsic(Kind::Method, &format!("{owner}#{sig}"), Some(desc), handler);
        }
    }
    registry.intrinsic(Kind::Type, "java.lang.Number", None, "type");
    registry.intrinsic(Kind::Type, "java.lang.Comparable", None, "type");
    registry.intrinsic(
        Kind::Method,
        "java.lang.Throwable#getSuppressed()",
        Some("()[Ljava/lang/Throwable;"),
        "suppressed",
    );
    for annotation in ["java.lang.Override", "java.lang.SuppressWarnings"] {
        registry.intrinsic(Kind::Annotation, annotation, None, "source_annotation");
    }
    for annotation in [
        "Retention",
        "Target",
        "Inherited",
        "Documented",
        "Repeatable",
    ] {
        registry.intrinsic(
            Kind::Annotation,
            &format!("java.lang.annotation.{annotation}"),
            None,
            "annotation_metadata",
        );
    }
    for (class, constants) in [
        ("RetentionPolicy", &["SOURCE", "CLASS", "RUNTIME"][..]),
        (
            "ElementType",
            &[
                "TYPE",
                "FIELD",
                "METHOD",
                "PARAMETER",
                "CONSTRUCTOR",
                "LOCAL_VARIABLE",
                "ANNOTATION_TYPE",
                "PACKAGE",
                "TYPE_PARAMETER",
                "TYPE_USE",
                "MODULE",
                "RECORD_COMPONENT",
            ],
        ),
    ] {
        let owner = format!("java.lang.annotation.{class}");
        registry.intrinsic(Kind::Type, &owner, None, "annotation_metadata");
        let descriptor = format!("Ljava/lang/annotation/{class};");
        for name in constants {
            registry.intrinsic(
                Kind::Field,
                &format!("{owner}#{name}"),
                Some(&descriptor),
                "annotation_metadata",
            );
        }
    }
    registry.intrinsic(
        Kind::Field,
        "java.lang.System#out",
        Some("Ljava/io/PrintStream;"),
        "stdout",
    );
    for owner in [
        "java.lang.Object",
        "java.lang.Throwable",
        "java.lang.Exception",
        "java.lang.RuntimeException",
        "java.lang.Record",
        "java.lang.IllegalArgumentException",
        "java.lang.IllegalStateException",
        "java.lang.ArithmeticException",
        "java.lang.NullPointerException",
        "java.lang.Error",
        "java.lang.AssertionError",
    ] {
        registry.intrinsic(
            Kind::Constructor,
            &format!("{owner}#<init>()"),
            Some("()V"),
            "default_constructor",
        );
    }
    for (name, descriptor, handler) in [
        (
            "equals(java.lang.Object)",
            "(Ljava/lang/Object;)Z",
            "equals",
        ),
        ("hashCode()", "()I", "hash"),
        ("toString()", "()Ljava/lang/String;", "to_string"),
    ] {
        registry.intrinsic(
            Kind::Method,
            &format!("java.lang.Object#{name}"),
            Some(descriptor),
            handler,
        );
    }
    for (name, descriptor, handler) in [
        (
            "equals(java.lang.Object)",
            "(Ljava/lang/Object;)Z",
            "string_equals",
        ),
        ("hashCode()", "()I", "string_hash"),
        ("toString()", "()Ljava/lang/String;", "string_self"),
        ("length()", "()I", "length"),
        ("charAt(int)", "(I)C", "char_at"),
        ("isEmpty()", "()Z", "is_empty"),
    ] {
        registry.intrinsic(
            Kind::Method,
            &format!("java.lang.String#{name}"),
            Some(descriptor),
            handler,
        );
    }
    for operation in ["print", "println"] {
        for (ty, descriptor) in [
            ("java.lang.String", "Ljava/lang/String;"),
            ("java.lang.Object", "Ljava/lang/Object;"),
            ("boolean", "Z"),
            ("char", "C"),
            ("int", "I"),
            ("long", "J"),
            ("char[]", "[C"),
        ] {
            registry.intrinsic(
                Kind::Method,
                &format!("java.io.PrintStream#{operation}({ty})"),
                Some(&format!("({descriptor})V")),
                operation,
            );
        }
    }
    registry.intrinsic(
        Kind::Method,
        "java.io.PrintStream#println()",
        Some("()V"),
        "println",
    );
    registry
}

pub(crate) fn abi(registry: &Registry, standard: &Registry, key: &Key) -> bool {
    registry
        .get(key)
        .zip(standard.get(key))
        .is_some_and(|(actual, builtin)| {
            actual.rust == builtin.rust && actual.package.is_none() && actual.feature.is_none()
        })
}
