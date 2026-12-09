# Mapping registry v1

The translator links external symbols from attributed Java HIR, never from import text or a bare method name. Registry files are UTF-8 TOML under `mappings/jdk/`, `mappings/spring/`, and `mappings/libs/<library>/`. The build recursively loads `.toml` files in lexical path order. A duplicate key (even across directories) is an error; registration is not a shadowing mechanism.

```toml
version = 1

[[mapping]]
kind = "type"
symbol = "example.Widget"
rust = "example_runtime::Widget"

[[mapping]]
kind = "method"
symbol = "example.Widget#name()"
descriptor = "()Ljava/lang/String;"
rust = "example_runtime::name"
crate = "example-runtime"
feature = "widget"

[[mapping]]
kind = "annotation"
symbol = "example.Component"
rust = "example_runtime::register_component"
```

- `kind` is one of `type`, `method`, `constructor`, `field`, `annotation`. Annotation uses map separately from type references. `symbol` is the `hir::Symbol.id`, including the declaring binary name and erased parameter list where applicable; preserve javac's identifiers exactly. `descriptor` is required for methods, constructors, and fields (JVMS syntax, including the result type for methods); it is forbidden for types and annotations.
- `rust` names a Rust path with an adapter contract, or a translator intrinsic with the reserved `intrinsic::` prefix. The latter are translator-owned and must have an implementation. For an instance call, the adapter receives the heap, receiver, and evaluated arguments; static calls and constructors receive the heap and arguments. Returned values and throws follow the Java object model. A field mapping is not assumed writable or constant; those are separate operations. For annotations, the path identifies a codegen/metadata handler, not permission to discard the annotation.
- Optional `crate` is the dependency package name and `feature` selects a required Cargo feature; `feature` without `crate` is invalid. Resolve dependencies through the project's trusted runtime crate configuration, not an arbitrary Cargo source nominated by Java input. Code generation must reject an entry with no supported adapter ABI, even if the entry satisfies symbol inventory.
- A registered native path does not make a construct supported by itself. The translator must preserve argument evaluation, receiver identity, failures, and any side effects. Example names above illustrate the format only.

When lookup fails, report `UF0001 unsupported <symbol> at <file>:<line>` plus a percent-encoded URL to `https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=...`. Include the symbol and UF code in query fields; a syntax/lowering gap may use the same diagnostic format with the construct named. Inventory mode should collect and deduplicate missing external symbols, preserving source locations; it is not a successful executable build. Never emit placeholder mappings or discard behavior-changing calls to get a generated crate to compile.
