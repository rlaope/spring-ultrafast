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

The host owns one `Heap` and is `Send`, not `Sync`. A live `Value::Ref` keeps
its identity and must not cross executions. The servlet host, when
linked, takes ownership of the **same** execution after translated `main`
returns. A successful Boot call records the pending servlet launch on that
heap and returns its context reference to Java; it does not run a second main
or move the heap while Java borrows it. An exception escaping `main` prevents
launch. Bean, context and repository identities live for the application;
request arguments, errors and models belong to the request being served.

The HTTP acceptor passes an owned request to the execution owner and receives
owned response bytes and headers. It never receives Java references. Allow at
most one active request per execution. Do not hold a heap borrow across an
unrelated async wait. Hooks run against the heap already borrowed by generated
Java, not by locking or starting a second host. Existing `JavaDispatch` and
`Heap::invoke_virtual` handle SAMs and erased virtual slots.

The metadata route plan pairs each handler with its exact HTTP method and
return category. Request parameters use both the query string and decoded
POST form fields, in servlet order. A translated `ResponseEntity<String>`
keeps its body reference until the final HTTP conversion and its status takes
precedence over the handler's `@ResponseStatus`. Typed controller advice runs
on the original thrown reference before HTTP conversion; returning an error
response never becomes a second Java execution.

After a controller returns, release its borrow before invoking the view
resolver. Generated `spel::ViewScope::new(Box<dyn AppHost>)` temporarily owns
the existing execution. `value(Value)` wraps a reference from that execution;
getters borrow only for the duration of the Java call. Nested properties wrap
returned references in the same scope. `into_host()` returns ownership and
invalidates all outstanding views, including any clones retained by a
resolver. The generated host exposes this factory to MVC via `AppHost::view_factory`;
`AppView` erases the expression value type at the adapter boundary so the heap
crate does not depend on SpEL. The servlet request owner always reclaims the
host after rendering, including on template errors. Do not render from a Java callback that already borrows the heap;
reentrant property access fails rather than deadlocking. Never convert the
controller's model to JSON to make rendering easier. A getter failure fails
the render rather than being replaced by null. The HTTP boundary serializes
only the final response.

### Servlet heap safe point

The serialized owner collects at the start of the next translated request,
before invoking any controller or security filter. The previous response and
its Java frames are gone, and `AppView::into_host` has invalidated the view
scope. The host roots the application context and its bean registry, mounted
callbacks, and live session locale/flash values. Spring cache entries hold
`RootedValue` handles, also through pending commits. Native state attached to
Java objects declares its own edges or is explicitly audited as a leaf. If a
reachable opaque payload cannot be traced, the owner logs its Java class and
Rust payload type once and retains the whole heap rather than guessing. After
4,096 slots or 4 MiB of array/string backing allocations, the next safe point
attempts another sweep; there is no collection inside a request.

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
    pub boot_calls: &'static [BootCall],
}
pub struct BootCall {
    pub member: MemberId<'static>,
    pub primary: &'static str,
    pub file: &'static str,
    pub line: usize,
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
interception point. The generated wrapper surrounds the Java body (or
registered abstract handler). Generic interceptors see direct and virtual
invocations. Spring transaction/cache interceptors are separately registered
as proxy-only: an external call reaches the proxy, but the wrapper invokes
the body with the original target. Calls on `this`, including self-invocation
of another annotated method, do not reenter Spring advice. A concrete
override without the annotation does not enter the interface stub. The chain
follows generated annotation order; an interceptor may short-circuit, call
`proceed`, or observe/replace its result. Static methods pass
`Value::Null` to the chain. An unregistered required interceptor fails closed;
it does not silently call the body. Do not hold `native_mut` across `proceed` or
another call into Java.

## Boot boundary

The CLI discovers classpath facts and resources and runs the generated
`ultrafast-preflight` helper before building the final executable. Each mapping
owner may attach a `preflight` Rust function path in its adapter package. Run
only hooks for linked mappings; deduplicate by function path and order by
path, independent of file order and reference order. Each receives the same
immutable metadata. Stop and report the first rejection, without building
the app. The static `SpringApplication.run` mapping requires a preflight hook:

```rust
pub fn preflight(metadata: &AppMetadata) -> Result<(), String>;
```

The `host` adapter builds the native Boot plan from `metadata`, then calls the
existing `ultrafast_boot::Plan::evaluate_build(&StandardEnvironment,
&DefaultListableBeanFactory) -> Result<Vec<String>, BootError>` on a fresh
factory seeded with translated user definitions. The helper passes static
facts, including the selected Spring Boot startup
member and its attributed argument shapes and source position. In particular,
a supported primary must be an attributed class literal. Reject dynamic or
unsupported primary arguments before the application executable is built;
use source-located `UF0001`/`UF0002` with the issue URL. Use source-located
`UF0100` for unsupported configuration. `--check-only` does not run Cargo or
preflight. The static helper does not create a host, run Java main, execute
bean bodies, or start a server. Executing a `RuntimeHintsRegistrar` belongs
to a separate AOT phase, not to static preflight.

At startup the runtime rebuilds the plan against the same embedded facts and
reevaluates conditions that depend on the runtime environment and profiles.
The host links translated bean definitions before constructing beans, and
installs repository handlers and transaction/cache advice before any
translated method can call them. Controller, formatter, validator and
repository adapters use the heap that owns those beans. Repositories pass
bound parameters to the store planners and hydrate entities into that heap;
the transaction owns the persistence context, and rollback must not publish
cache entries. Unsupported annotations do not become marker-only mappings
so that boot can proceed.

The CLI uses the compile classpath for javac and resolves the runtime
classpath separately for application inputs. Runtime-only JDBC drivers and
WebJars are visible to preflight, while compile-only classes do not select
runtime auto-configuration. `--classpath`, when explicitly provided, supplies
both roles.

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

`mappings/spring-boot/application-host.toml` links this adapter. It reads
`app_metadata()` and owns Boot startup and context identity. It may schedule
one `ApplicationLaunch` in the heap using a heap-local context reference;
the generated runner consumes that launch only on successful main return.
The servlet handoff supplies the original host to descriptor-selected MVC
handlers. The HTTP golden covers scalar path/query/form values, status and
exception advice, `Model`/`ModelMap`/`ModelAndView`, and live view getter side
effects across requests. Form binding invokes the controller's `@InitBinder`,
sets supported Bean properties through translated setters, and validates that
same object. `BindingResult` and invalid submitted values are supplied to the
Spring dialect; failures are neither written to storage nor replaced by null.
A redirect's flash values stay heap-local and are matched and consumed once
by session, target path and target query. The transport applies the servlet
context prefix once. The repository plan registers one runtime proxy per
scanned interface and validates field, table, id and query metadata before
build. The Boot-owned H2 pool is ready before repository injection. A
translated request enters a blocking region for JDBC work, avoiding a nested
async executor; the serialized application still owns every Java reference.
JPQL and PartTree produce bound SQL, and rows hydrate declared fields on
that same heap. `@Transactional` joins the active REQUIRED transaction or
owns a new H2 transaction and its entity identity map. Unchecked Java errors
mark that transaction for rollback, preserving the thrown object for MVC.
`@Cacheable` uses the Boot named cache manager; writes made inside an active
transaction are published only after commit. The translated scope here is
method advice on simple concrete services, default transaction options, and
a single `long` cache key with an `int` result. The HTTP differentials exercise
commit, rollback, cache misses/hits, and self-invocation bypass.

`SpelObject`/live getters use the existing generated property bridge; a
conversion to JSON is not a substitute for the live Java object.

## Servlet plan and Boot-owned datasource

The servlet plan composes path-only class `@RequestMapping` with bounded method mappings before checking path-variable names. Named `ModelAndView` supports inferred attributes while retaining the original Java reference. The Boot-owned JDBC source may be embedded H2 or PostgreSQL, based on classpath and active config. Repository plans compile separately for the relevant dialects, select the actual pool at startup, and keep a backend-specific REQUIRED transaction and identity map on the same heap.

## Build-time AOT hooks

A runtime-retained registry annotation may declare an `aot` hook in addition to `preflight`. After static preflight, generated builds run these hooks in path order on a new build-time `AppHost` without invoking application main. The bounded `@ImportRuntimeHints` Boot-primary adapter validates registrar shape statically, invokes each unique translated registrar on that heap, and emits `aot/runtime-hints.json`. A throwing registrar fails the build with its import annotation location; registrar state is not transferred to the runtime heap.

## Boot MVC mounts for the unchanged PetClinic

After translated `main` returns, Boot mounts the application's own MVC
extensions on the servlet dispatcher, each against its original singleton
on the request heap:

- **Interceptors and locale.** A scanned `WebMvcConfigurer#addInterceptors`
  runs once. A named translated `localeResolver` factory selects the
  `SessionLocaleResolver`; query and form locale changes apply before binding
  and are stored with flash targets under one servlet session. The resolved
  tag is request-scoped metadata for Thymeleaf and redirects, not a rewritten
  `Accept-Language` header. Until a session cookie is returned, same-context
  links carry the active session ID after resource URL resolution.
- **Forms and formatters.** Model factories run before the handler on the
  real model map. Form arguments reuse named model references and bind
  inherited JavaBean setters. A registered `Formatter` parses and prints owned
  bean state, including option selection and retained `BindingResult` errors.
  Validation messages resolve through the Boot `MessageSource` and the
  request locale before the built-in fallback. Conversion failures keep the
  rejected value. Strict `LocalDate` accepts ISO DATE and `yyyy-MM-dd`.
- **Repository advice.** Installed repository interfaces may advise supported
  public abstract methods. A managed wrapper calls the original receiver and
  keeps its transaction and identity map. Read-only REQUIRED and default cache
  advice may be combined; no-arg, `Pageable` (page and size, or unpaged) and
  primitive keys stay distinct. Results are published only on commit.
  Concrete self-invocation still bypasses proxy advice, as in Spring.
- **Body negotiation.** A body-returning route may plan a JAXB root bean from
  OXM metadata beside a Jackson 3-style getter plan. MVC negotiates the media
  type before any getter runs, and both converters read the controller's
  original response reference.
- **Static resources and errors.** The packed classpath's standard static
  roots and `/webjars/**` are served after Java routes; versionless WebJar
  links and rendered `@{...}` URLs use the same inventory. Error views keep
  the original request, locale and session, and resolve by status, series,
  then generic view.
- **Banner.** Console mode is the default. Boot prints a packed UTF-8
  `banner.txt` or the standard logo, with version placeholders from the
  resolved Spring Boot artifact. `off` suppresses output; other modes,
  locations or encodings are build errors at their source line.

## Actuator on the application dispatcher

Endpoint availability is derived from the Java classpath and conditions, not
from the native implementation list. Selected endpoints are mounted on the
application dispatcher after `main`. Cache inventory and mutations read the
live cache manager; logger and thread reports describe the running native
process and never invent Java stack frames. SBOMs are served from packed
bytes in their detected format. The scheduled task inventory is empty for the
supported model, and scheduling annotations remain unlinked. A wildcard
exposure whose resolved Java inventory contains an endpoint the runtime does
not implement fails the build; it is never silently narrowed.

## Spring Security on the servlet host

Boot resolves one servlet `SecurityFilterChain` factory and an optional
`WebSecurityCustomizer`, building a factory-local `HttpSecurity` on the same
heap. The built chain is validated before the listener opens. The firewall
and translated Java filters run before MVC lookup, including for unknown
routes. MVC then invokes the handler with the already-borrowed heap, without
re-acquiring the serialized owner, and returns the actual status and commit
state to the Java filter. Request references are invalidated before the
response is handed off.

- **CORS and request cache.** The translated `addCorsMappings` callback runs
  once before serving, on the original bound properties bean. Security uses
  those mappings for preflights before authentication. The default request
  cache saves a bounded browser request in the servlet session and replays
  its headers after a matching `continue` request; it never makes a bearer
  authentication persistent. Stateless chains create no saved request.
- **Principals.** A direct, empty-expression `@AuthenticationPrincipal` is
  resolved on the authorized heap from the attributed reference type and
  `errorOnInvalidType`. The anonymous token is installed only when no real
  authentication exists and never satisfies `authenticated`. Typed argument
  errors reach MVC advice before response conversion.
- **Blocking work in filters.** When the synchronous filter drives MVC's
  async dispatcher, the translated handler runs in a blocking region with the
  borrowed heap, so repository callbacks can use JDBC without nesting a Tokio
  runtime or releasing the request owner.

Factory methods that translated Java calls directly, or that need CGLIB
enhancement, remain build errors. Secured views and non-stateless session
policies stay fail-closed until they are covered by HTTP differentials.
