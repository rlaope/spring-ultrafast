//! Heap identity and Java value storage used by generated programs.
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference(usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Void,
    Null,
    Boolean(bool),
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(Reference),
}

impl Value {
    pub fn default_for(ty: &str) -> Self {
        match ty {
            "boolean" => Self::Boolean(false),
            "byte" => Self::Byte(0),
            "short" => Self::Short(0),
            "char" => Self::Char(0),
            "int" => Self::Int(0),
            "long" => Self::Long(0),
            "float" => Self::Float(0.0),
            "double" => Self::Double(0.0),
            "void" => Self::Void,
            _ => Self::Null,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thrown(pub Value);
pub type JavaResult<T = Value> = Result<T, Thrown>;
pub type VirtualAdapter = fn(&mut Heap, Value, &[Value]) -> JavaResult;
pub type AbstractHandler = fn(&mut Heap, MemberId<'static>, Value, &[Value]) -> JavaResult;
pub type Proceed<'a> = dyn FnMut(&mut Heap, Value, &[Value]) -> JavaResult + 'a;
pub type Interceptor =
    fn(&mut Heap, MemberId<'static>, Value, &[Value], &mut Proceed<'_>) -> JavaResult;

/// A generated program's re-entrant virtual dispatch table. Implementations
/// borrow the execution's heap only for the duration of the call, so callbacks
/// can invoke adapters again and throw the original Java exception reference.
pub trait JavaDispatch: std::fmt::Debug + Sync {
    /// Invoke an erased slot, e.g. `apply(java.lang.Object)` (no owner).
    fn invoke_virtual(
        &self,
        heap: &mut Heap,
        receiver: Value,
        slot: &str,
        args: &[Value],
    ) -> JavaResult;
}

/// A declared Java member, selected by its full erased JVM descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberId<'a> {
    pub class: &'a str,
    pub name: &'a str,
    pub descriptor: &'a str,
}

/// Link the generated live view without requiring expression dependencies in
/// the Java heap crate. The renderer and generator agree on the boxed value.
pub type ViewFactory = fn(Box<dyn AppHost>) -> Result<Box<dyn AppView>, String>;

#[derive(Clone, Copy, Debug)]
pub struct ViewFormat {
    pub matches: fn(&mut Heap, &str) -> bool,
    pub print: fn(&mut Heap, &str, Value) -> JavaResult,
}

pub trait AppView: Send {
    fn value(&self, value: Value) -> Result<Box<dyn Any + Send + Sync>, String>;
    fn into_host(self: Box<Self>) -> Result<Box<dyn AppHost>, String>;
}

/// An isolated translated application. Use the heap entry points to reenter
/// Java when a method adapter already receives `&mut Heap`.
pub trait AppHost: Send {
    fn heap(&mut self) -> &mut Heap;
    fn metadata(&self) -> &'static AppMetadata;
    fn view_factory(&self) -> Option<ViewFactory> {
        None
    }
    fn construct(&mut self, class: &str, descriptor: &str, args: &[Value]) -> JavaResult {
        self.heap().app_construct(class, descriptor, args)
    }
    fn invoke(&mut self, id: MemberId<'_>, receiver: Option<Value>, args: &[Value]) -> JavaResult {
        self.heap().app_invoke(id, receiver, args)
    }
    fn read_field(&mut self, id: MemberId<'_>, receiver: Option<Value>) -> JavaResult {
        self.heap().app_read_field(id, receiver)
    }
    fn write_field(
        &mut self,
        id: MemberId<'_>,
        receiver: Option<Value>,
        value: Value,
    ) -> JavaResult<()> {
        self.heap().app_write_field(id, receiver, value)
    }
}

/// Lookup tables supplied by the generated workspace; separate from erased SAM dispatch.
#[doc(hidden)]
pub trait HostDispatch: std::fmt::Debug + Sync {
    fn construct(
        &self,
        heap: &mut Heap,
        class: &str,
        descriptor: &str,
        args: &[Value],
    ) -> JavaResult;
    fn invoke(
        &self,
        heap: &mut Heap,
        id: MemberId<'_>,
        receiver: Option<Value>,
        args: &[Value],
    ) -> JavaResult;
    fn field(
        &self,
        heap: &mut Heap,
        id: MemberId<'_>,
        receiver: Option<Value>,
        write: Option<Value>,
    ) -> JavaResult;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retention {
    Class,
    Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationValue {
    Constant(&'static str, &'static str),
    /// A String constant that cannot be represented as a Rust `str`.
    Utf16(&'static [u16]),
    Enum(&'static str),
    Class(&'static str),
    Array(&'static [AnnotationValue]),
    Annotation(&'static str, &'static [(&'static str, AnnotationValue)]),
}

/// Class-file-equivalent metadata. SOURCE annotations are not emitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnotationSite {
    pub target: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub line: usize,
    pub retention: Retention,
    pub arguments: &'static [(&'static str, AnnotationValue)],
}

/// Static, build-time input for a translated application's runtime adapters.
#[derive(Debug)]
pub struct AppMetadata {
    pub classes: &'static [ClassMetadata],
    pub classpath: &'static [ClasspathClass],
    pub resources: &'static [PackedResource],
    pub boot_calls: &'static [BootCall],
}

/// A statically selected call to the linked Boot startup adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootCall {
    pub member: MemberId<'static>,
    pub primary: &'static str,
    pub file: &'static str,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Source { file: &'static str, line: usize },
    Classpath { entry: &'static str },
    Platform,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClasspathClass {
    pub binary_name: &'static str,
    pub entry: &'static str,
}

#[derive(Debug)]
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

#[derive(Debug)]
pub struct MethodMetadata {
    pub id: MemberId<'static>,
    pub origin: Origin,
    pub modifiers: u16,
    pub generic_signature: Option<&'static str>,
    pub annotations: &'static [AnnotationSite],
    pub parameters: &'static [ParameterMetadata],
    pub interceptors: &'static [&'static str],
}

#[derive(Debug)]
pub struct FieldMetadata {
    pub id: MemberId<'static>,
    pub origin: Origin,
    pub modifiers: u16,
    pub generic_signature: Option<&'static str>,
    pub annotations: &'static [AnnotationSite],
    pub injection: Injection,
}

#[derive(Debug)]
pub struct ParameterMetadata {
    pub name: Option<&'static str>,
    pub descriptor: &'static str,
    pub modifiers: u16,
    pub annotations: &'static [AnnotationSite],
    pub injection: Injection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Injection {
    None,
    Constructor,
    Autowired,
    Value,
}

#[derive(Debug)]
pub struct PackedResource {
    pub path: &'static str,
    pub origin: &'static str,
    pub bytes: &'static [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    pub id: &'a str,
    pub ty: &'a str,
}

impl<'a> Field<'a> {
    pub const fn new(id: &'a str, ty: &'a str) -> Self {
        Self { id, ty }
    }
}

#[derive(Debug)]
enum Payload {
    Object(BTreeMap<String, Value>),
    Class(String),
    String(Vec<u16>),
    Boxed(Value),
    Array {
        component: String,
        elements: Vec<Value>,
    },
}

#[derive(Debug)]
struct Slot {
    class: String,
    payload: Payload,
}

#[derive(Debug)]
struct ThrowableState {
    message: Value,
    cause: Option<Value>,
    suppressed: Vec<Value>,
}

impl Default for ThrowableState {
    fn default() -> Self {
        Self {
            message: Value::Null,
            cause: None,
            suppressed: Vec::new(),
        }
    }
}

/// A single isolated Java execution. References are heap-local and stable for
/// its lifetime. This implementation retains all slots, including cycles.
#[derive(Default, Debug)]
pub struct Heap {
    slots: Vec<Slot>,
    literals: BTreeMap<Vec<u16>, Value>,
    parents: BTreeMap<String, Vec<String>>,
    statics: BTreeMap<String, Value>,
    // Presence means initialization has started; success/in-progress are both
    // reentrant on this single execution thread. Failures are sticky.
    initialized: BTreeMap<String, bool>,
    stdout: Option<Value>,
    classes: BTreeMap<String, Value>,
    class_names: BTreeMap<String, (String, String)>,
    monitors: BTreeMap<usize, u32>,
    boxed: BTreeMap<(String, i64), Value>,
    throwables: BTreeMap<usize, ThrowableState>,
    native: BTreeMap<usize, Box<dyn Any + Send>>,
    native_virtual: BTreeMap<String, BTreeMap<String, VirtualAdapter>>,
    dispatch: Option<&'static dyn JavaDispatch>,
    app_dispatch: Option<&'static dyn HostDispatch>,
    app_metadata: Option<&'static AppMetadata>,
    abstract_handlers: BTreeMap<String, AbstractHandler>,
    abstract_slots: BTreeMap<&'static str, Vec<MemberId<'static>>>,
    interceptors: BTreeMap<String, (Interceptor, bool)>,
    view_format: Option<ViewFormat>,
    proxy_targets: BTreeMap<usize, Value>,
    application_launch: Option<(Value, ApplicationLaunch)>,
}

/// A pending, same-execution launch after translated Java main succeeds.
pub type ApplicationLaunch = fn(Box<dyn AppHost>, Value) -> Result<(), String>;

impl Heap {
    /// A startup adapter may schedule one launch using its heap-local context.
    pub fn schedule_launch(&mut self, context: Value, launch: ApplicationLaunch) -> JavaResult<()> {
        self.checked_index(context)?;
        if self.application_launch.is_some() {
            return Err(self.throw_with_message(
                "java.lang.IllegalStateException",
                "an application is already scheduled",
            ));
        }
        self.application_launch = Some((context, launch));
        Ok(())
    }

    #[doc(hidden)]
    pub fn take_launch(&mut self) -> Option<(Value, ApplicationLaunch)> {
        self.application_launch.take()
    }

    #[doc(hidden)]
    pub fn install_app_dispatch(
        &mut self,
        dispatch: &'static dyn HostDispatch,
        metadata: &'static AppMetadata,
    ) {
        self.app_dispatch = Some(dispatch);
        self.app_metadata = Some(metadata);
    }

    pub fn app_metadata(&self) -> Option<&'static AppMetadata> {
        self.app_metadata
    }

    pub fn app_construct(&mut self, class: &str, descriptor: &str, args: &[Value]) -> JavaResult {
        self.app_dispatch
            .ok_or_else(|| self.throw("java.lang.InstantiationError"))?
            .construct(self, class, descriptor, args)
    }

    pub fn app_invoke(
        &mut self,
        id: MemberId<'_>,
        receiver: Option<Value>,
        args: &[Value],
    ) -> JavaResult {
        self.app_dispatch
            .ok_or_else(|| self.throw("java.lang.NoSuchMethodError"))?
            .invoke(self, id, receiver, args)
    }

    pub fn app_read_field(&mut self, id: MemberId<'_>, receiver: Option<Value>) -> JavaResult {
        self.app_dispatch
            .ok_or_else(|| self.throw("java.lang.NoSuchFieldError"))?
            .field(self, id, receiver, None)
    }

    pub fn app_write_field(
        &mut self,
        id: MemberId<'_>,
        receiver: Option<Value>,
        value: Value,
    ) -> JavaResult<()> {
        self.app_dispatch
            .ok_or_else(|| self.throw("java.lang.NoSuchFieldError"))?
            .field(self, id, receiver, Some(value))
            .map(|_| ())
    }

    /// Install the runtime implementation of an interface on this heap.
    pub fn register_abstract_handler(&mut self, interface: &str, handler: AbstractHandler) {
        self.abstract_handlers.insert(interface.into(), handler);
    }

    #[doc(hidden)]
    pub fn register_abstract_slot(&mut self, slot: &'static str, id: MemberId<'static>) {
        self.abstract_slots.entry(slot).or_default().push(id);
    }

    /// Enter a runtime-only interface method. A mapped external interface can
    /// call this with its own checked, erased declaration ID.
    pub fn invoke_abstract(
        &mut self,
        id: MemberId<'static>,
        receiver: Value,
        args: &[Value],
    ) -> JavaResult {
        self.checked_index(receiver)?;
        if !self.is_instance(receiver, id.class) {
            return Err(self.throw("java.lang.IncompatibleClassChangeError"));
        }
        let handler = self
            .abstract_handlers
            .get(id.class)
            .copied()
            .ok_or_else(|| self.throw("java.lang.AbstractMethodError"))?;
        let annotations = self
            .app_metadata
            .and_then(|metadata| {
                metadata
                    .classes
                    .iter()
                    .find(|class| class.name == id.class)?
                    .methods
                    .iter()
                    .find(|method| method.id == id)
                    .map(|method| method.interceptors)
            })
            .unwrap_or_default();
        if annotations.is_empty() {
            return handler(self, id, self.proxy_target(receiver), args);
        }
        let arity = args.len();
        self.run_interceptors(
            id,
            receiver,
            args,
            annotations,
            &mut |heap, receiver, args| {
                heap.checked_index(receiver)?;
                if args.len() != arity || !heap.is_instance(receiver, id.class) {
                    return Err(heap.throw("java.lang.VerifyError"));
                }
                handler(heap, id, receiver, args)
            },
        )
    }

    /// Resolve an owner-less erased slot when ordinary virtual dispatch found
    /// no implementation. Unrelated interface declarations are ambiguous.
    #[doc(hidden)]
    pub fn invoke_abstract_slot(
        &mut self,
        receiver: Value,
        slot: &str,
        args: &[Value],
    ) -> Option<JavaResult> {
        let candidates = self.abstract_slots.get(slot)?;
        let applicable = || {
            candidates
                .iter()
                .copied()
                .filter(|id| self.is_instance(receiver, id.class))
        };
        let id = applicable()
            .find(|id| applicable().all(|other| self.is_assignable(id.class, other.class)));
        if let Some(id) = id {
            Some(self.invoke_abstract(id, receiver, args))
        } else if applicable().next().is_some() {
            Some(Err(self.throw("java.lang.AbstractMethodError")))
        } else {
            None
        }
    }

    pub fn set_view_format(&mut self, format: ViewFormat) {
        self.view_format = Some(format);
    }

    pub fn view_format(&self) -> Option<ViewFormat> {
        self.view_format
    }

    /// Attach advice for an annotation on this execution's heap.
    pub fn register_interceptor(&mut self, annotation: &str, interceptor: Interceptor) {
        self.interceptors
            .insert(annotation.into(), (interceptor, false));
    }

    /// Install advice that is entered only across a managed proxy boundary.
    pub fn register_proxy_interceptor(&mut self, annotation: &str, interceptor: Interceptor) {
        self.interceptors
            .insert(annotation.into(), (interceptor, true));
    }

    /// Return a separate subclass identity that dispatches to a managed target.
    pub fn proxy(&mut self, target: Value) -> JavaResult {
        self.checked_index(target)?;
        if self.proxy_target(target) != target {
            return Err(self.throw("java.lang.IllegalStateException"));
        }
        let Some(class) = self.class(target).map(str::to_owned) else {
            return Err(self.throw("java.lang.VerifyError"));
        };
        let proxy_class = format!("{class}$UltrafastAdviceProxy");
        self.set_parents(&proxy_class, &[&class]);
        let proxy = self.object(&proxy_class, &[]);
        let index = self.checked_index(proxy)?;
        self.proxy_targets.insert(index, target);
        Ok(proxy)
    }

    /// Calls in a translated method body use the original receiver, not its proxy.
    pub fn proxy_target(&self, value: Value) -> Value {
        match value {
            Value::Ref(Reference(index)) => {
                self.proxy_targets.get(&index).copied().unwrap_or(value)
            }
            _ => value,
        }
    }

    #[doc(hidden)]
    pub fn run_interceptors(
        &mut self,
        method: MemberId<'static>,
        receiver: Value,
        args: &[Value],
        annotations: &[&str],
        body: &mut Proceed<'_>,
    ) -> JavaResult {
        let Some(chain) = annotations
            .iter()
            .map(|name| self.interceptors.get(*name).copied())
            .collect::<Option<Vec<_>>>()
        else {
            return Err(self.throw("java.lang.IllegalStateException"));
        };
        let target = self.proxy_target(receiver);
        let chain = chain
            .into_iter()
            .filter_map(|(interceptor, proxy_only)| {
                (!proxy_only || receiver != target).then_some(interceptor)
            })
            .collect::<Vec<_>>();
        self.proceed_interceptors(method, target, args, &chain, body)
    }

    fn proceed_interceptors(
        &mut self,
        method: MemberId<'static>,
        receiver: Value,
        args: &[Value],
        chain: &[Interceptor],
        body: &mut Proceed<'_>,
    ) -> JavaResult {
        if let Some((&advice, tail)) = chain.split_first() {
            advice(self, method, receiver, args, &mut |heap, this, args| {
                heap.proceed_interceptors(method, this, args, tail, body)
            })
        } else {
            body(self, receiver, args)
        }
    }

    /// Install the generated program's vtable before executing Java code.
    pub fn with_dispatch(dispatch: &'static dyn JavaDispatch) -> Self {
        Self {
            dispatch: Some(dispatch),
            ..Self::default()
        }
    }

    /// Call an erased generated or native virtual/interface slot on this heap.
    pub fn invoke_virtual(&mut self, receiver: Value, slot: &str, args: &[Value]) -> JavaResult {
        self.checked_index(receiver)?;
        if let Some(dispatch) = self.dispatch {
            dispatch.invoke_virtual(self, receiver, slot, args)
        } else if let Some(adapter) = self.native_virtual(receiver, slot) {
            adapter(self, receiver, args)
        } else {
            Err(self.throw("java.lang.NoSuchMethodError"))
        }
    }
    /// Attach runtime crate state without replacing a Java object or its identity.
    pub fn set_native<T: Any + Send>(&mut self, receiver: Value, state: T) -> JavaResult<()> {
        let index = self.checked_index(receiver)?;
        self.native.insert(index, Box::new(state));
        Ok(())
    }

    /// Look up state created by a mapped constructor or factory.
    pub fn native_mut<T: Any>(&mut self, receiver: Value) -> JavaResult<&mut T> {
        let index = self.checked_index(receiver)?;
        if !self.native.get(&index).is_some_and(|state| state.is::<T>()) {
            return Err(self.throw("java.lang.VerifyError"));
        }
        // The preceding test checked both the slot and the concrete type.
        Ok(self
            .native
            .get_mut(&index)
            .and_then(|state| state.downcast_mut())
            .expect("checked native state"))
    }

    /// Register a virtual slot on a concrete runtime-created Java class.
    pub fn register_virtual(&mut self, class: &str, signature: &str, adapter: VirtualAdapter) {
        self.native_virtual
            .entry(class.into())
            .or_default()
            .insert(signature.into(), adapter);
    }

    pub fn native_virtual(&self, receiver: Value, signature: &str) -> Option<VirtualAdapter> {
        let class = self.class(receiver)?;
        let find = |ty| self.native_virtual.get(ty)?.get(signature).copied();
        if let Some(adapter) = find(class) {
            return Some(adapter);
        }
        // An app class can inherit a mapped superclass implementation. Search
        // superclass edges before interfaces, as recorded by heap setup.
        let mut seen = BTreeSet::from([class]);
        let mut pending = Vec::new();
        self.push_native_ancestors(class, &mut pending);
        while let Some(class) = pending.pop() {
            if seen.insert(class) {
                if let Some(adapter) = find(class) {
                    return Some(adapter);
                }
                self.push_native_ancestors(class, &mut pending);
            }
        }
        None
    }

    fn push_native_ancestors<'a>(&'a self, ty: &str, pending: &mut Vec<&'a str>) {
        pending.extend(builtin_parent(ty));
        if let Some(parents) = self.parents.get(ty) {
            pending.extend(parents.iter().rev().map(String::as_str));
        }
    }

    /// Register javac's runtime spelling of a declared type.
    pub fn set_class_names(&mut self, class: &str, binary: &str, simple: &str) {
        self.class_names
            .insert(class.into(), (binary.into(), simple.into()));
    }

    /// Return the canonical Class object for a type, without initializing it.
    pub fn class_object(&mut self, class: &str) -> Value {
        if let Some(&result) = self.classes.get(class) {
            return result;
        }
        let result = self.allocate("java.lang.Class".into(), Payload::Class(class.into()));
        self.classes.insert(class.into(), result);
        result
    }

    /// Read the represented type, not the runtime class `java.lang.Class`.
    pub fn represented_class(&self, value: Value) -> Option<&str> {
        match &self.slot(value)?.payload {
            Payload::Class(class) => Some(class),
            _ => None,
        }
    }

    pub fn object_class(&mut self, receiver: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        let class = self.slots[index].class.clone();
        Ok(self.class_object(&class))
    }

    pub fn class_is_assignable_from(&mut self, target: Value, actual: Value) -> JavaResult {
        self.checked_index(target)?;
        self.checked_index(actual)?;
        match (
            self.represented_class(actual),
            self.represented_class(target),
        ) {
            (Some(actual), Some(target)) => Ok(Value::Boolean(self.is_assignable(actual, target))),
            _ => Err(self.throw("java.lang.VerifyError")),
        }
    }

    pub fn class_name(&mut self, receiver: Value, simple: bool) -> JavaResult {
        self.checked_index(receiver)?;
        let Some(class) = self.represented_class(receiver) else {
            return Err(self.throw("java.lang.VerifyError"));
        };
        let units = self.java_class_name(class, simple).encode_utf16().collect();
        Ok(self.string(units))
    }

    /// Java binary/array descriptor spelling, or source simple name.
    pub fn java_class_name(&self, mut class: &str, simple: bool) -> String {
        let mut dimensions = 0;
        while let Some(component) = class.strip_suffix("[]") {
            class = component;
            dimensions += 1;
        }
        let registered = self.class_names.get(class);
        let binary = registered.map_or(class, |(binary, _)| binary);
        if simple {
            let name = registered.map_or_else(
                || class.rsplit('.').next().unwrap_or(class),
                |(_, simple)| simple,
            );
            return format!("{name}{}", "[]".repeat(dimensions));
        }
        if dimensions == 0 {
            return binary.into();
        }
        let prefix = "[".repeat(dimensions);
        let primitive = match class {
            "boolean" => 'Z',
            "byte" => 'B',
            "char" => 'C',
            "short" => 'S',
            "int" => 'I',
            "long" => 'J',
            "float" => 'F',
            "double" => 'D',
            _ => return format!("{prefix}L{binary};"),
        };
        format!("{prefix}{primitive}")
    }

    /// All accepted generated programs run on one Java thread. Java thread APIs
    /// are unlinked; this tracks reentrancy and releases on Java abrupt exits.
    pub fn monitor<T>(
        &mut self,
        receiver: Value,
        body: impl FnOnce(&mut Self) -> JavaResult<T>,
    ) -> JavaResult<T> {
        let index = self.checked_index(receiver)?;
        let depth = self
            .monitors
            .get(&index)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| self.throw("java.lang.StackOverflowError"))?;
        self.monitors.insert(index, depth);
        let result = body(self);
        if let Some(depth) = self.monitors.get_mut(&index) {
            *depth -= 1;
            if *depth == 0 {
                self.monitors.remove(&index);
            }
        }
        result
    }

    pub fn box_primitive(&mut self, value: Value) -> JavaResult {
        let (class, number, cached) = match value {
            Value::Boolean(b) => ("java.lang.Boolean", i64::from(b), true),
            Value::Byte(n) => ("java.lang.Byte", i64::from(n), true),
            Value::Short(n) => ("java.lang.Short", i64::from(n), (-128..=127).contains(&n)),
            Value::Char(n) => ("java.lang.Character", i64::from(n), n <= 127),
            Value::Int(n) => ("java.lang.Integer", i64::from(n), (-128..=127).contains(&n)),
            Value::Long(n) => ("java.lang.Long", n, (-128..=127).contains(&n)),
            _ => return Err(self.throw("java.lang.VerifyError")),
        };
        let key = (class.to_owned(), number);
        if cached && let Some(&existing) = self.boxed.get(&key) {
            return Ok(existing);
        }
        let new = self.allocate(class.into(), Payload::Boxed(value));
        if cached {
            self.boxed.insert(key, new);
        }
        Ok(new)
    }

    pub fn boxed_value(&self, value: Value) -> Option<Value> {
        match self.slot(value)?.payload {
            Payload::Boxed(v) => Some(v),
            _ => None,
        }
    }

    pub fn initialize_throwable(
        &mut self,
        receiver: Value,
        message: Value,
        cause: Option<Value>,
    ) -> JavaResult<()> {
        let index = self.checked_index(receiver)?;
        if !self.is_instance(receiver, "java.lang.Throwable")
            || (message != Value::Null && self.string_units(message).is_none())
            || cause
                .is_some_and(|v| v != Value::Null && !self.is_instance(v, "java.lang.Throwable"))
        {
            return Err(self.throw("java.lang.VerifyError"));
        }
        let state = self.throwables.entry(index).or_default();
        state.message = message;
        state.cause = cause;
        Ok(())
    }

    pub fn initialize_throwable_from_cause(
        &mut self,
        receiver: Value,
        cause: Value,
    ) -> JavaResult<()> {
        let message = if cause == Value::Null {
            Value::Null
        } else {
            self.invoke_virtual(cause, "toString()", &[])?
        };
        self.initialize_throwable(receiver, message, Some(cause))
    }

    pub fn throwable_message(&mut self, receiver: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        Ok(self
            .throwables
            .get(&index)
            .map_or(Value::Null, |state| state.message))
    }

    pub fn throwable_cause(&mut self, receiver: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        Ok(self
            .throwables
            .get(&index)
            .and_then(|state| state.cause)
            .unwrap_or(Value::Null))
    }

    pub fn throwable_to_string(&mut self, receiver: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        let class = self.java_class_name(&self.slots[index].class, false);
        let mut units: Vec<u16> = class.encode_utf16().collect();
        let message = if self.dispatch.is_some() {
            self.invoke_virtual(receiver, "getLocalizedMessage()", &[])?
        } else {
            self.throwable_message(receiver)?
        };
        if message != Value::Null {
            let Some(message) = self.string_units(message) else {
                return Err(self.throw("java.lang.VerifyError"));
            };
            units.extend([58, 32]);
            units.extend_from_slice(message);
        }
        Ok(self.string(units))
    }

    pub fn add_suppressed(&mut self, primary: Value, secondary: Value) -> JavaResult<()> {
        let i = self.checked_index(primary)?;
        if primary == secondary {
            return Err(self.throw_with_message(
                "java.lang.IllegalArgumentException",
                "Self-suppression not permitted",
            ));
        }
        if secondary == Value::Null {
            return Err(self.throw_with_message(
                "java.lang.NullPointerException",
                "Cannot suppress a null exception.",
            ));
        }
        self.throwables
            .entry(i)
            .or_default()
            .suppressed
            .push(secondary);
        Ok(())
    }

    pub fn get_suppressed(&mut self, primary: Value) -> JavaResult {
        let i = self.checked_index(primary)?;
        let values = self
            .throwables
            .get(&i)
            .map(|state| state.suppressed.clone())
            .unwrap_or_default();
        let result = self.array("java.lang.Throwable", values.len() as i32)?;
        for (i, v) in values.into_iter().enumerate() {
            self.array_put(result, i as i32, v)?;
        }
        Ok(result)
    }

    pub fn get_static(&mut self, key: &str) -> JavaResult {
        self.statics
            .get(key)
            .copied()
            .ok_or_else(|| self.throw("java.lang.NoSuchFieldError"))
    }

    pub fn set_static(&mut self, key: &str, value: Value) {
        self.statics.insert(key.into(), value);
    }

    pub fn stdout(&mut self) -> Value {
        if let Some(value) = self.stdout {
            return value;
        }
        let value = self.object("java.io.PrintStream", &[]);
        self.stdout = Some(value);
        value
    }

    pub fn initialize(
        &mut self,
        class: &str,
        init: impl FnOnce(&mut Self) -> JavaResult<()>,
    ) -> JavaResult<()> {
        if let Some(&failed) = self.initialized.get(class) {
            return if failed {
                Err(self.throw("java.lang.NoClassDefFoundError"))
            } else {
                Ok(())
            };
        }
        self.initialized.insert(class.into(), false);
        if let Err(error) = init(self) {
            self.initialized.insert(class.into(), true);
            return Err(if self.is_instance(error.0, "java.lang.Error") {
                error
            } else {
                self.throw("java.lang.ExceptionInInitializerError")
            });
        }
        Ok(())
    }

    fn allocate(&mut self, class: String, payload: Payload) -> Value {
        let id = Reference(self.slots.len());
        self.slots.push(Slot { class, payload });
        Value::Ref(id)
    }

    pub fn object(&mut self, class: &str, fields: &[Field<'_>]) -> Value {
        self.allocate(
            class.into(),
            Payload::Object(
                fields
                    .iter()
                    .map(|f| (f.id.into(), Value::default_for(f.ty)))
                    .collect(),
            ),
        )
    }

    pub fn string(&mut self, units: Vec<u16>) -> Value {
        self.allocate("java.lang.String".into(), Payload::String(units))
    }

    /// Install UTF-16 storage into the fresh `String` receiver of a mapped
    /// constructor. The heap identity is retained; an initialized String is
    /// immutable, including if it came from the literal pool.
    pub fn initialize_string(&mut self, receiver: Value, units: Vec<u16>) -> JavaResult<()> {
        let index = self.checked_index(receiver)?;
        let slot = &mut self.slots[index];
        if slot.class != "java.lang.String" || !matches!(slot.payload, Payload::Object(_)) {
            return Err(self.throw("java.lang.VerifyError"));
        }
        slot.payload = Payload::String(units);
        Ok(())
    }

    /// Initialize a mapped `String(char[])` constructor with a defensive copy.
    pub fn initialize_string_chars(&mut self, receiver: Value, chars: Value) -> JavaResult<()> {
        let index = self.checked_index(chars)?;
        let Payload::Array {
            component,
            elements,
        } = &self.slots[index].payload
        else {
            return Err(self.throw("java.lang.VerifyError"));
        };
        if component != "char" {
            return Err(self.throw("java.lang.VerifyError"));
        }
        let units: Option<Vec<u16>> = elements
            .iter()
            .map(|v| match *v {
                Value::Char(unit) => Some(unit),
                _ => None,
            })
            .collect();
        let units = units.ok_or_else(|| self.throw("java.lang.VerifyError"))?;
        self.initialize_string(receiver, units)
    }

    /// Initialize `String(byte[])` using the OpenJDK 18+ UTF-8 default and
    /// OpenJDK's malformed-input replacement boundaries.
    pub fn initialize_string_utf8(&mut self, receiver: Value, bytes: Value) -> JavaResult<()> {
        let index = self.checked_index(bytes)?;
        let Payload::Array {
            component,
            elements,
        } = &self.slots[index].payload
        else {
            return Err(self.throw("java.lang.VerifyError"));
        };
        if component != "byte" {
            return Err(self.throw("java.lang.VerifyError"));
        }
        let bytes: Option<Vec<u8>> = elements
            .iter()
            .map(|v| match *v {
                Value::Byte(byte) => Some(byte as u8),
                _ => None,
            })
            .collect();
        let bytes = bytes.ok_or_else(|| self.throw("java.lang.VerifyError"))?;
        self.initialize_string(receiver, decode_java_utf8(&bytes))
    }

    pub fn intern(&mut self, units: &[u16]) -> Value {
        if let Some(&value) = self.literals.get(units) {
            return value;
        }
        let value = self.string(units.to_vec());
        self.literals.insert(units.to_vec(), value);
        value
    }

    pub fn string_units(&self, value: Value) -> Option<&[u16]> {
        match &self.slot(value)?.payload {
            Payload::String(units) => Some(units),
            _ => None,
        }
    }

    pub fn array(&mut self, component: &str, length: i32) -> JavaResult {
        let length = usize::try_from(length)
            .map_err(|_| self.throw("java.lang.NegativeArraySizeException"))?;
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(length)
            .map_err(|_| self.throw("java.lang.OutOfMemoryError"))?;
        elements.resize(length, Value::default_for(component));
        Ok(self.allocate(
            format!("{component}[]"),
            Payload::Array {
                component: component.into(),
                elements,
            },
        ))
    }

    pub fn set_parents(&mut self, class: &str, parents: &[&str]) {
        self.parents
            .insert(class.into(), parents.iter().map(|s| (*s).into()).collect());
    }

    fn slot(&self, value: Value) -> Option<&Slot> {
        match value {
            Value::Ref(Reference(index)) => self.slots.get(index),
            _ => None,
        }
    }

    fn checked_index(&mut self, value: Value) -> JavaResult<usize> {
        match value {
            Value::Ref(Reference(index)) if index < self.slots.len() => Ok(index),
            Value::Null => Err(self.throw("java.lang.NullPointerException")),
            _ => Err(self.throw("java.lang.VerifyError")),
        }
    }

    pub fn class(&self, value: Value) -> Option<&str> {
        self.slot(value).map(|s| s.class.as_str())
    }

    pub fn identity_hash(&self, value: Value) -> i32 {
        match value {
            Value::Ref(Reference(i)) => (i as i32).wrapping_add(1),
            _ => 0,
        }
    }

    /// Return the declaring enum, including for a constant-specific subclass.
    pub fn enum_declaring_class<'a>(&'a self, mut class: &'a str) -> Option<&'a str> {
        let mut remaining = self.parents.len();
        while remaining > 0 {
            remaining -= 1;
            let direct = self.parents.get(class)?;
            if direct.iter().any(|p| p == "java.lang.Enum") {
                return Some(class);
            }
            class = direct.first()?;
        }
        None
    }

    pub fn is_instance(&self, value: Value, target: &str) -> bool {
        self.class(value)
            .is_some_and(|actual| self.is_assignable(actual, target))
    }

    pub fn is_assignable(&self, actual: &str, target: &str) -> bool {
        if actual == target {
            return true;
        }
        if is_primitive(actual) || is_primitive(target) {
            return false;
        }
        if target == "java.lang.Object" {
            return true;
        }
        if let Some(component) = actual.strip_suffix("[]") {
            return matches!(target, "java.lang.Cloneable" | "java.io.Serializable")
                || target
                    .strip_suffix("[]")
                    .is_some_and(|other| self.is_assignable(component, other));
        }
        let mut seen = BTreeSet::new();
        let mut pending = vec![actual];
        while let Some(class) = pending.pop() {
            if target == class {
                return true;
            }
            if seen.insert(class) {
                if let Some(parents) = self.parents.get(class) {
                    pending.extend(parents.iter().map(String::as_str));
                }
                pending.extend(builtin_parent(class));
                if matches!(
                    class,
                    "java.lang.String"
                        | "java.lang.Boolean"
                        | "java.lang.Character"
                        | "java.lang.Number"
                        | "java.lang.Throwable"
                ) {
                    pending.push("java.io.Serializable");
                }
                if matches!(
                    class,
                    "java.lang.String"
                        | "java.lang.Boolean"
                        | "java.lang.Character"
                        | "java.lang.Byte"
                        | "java.lang.Short"
                        | "java.lang.Integer"
                        | "java.lang.Long"
                ) {
                    pending.push("java.lang.Comparable");
                }
            }
        }
        false
    }

    pub fn throw(&mut self, class: &str) -> Thrown {
        let index = self.slots.len();
        let value = self.object(class, &[]);
        self.throwables.insert(index, ThrowableState::default());
        Thrown(value)
    }

    pub fn throw_with_message(&mut self, class: &str, message: &str) -> Thrown {
        let message = self.string(message.encode_utf16().collect());
        let index = self.slots.len();
        let value = self.object(class, &[]);
        self.throwables.insert(
            index,
            ThrowableState {
                message,
                ..ThrowableState::default()
            },
        );
        Thrown(value)
    }

    pub fn get(&mut self, receiver: Value, id: &str) -> JavaResult {
        let index = self.checked_index(receiver)?;
        if let Payload::Object(fields) = &self.slots[index].payload
            && let Some(&value) = fields.get(id)
        {
            return Ok(value);
        }
        Err(self.throw("java.lang.NoSuchFieldError"))
    }

    pub fn put(&mut self, receiver: Value, id: &str, value: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        if let Payload::Object(fields) = &mut self.slots[index].payload
            && let Some(slot) = fields.get_mut(id)
        {
            *slot = value;
            return Ok(value);
        }
        Err(self.throw("java.lang.NoSuchFieldError"))
    }

    pub fn array_length(&mut self, receiver: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        match &self.slots[index].payload {
            Payload::Array { elements, .. } => Ok(Value::Int(elements.len() as i32)),
            _ => Err(self.throw("java.lang.VerifyError")),
        }
    }

    pub fn array_get(&mut self, receiver: Value, offset: i32) -> JavaResult {
        let index = self.checked_index(receiver)?;
        if let Payload::Array { elements, .. } = &self.slots[index].payload {
            if let Some(&value) = elements.get(offset as usize) {
                return Ok(value);
            }
            let len = elements.len();
            return Err(self.array_bounds(offset, len));
        }
        Err(self.throw("java.lang.VerifyError"))
    }

    fn array_bounds(&mut self, offset: i32, len: usize) -> Thrown {
        self.throw_with_message(
            "java.lang.ArrayIndexOutOfBoundsException",
            &format!("Index {offset} out of bounds for length {len}"),
        )
    }

    pub fn array_put(&mut self, receiver: Value, offset: i32, value: Value) -> JavaResult {
        let index = self.checked_index(receiver)?;
        let Payload::Array {
            component,
            elements,
        } = &self.slots[index].payload
        else {
            return Err(self.throw("java.lang.VerifyError"));
        };
        if offset < 0 || offset as usize >= elements.len() {
            let len = elements.len();
            return Err(self.array_bounds(offset, len));
        }
        let valid = if is_primitive(component) {
            primitive_type(value) == Some(component.as_str())
        } else {
            value == Value::Null || self.is_instance(value, component)
        };
        if !valid {
            return Err(self.throw("java.lang.ArrayStoreException"));
        }
        if let Payload::Array { elements, .. } = &mut self.slots[index].payload {
            elements[offset as usize] = value;
        }
        Ok(value)
    }
}

fn decode_java_utf8(mut bytes: &[u8]) -> Vec<u16> {
    let mut units = Vec::with_capacity(bytes.len());
    while !bytes.is_empty() {
        match std::str::from_utf8(bytes) {
            Ok(tail) => {
                units.extend(tail.encode_utf16());
                break;
            }
            Err(error) => {
                let (valid, invalid) = bytes.split_at(error.valid_up_to());
                units.extend(
                    std::str::from_utf8(valid)
                        .expect("validated UTF-8 prefix")
                        .encode_utf16(),
                );
                units.push(0xfffd);
                // OpenJDK consumes an encoded surrogate as one malformed
                // prefix, rather than rejecting each byte individually.
                let width = match invalid {
                    [0xed, 0xa0..=0xbf, 0x80..=0xbf, ..] => 3,
                    [0xed, 0xa0..=0xbf, ..] => 2,
                    _ => error.error_len().unwrap_or(invalid.len()),
                };
                bytes = &invalid[width..];
            }
        }
    }
    units
}

pub fn is_primitive(ty: &str) -> bool {
    !matches!(Value::default_for(ty), Value::Null)
}

pub fn primitive_type(value: Value) -> Option<&'static str> {
    Some(match value {
        Value::Void => "void",
        Value::Boolean(_) => "boolean",
        Value::Byte(_) => "byte",
        Value::Short(_) => "short",
        Value::Char(_) => "char",
        Value::Int(_) => "int",
        Value::Long(_) => "long",
        Value::Float(_) => "float",
        Value::Double(_) => "double",
        Value::Null | Value::Ref(_) => return None,
    })
}

fn builtin_parent(class: &str) -> Option<&'static str> {
    Some(match class {
        "java.lang.Byte" | "java.lang.Short" | "java.lang.Integer" | "java.lang.Long" => {
            "java.lang.Number"
        }
        "java.lang.StringIndexOutOfBoundsException" => "java.lang.IndexOutOfBoundsException",
        "java.lang.Exception" | "java.lang.Error" => "java.lang.Throwable",
        "java.lang.RuntimeException" => "java.lang.Exception",
        "java.lang.IndexOutOfBoundsException"
        | "java.lang.NullPointerException"
        | "java.lang.ArithmeticException"
        | "java.lang.ArrayStoreException"
        | "java.lang.NegativeArraySizeException"
        | "java.lang.ClassCastException"
        | "java.lang.IllegalArgumentException"
        | "java.lang.IllegalStateException" => "java.lang.RuntimeException",
        "java.lang.ArrayIndexOutOfBoundsException" => "java.lang.IndexOutOfBoundsException",
        "java.lang.VerifyError"
        | "java.lang.ExceptionInInitializerError"
        | "java.lang.NoClassDefFoundError" => "java.lang.LinkageError",
        "java.lang.NoSuchFieldError" | "java.lang.NoSuchMethodError" => {
            "java.lang.IncompatibleClassChangeError"
        }
        "java.lang.IncompatibleClassChangeError" => "java.lang.LinkageError",
        "java.lang.LinkageError" | "java.lang.VirtualMachineError" | "java.lang.AssertionError" => {
            "java.lang.Error"
        }
        "java.lang.OutOfMemoryError" => "java.lang.VirtualMachineError",
        _ => return None,
    })
}
