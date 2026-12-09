# Mapping registry v1

The translator links external symbols from attributed Java HIR, not import text or a bare method name. Put UTF-8 TOML files under `mappings/jdk/`, `mappings/spring/` (including Jakarta APIs) or `mappings/libs/<library>/`. Files are loaded recursively in lexical order. Duplicate keys, including built-in keys, are errors. The `intrinsic::` namespace is reserved for the translator.

## Write an adapter

1. Inspect the attributed symbol ID and JVM descriptor (the latter includes the result type for methods). Preserve both exactly. The descriptor is required for `method`, `constructor` and `field`, and forbidden for `type` and `annotation`.
2. Put the adapter in a trusted Rust runtime crate depending on `ultrafast-translate` for `ultrafast_translate::runtime::{Heap, Value, JavaResult}`. Generated code and adapters use the same heap. A `Value::Ref` is local to that heap; never use another heap or substitute a Rust address for Java identity. Use the heap for strings, arrays, exceptions and boxing. A constructor can attach private typed crate state to its existing receiver with `Heap::set_native` and recover it with `Heap::native_mut`.
3. Register a qualified Rust function path and its Cargo package. `rust` accepts a path, not an arbitrary Rust snippet. The translator supplies the template inputs below in the shown order; there are no text interpolation variables. Set `static = true` for static methods and fields. Optional `feature` activates one required Cargo feature; the generated manifest unions features across all linked entries for each crate.
4. `ultrafast build` embeds every shipped `mappings/**/*.toml` and binds all referenced adapters from the CLI checkout's `crates/` tree (including nested packages). Add trusted entries with `--mappings <root>` and explicit package sources with `--adapter-crate PACKAGE=DIR` (repeat either option as needed). Repeating a shipped mapping with identical contents is harmless; conflicting entries are errors. An explicit package source is used before the shipped default. The Java project does not select arbitrary dependency sources. Rust checks the function path, signature and enabled feature when the generated workspace is built. Do not register a placeholder to make check-only succeed.

For a redistributable CLI, build with `ULTRAFAST_RELEASE_REGISTRY=1` to pin all
shipped adapter and shared-runtime dependencies to the CLI release version from
Cargo's registry, not local paths. A source release built outside the repository
must stage the same mapping tree at `crates/ultrafast-cli/registry/` (next to
its `Cargo.toml`, as `registry/` in the packaged crate). Publish the named
adapters and shared runtime crates at the matching version before distributing
the CLI.

For a mapped single-abstract-method interface, its `type` entry also declares the erased slot and any use-site type parameters. For example, `java.util.function.Function` declares `sam = { method = "apply(java.lang.Object)", parameters = ["$0"], result = "$1" }`. The `method` entry still links the interface call; the generated lambda class implements the erased slot, applying casts to the specialized argument and adapting its result. `$0`, `$1`, … are the interface's zero-based type-argument slots. Use literal Java type names (`int`, `void`, `java.lang.String`) for fixed SAM parameter and result types.

| `kind` | Function parameters and result |
| --- | --- |
| `type` | `(heap: &mut Heap) -> ()`. Register the mapped type's direct superclass/interfaces and any required heap metadata. This setup runs once per heap, before Java source entry; it is not Java static initialization. Active-use initialization with side effects belongs in the mapped operations. |
| Static `method` | `(heap: &mut Heap, arguments: &[Value]) -> JavaResult` |
| Instance `method` | `(heap: &mut Heap, receiver: Value, arguments: &[Value]) -> JavaResult`. Evaluation of the receiver and arguments precedes the null check; virtual calls preserve translated overrides. Register mapped `equals`, `hashCode` and `toString` overrides even if not explicitly called by name. |
| `constructor` | `(heap: &mut Heap, receiver: Value, arguments: &[Value]) -> JavaResult`. Initialize the existing object and return `Ok(Value::Void)`. |
| Static `field` | Getter `(heap: &mut Heap) -> JavaResult`; optional `write` setter `(heap: &mut Heap, value: Value) -> JavaResult<()>`. |
| Instance `field` | Getter `(heap: &mut Heap, receiver: Value) -> JavaResult`; optional `write` setter `(heap: &mut Heap, receiver: Value, value: Value) -> JavaResult<()>`. Without `write`, mutable use fails lowering. |
| `annotation` | `(heap: &mut Heap, site: AnnotationSite) -> JavaResult<()>`. Set `retention` to `SOURCE`, `CLASS`, or `RUNTIME` from the version being mapped (the class-file reader reports it). `SOURCE` is not emitted; `CLASS` is available as build metadata but does not invoke the runtime callback; `RUNTIME` also invokes the callback once per mapped occurrence at heap setup. `AnnotationSite` includes source location, attributed target and explicit element values. |

A mapped collection that creates a concrete iterator at runtime may register
its `iterator()`, `hasNext()` and `next()` slots with `Heap::register_virtual`.
Use the actual receiver class and erased method signature. These slots are
consulted for virtual calls not already resolved by generated dispatch, and
are invoked with the same instance-method adapter signature.

Adapters call back through `heap.invoke_virtual(receiver, "apply(java.lang.Object)", args)`.
Pass the erased slot without the declaring class and pass values from the same
heap. This dispatches interface methods, including generated SAM objects and
checked bridges, as well as `equals(java.lang.Object)`, `hashCode()`,
`toString()` and `compareTo(java.lang.Object)` on comparable objects. Release
any borrow of native payload state before calling back. Propagate `JavaResult`
with `?` to preserve the thrown Java object across both boundaries. For a host
that holds a dispatch trait object, the generated library exports
`GeneratedDispatch: runtime::JavaDispatch`; generated heaps install it before
running setup hooks.

A Class token (`Heap::class_object`) is canonical per represented type and heap.
Read it with `Heap::represented_class`; `Heap::class` still reports
`java.lang.Class`. Class adapters can use `object_class`,
`class_is_assignable_from` and `class_name` on the same heap. Register the JVM
binary and simple names with `set_class_names` for adapter-created classes
where the Java name differs from the heap's type key.

A mapped `String` constructor must initialize the receiver it was given, not
allocate another String. `Heap::initialize_string` installs owned UTF-16 units
exactly once; `initialize_string_chars` copies a Java `char[]`, and
`initialize_string_utf8` decodes a Java `byte[]` using the OpenJDK 18+ UTF-8
default with Java malformed-sequence replacement.

Exceptions thrown by an adapter use the same heap state as intrinsic faults.
Constructors can call `initialize_throwable` (use `None` for an unset cause,
`Some(Value::Null)` for an explicitly null cause) or
`initialize_throwable_from_cause` for Java's virtual `cause.toString()` message.
Use `throw_with_message` for a newly thrown exception with Rust text.

Use `Value::Void` for Java `void`. Return Java exceptions via `Err(heap.throw("java.lang.…"))` or propagate the original `Thrown`. Do not use a Rust panic for a Java exception.

## Restrict a mapping to attributed argument types

A static method or constructor may also limit a direct argument to an exact
javac expression type (not the formal descriptor and not a dynamic cast):

```toml
typed_arguments = [{ index = 1, exact_type = "org.springframework.ui.ModelMap" }]
```

For example, the native `ModelAndView(String, Map)` mapping currently consumes
the MVC `ModelMap` representation, not arbitrary `Map` implementations. A
`Map`-typed variable or constructor reference with no attributable argument
fails with UF0001 at the source site rather than linking the general overload.

## Restrict a mapping to compile-time values

A static method or constructor can require one or more constant arguments:

```toml
constant_arguments = [{ index = 0, one_of = ["HmacSHA256"] }]
```

`index` is zero based (not counting a receiver). Values are written as strings:
Java text for `String` and javac's typed constant text for primitives (for example
`"true"`, `"42"`, or `"65"` for a `char` code unit). Selection is exact and
case-sensitive. The expression must be a javac constant of the declared parameter
type; use a typed literal or explicit constant cast for primitive conversions.
Null, a runtime argument, an unlisted constant or a method reference to the
restricted operation is rejected as UF0001 at the use site. Restrictions are not
permitted on virtual methods, where an invocation could reach the mapping via
an unrestricted override slot.

## Worked example

For `Math.abs(int)` in a package `adapter-fixture`, with feature `math`:

```toml
version = 1

[[mapping]]
kind = "type"
symbol = "java.lang.Math"
rust = "adapter_fixture::math_type"
crate = "adapter-fixture"

[[mapping]]
kind = "method"
symbol = "java.lang.Math#abs(int)"
descriptor = "(I)I"
static = true
rust = "adapter_fixture::abs"
crate = "adapter-fixture"
feature = "math"
```

```rust
use ultrafast_translate::runtime::{Heap, JavaResult, Value};

pub fn math_type(h: &mut Heap) {
    h.set_parents("java.lang.Math", &["java.lang.Object"]);
}

#[cfg(feature = "math")]
pub fn abs(h: &mut Heap, args: &[Value]) -> JavaResult {
    match args {
        [Value::Int(n)] => Ok(Value::Int(n.wrapping_abs())),
        _ => Err(h.throw("java.lang.VerifyError")),
    }
}
```

An annotation entry with `retention = "RUNTIME"` may set `intercept = true`.
The translator uses the annotation's actual attributed retention and wraps the
annotated translated Java body. The annotation's existing setup callback may
install the interceptor via `Heap::register_interceptor`. Missing interceptors
fail closed before the Java body or abstract interface handler. Constructors
and bodyless class declarations used as interception points are rejected at
their source. See [the host contract](app-host.md).

`cargo test -p ultrafast-translate --test adapter` runs a real JDK/runtime fixture, including a mapped type, static and virtual methods, constructor, field, marker annotation and feature selection, and compares JVM/native stdout byte for byte.

Missing external links report `UF0001 unsupported <symbol> at <file>:<line>` with a prefilled issue URL. Linking a symbol does not by itself implement an unsupported Java construct. Never emit a placeholder mapping or discard behavior-changing calls to get a workspace to compile.
