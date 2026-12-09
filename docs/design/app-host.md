# Generated Spring application host

This is the Rust contract between translated application code and the `host` and
`spring2` adapters. The translator owns heap layout, Java execution, and the
static tables. Runtime crates own bean selection and lifecycle, MVC, repository
and security behavior. A mapping or a metadata record alone does not establish
support for a Spring API.

## Ownership and execution

Import the ABI from `ultrafast_translate::runtime`. A generated workspace that
links adapters re-exports this same module (not a second copy of `Value`, `Heap`,
or `Thrown`). The generated library exports:

```rust
pub fn new_host() -> JavaResult<Box<dyn AppHost>>;
pub static APP_METADATA: AppMetadata;
```

The host owns one `Heap` and is `Send`, not `Sync`. `Value::Ref` stays valid for
that heap's lifetime and must not cross executions. A server serializes access
or gives execution to a dedicated owner; do not hold a host borrow across an
unrelated async wait. Hooks run against the heap already borrowed by generated
Java, not by locking or starting a second host. Existing `JavaDispatch` and
`Heap::invoke_virtual` remain unchanged and handle SAMs and erased virtual slots.

```rust
pub trait AppHost: Send {
    fn heap(&mut self) -> &mut Heap;
    fn metadata(&self) -> &'static AppMetadata;
    fn construct(&mut self, class: &str, descriptor: &str,
                 args: &[Value]) -> JavaResult;
    fn invoke(&mut self, id: MemberId<'_>, receiver: Option<Value>,
              args: &[Value]) -> JavaResult;
    fn read_field(&mut self, id: MemberId<'_>, receiver: Option<Value>) -> JavaResult;
    fn write_field(&mut self, id: MemberId<'_>, receiver: Option<Value>,
                   value: Value) -> JavaResult<()>;
}

pub struct MemberId<'a> {
    pub class: &'a str,
    pub name: &'a str,
    pub descriptor: &'a str,
}

impl Heap {
    pub fn app_metadata(&self) -> Option<&'static AppMetadata>;
    pub fn app_construct(&mut self, class: &str, descriptor: &str,
                         args: &[Value]) -> JavaResult;
    pub fn app_invoke(&mut self, id: MemberId<'_>, receiver: Option<Value>,
                      args: &[Value]) -> JavaResult;
    pub fn app_read_field(&mut self, id: MemberId<'_>, receiver: Option<Value>) -> JavaResult;
    pub fn app_write_field(&mut self, id: MemberId<'_>, receiver: Option<Value>,
                           value: Value) -> JavaResult<()>;
}
```

Use `ClassMetadata::name` and exact JVMS descriptors (e.g. `()V`, `(I)I`,
`Ljava/lang/String;`); `MemberId::class` identifies the declaring type. `None`
is the static receiver and `Some(Value::Null)` is a null instance receiver.
Ordinary instance calls dispatch virtually; private calls go directly to the
named declaration. Constructors are called only via `construct`; normal class
and instance initialization runs. A translated non-static inner class takes its
immediate enclosing instance before the descriptor's declared arguments; any
captured locals follow in generated layout order, described by `captures`.
Fields address the exact declaration, including hidden fields. Writes cannot
mutate `final` fields. Class initialization precedes mutable static field
access and static method invocation. Argument count and types are checked at
the host boundary. Invalid operations return a Java error (`NoSuchMethodError`,
`NoSuchFieldError`, `InstantiationError`, `NullPointerException`,
`IllegalAccessError` or `VerifyError`), not a Rust panic. A Java exception is
returned unwrapped as the original `Thrown(Value::Ref(...))`.

## Build-time metadata

These tables are immutable, emitted by the translator, and require no runtime
classpath or annotation parsing. Strings naming a Java type use the attributed
class name; `binary_name` keeps the JVM spelling for nested types. Source member
order and parameter declaration order are preserved. Use the descriptor, not a
parameter name or a generic signature, to identify an overload.

```rust
pub struct AppMetadata {
    pub classes: &'static [ClassMetadata],
    pub classpath: &'static [ClasspathClass],
    pub resources: &'static [PackedResource],
}
pub enum Origin {
    Source { file: &'static str, line: usize },
    Classpath { entry: &'static str },
    Platform,
}
pub struct ClasspathClass {
    pub binary_name: &'static str,
    pub entry: &'static str,
}
pub struct ClassMetadata {
    pub name: &'static str,
    pub binary_name: &'static str,
    pub origin: Origin,
    pub modifiers: u16,
    pub generic_signature: Option<&'static str>,
    pub superclass: Option<&'static str>,
    pub interfaces: &'static [&'static str],
    pub enclosing: Option<&'static str>,
    pub captures: &'static [&'static str],
    pub annotations: &'static [AnnotationSite],
    pub methods: &'static [MethodMetadata],
    pub fields: &'static [FieldMetadata],
}
pub struct MethodMetadata {
    pub id: MemberId<'static>,
    pub origin: Origin,
    pub modifiers: u16,
    pub generic_signature: Option<&'static str>,
    pub annotations: &'static [AnnotationSite],
    pub parameters: &'static [ParameterMetadata],
    pub interceptors: &'static [&'static str],
}
pub struct FieldMetadata {
    pub id: MemberId<'static>,
    pub origin: Origin,
    pub modifiers: u16,
    pub generic_signature: Option<&'static str>,
    pub annotations: &'static [AnnotationSite],
    pub injection: Injection,
}
pub struct ParameterMetadata {
    pub name: Option<&'static str>,
    pub descriptor: &'static str,
    pub modifiers: u16,
    pub annotations: &'static [AnnotationSite],
    pub injection: Injection,
}
pub enum Injection { None, Constructor, Autowired, Value }
pub struct PackedResource {
    pub path: &'static str,
    pub origin: &'static str,
    pub bytes: &'static [u8],
}
```

`modifiers` uses JVM access bits in the context of the owning declaration.
`generic_signature` is the JVMS signature, with `None` when no Signature
attribute is needed. A classfile parameter name is absent if not emitted.
`Injection::Constructor` denotes an ordinary constructor parameter; this is
not a vote to instantiate every constructor. The bean factory selects the
constructor, honors required/optional semantics from annotations, and resolves
qualifiers. `FieldMetadata::injection` and parameter injection tags are generated
from attributed `@Autowired` and `@Value` declarations; values stay in the
annotation arguments. A runtime cannot use tags to bypass unsupported shape
checks at build time.

Reuse `runtime::{AnnotationSite, AnnotationValue, Retention}`. Explicit and
default values are attributed before emission, including enum/class names,
arrays and nested values. `SOURCE` is omitted; `CLASS` is not visible to
Spring. Meta-annotations are direct annotations on annotation-type metadata;
walk from the site to its annotation type with a cycle guard and honor
`Retention::Runtime` at each step. Do not flatten independent paths or silently
replace missing defaults with empty values. Source locations are one-based.
Classpath origin identifies the first supplying JAR or directory in javac's
ordered classpath; it is not a runtime file dependency.

## Repositories and interception

Handlers work on the same heap. Register a handler before handing a runtime
object to translated application code. A generated method stub passes the
interface declaration (including erased descriptor), receiver and original
arguments. Overloads and inherited methods keep the actual declaring interface.
Concrete implementations, interface default methods and SAM closures retain
Java dispatch priority. A missing handler fails as `AbstractMethodError`.

```rust
pub type AbstractHandler = fn(&mut Heap, MemberId<'static>, Value, &[Value]) -> JavaResult;
pub type Proceed<'a> = dyn FnMut(&mut Heap, Value, &[Value]) -> JavaResult + 'a;
pub type Interceptor = fn(&mut Heap, MemberId<'static>, Value, &[Value],
                          &mut Proceed<'_>) -> JavaResult;
impl Heap {
    pub fn register_abstract_handler(&mut self, interface: &str, handler: AbstractHandler);
    pub fn invoke_abstract(&mut self, id: MemberId<'static>, receiver: Value,
                           args: &[Value]) -> JavaResult;
    pub fn register_interceptor(&mut self, annotation: &str, interceptor: Interceptor);
}
```

A repository receiver is a heap identity registered as implementing the
interface; adapter state may be attached with `Heap::set_native`. Generated
stubs handle the interface call when there is no Java implementation. An
external interface still needs a linked registry entry; its ordinary instance
adapter (`fn(&mut Heap, Value, &[Value]) -> JavaResult`) can forward the exact
interface/member/descriptor to `Heap::invoke_abstract`. Having a classpath
interface declaration alone does not link it or grant support.
`intercept = true` on an annotation mapping marks a runtime-retention
interception point. The wrapper surrounds the Java body (not just the external
host call) or the registered handler of a bodyless interface stub, so direct,
virtual, and reentrant execution see it once per invocation. A concrete override
without the annotation does not enter the interface stub. The chain follows
generated annotation order; an interceptor may short-circuit, call `proceed`, or
observe/replace its result. Static methods pass
`Value::Null` to the chain. An unregistered required interceptor fails closed;
it does not silently call the body. Do not hold `native_mut` across `proceed` or
another call into Java.

## Boot boundary

The CLI discovers classpath facts and resources and runs the generated
`ultrafast-preflight` helper before building the final executable. A linked
static `SpringApplication.run` mapping must specify `preflight` as a Rust
function path in the same adapter package:

```rust
pub fn preflight(metadata: &AppMetadata) -> Result<(), String>;
```

The `host` adapter builds the native Boot plan from `metadata`, then calls the
existing `ultrafast_boot::Plan::evaluate_build(&StandardEnvironment,
&DefaultListableBeanFactory) -> Result<Vec<String>, BootError>` on a fresh
factory seeded with translated user definitions. The helper passes only static
facts: it does not create a host, run Java main, execute bean bodies, or start
a server. Return an origin-aware `UF0100` and issue URL for unsupported
configuration; the CLI refuses to build the application executable. An
unlinked startup or preflight is `UF0001`. `--check-only` does not run Cargo or
preflight. At startup the runtime rebuilds the plan against the same embedded
facts and reevaluates conditions that depend on the runtime environment/profiles.

`PackedResource::path` is slash-relative to the resource root; classpath
WebJars are under `META-INF/resources/webjars/`. Bytes are embedded unchanged;
`origin` is a diagnostic label, not a runtime lookup location. The generated
main creates the host and invokes the translated Java main with its real argv;
it does not replace the Java method or skip user statements before or after
`SpringApplication.run`. The mapping for the app overload of that call is a
normal static adapter:

```rust
pub fn run(heap: &mut Heap, args: &[Value]) -> JavaResult;
```

`host` binds this adapter in `mappings/spring-boot/`. It reads `app_metadata()`
and owns the translated Boot startup and context identity. `spring2` uses the
same heap operations and metadata for factories, MVC handlers, advice and
formatters. `SpelObject`/live getters use the existing generated property
bridge; a conversion to JSON is not a substitute for the live Java object.
