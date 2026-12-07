//! Evaluation context, configuration and extension points.
//!
//! Spring: `EvaluationContext`, `StandardEvaluationContext`, `SimpleEvaluationContext`,
//! `SpelParserConfiguration`, `BeanResolver`, `TypeLocator`, `TypeConverter`,
//! `PropertyAccessor`, `TypeComparator`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use parking_lot::RwLock;

use crate::error::{ExpressionException, SpelMessage, SpelResult, eval_err};
use crate::value::{JavaType, Value};

/// Spring: `org.springframework.expression.spel.SpelParserConfiguration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParserConfiguration {
    /// Spring: `maximumExpressionLength` (default 10 000).
    pub maximum_expression_length: usize,
    /// Spring: `maximumOperations` (default 10 000).
    pub maximum_operations: usize,
    /// Spring: `maximumBigPowerBits` (default 1 000 000).
    pub maximum_big_power_bits: u64,
}

impl ParserConfiguration {
    /// Spring: `SpelParserConfiguration.DEFAULT_MAX_EXPRESSION_LENGTH`.
    pub const DEFAULT_MAX_EXPRESSION_LENGTH: usize = 10_000;
    /// Spring: `SpelParserConfiguration.DEFAULT_MAX_OPERATIONS`.
    pub const DEFAULT_MAX_OPERATIONS: usize = 10_000;
    /// Spring: `SpelParserConfiguration.DEFAULT_MAX_BIG_POWER_BITS`.
    pub const DEFAULT_MAX_BIG_POWER_BITS: u64 = 1_000_000;

    /// Spring: `SpelParserConfiguration.withDefaults()`.
    pub fn with_defaults() -> Self {
        ParserConfiguration {
            maximum_expression_length: Self::DEFAULT_MAX_EXPRESSION_LENGTH,
            maximum_operations: Self::DEFAULT_MAX_OPERATIONS,
            maximum_big_power_bits: Self::DEFAULT_MAX_BIG_POWER_BITS,
        }
    }

    /// Spring: `SpelParserConfiguration.builder()...maximumExpressionLength(n)`.
    pub fn maximum_expression_length(mut self, n: usize) -> Self {
        self.maximum_expression_length = n;
        self
    }

    /// Spring: `...maximumOperations(n)`.
    pub fn maximum_operations(mut self, n: usize) -> Self {
        self.maximum_operations = n;
        self
    }

    /// Spring: `...maximumBigPowerBits(n)`.
    pub fn maximum_big_power_bits(mut self, n: u64) -> Self {
        self.maximum_big_power_bits = n;
        self
    }
}

impl Default for ParserConfiguration {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// Spring: `org.springframework.expression.BeanResolver` — resolves `@name` / `&name`.
pub trait BeanResolver: Send + Sync {
    /// Spring: `resolve(EvaluationContext, String)`. Errors become
    /// `EXCEPTION_DURING_BEAN_RESOLUTION`.
    fn resolve(&self, ctx: &EvaluationContext, bean_name: &str) -> Result<Value, String>;
}

impl<F> BeanResolver for F
where
    F: Fn(&str) -> Result<Value, String> + Send + Sync,
{
    fn resolve(&self, _ctx: &EvaluationContext, bean_name: &str) -> Result<Value, String> {
        self(bean_name)
    }
}

/// Spring: `org.springframework.expression.PropertyAccessor`.
pub trait PropertyAccessor: Send + Sync {
    /// Spring: `canRead`.
    fn can_read(&self, ctx: &EvaluationContext, target: &Value, name: &str) -> bool;
    /// Spring: `read`.
    fn read(&self, ctx: &EvaluationContext, target: &Value, name: &str) -> SpelResult<Value>;
    /// Spring: `canWrite`.
    fn can_write(&self, _ctx: &EvaluationContext, _target: &Value, _name: &str) -> bool {
        false
    }
    /// Spring: `write`.
    fn write(
        &self,
        _ctx: &EvaluationContext,
        _target: &Value,
        name: &str,
        _v: Value,
    ) -> SpelResult<()> {
        Err(ExpressionException::new(format!("cannot write '{name}'")))
    }
}

/// Spring: `org.springframework.context.expression.MapAccessor` — `map.key` reads/writes.
#[derive(Debug, Default, Clone, Copy)]
pub struct MapAccessor;

impl PropertyAccessor for MapAccessor {
    fn can_read(&self, _ctx: &EvaluationContext, target: &Value, name: &str) -> bool {
        matches!(target, Value::Map(m) if m.contains_key(&Value::str(name)))
    }
    fn read(&self, _ctx: &EvaluationContext, target: &Value, name: &str) -> SpelResult<Value> {
        match target {
            Value::Map(m) => Ok(m.get(&Value::str(name)).unwrap_or_default()),
            _ => Ok(Value::Null),
        }
    }
    fn can_write(&self, _ctx: &EvaluationContext, target: &Value, _name: &str) -> bool {
        matches!(target, Value::Map(_))
    }
    fn write(
        &self,
        _ctx: &EvaluationContext,
        target: &Value,
        name: &str,
        v: Value,
    ) -> SpelResult<()> {
        if let Value::Map(m) = target {
            m.put(Value::str(name), v)?;
        }
        Ok(())
    }
}

/// Spring: `org.springframework.expression.TypeConverter`.
pub trait TypeConverter: Send + Sync {
    /// Spring: `convertValue(value, sourceType, targetType)`.
    fn convert_value(&self, value: &Value, target: &JavaType) -> SpelResult<Value>;
}

/// Spring: `StandardTypeConverter` over `DefaultConversionService`.
#[derive(Debug, Default, Clone, Copy)]
pub struct StandardTypeConverter;

impl TypeConverter for StandardTypeConverter {
    fn convert_value(&self, value: &Value, target: &JavaType) -> SpelResult<Value> {
        crate::convert::convert(value, target)
    }
}

/// Native body of a registered function.
pub type FunctionBody = Arc<dyn Fn(&[Value]) -> SpelResult<Value> + Send + Sync>;

/// A function callable as `#name(...)`.
///
/// Spring: a `java.lang.reflect.Method` or `MethodHandle` registered with
/// `registerFunction`. Instead of reflection the parameter types and the body are given.
#[derive(Clone)]
pub struct Function {
    pub(crate) name: String,
    pub(crate) params: Vec<JavaType>,
    pub(crate) varargs: bool,
    pub(crate) is_static: bool,
    pub(crate) method_handle: bool,
    pub(crate) body: FunctionBody,
}

impl Function {
    /// A static method with fixed parameters (Spring: `registerFunction(name, Method)`).
    pub fn method(
        name: &str,
        params: Vec<JavaType>,
        body: impl Fn(&[Value]) -> SpelResult<Value> + Send + Sync + 'static,
    ) -> Self {
        Function {
            name: name.to_string(),
            params,
            varargs: false,
            is_static: true,
            method_handle: false,
            body: Arc::new(body),
        }
    }

    /// Marks the last parameter (an array type) as varargs.
    pub fn varargs(mut self) -> Self {
        self.varargs = true;
        self
    }

    /// Marks the method as non-static (calling it fails with `FUNCTION_MUST_BE_STATIC`).
    pub fn non_static(mut self) -> Self {
        self.is_static = false;
        self
    }

    /// Marks the function as a `MethodHandle` (different arity checks/messages).
    pub fn method_handle(mut self) -> Self {
        self.method_handle = true;
        self
    }

    /// Declared name.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn kind_class_name(&self) -> &'static str {
        if self.method_handle {
            "java.lang.invoke.MethodHandle"
        } else {
            "java.lang.reflect.Method"
        }
    }
}

impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p: Vec<&str> = self.params.iter().map(JavaType::name).collect();
        write!(f, "{}({})", self.name, p.join(","))
    }
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Constructor table entry: returns `None` when no constructor matches the arguments.
pub type ConstructorFn = Arc<dyn Fn(&[Value]) -> Option<SpelResult<Value>> + Send + Sync>;
/// Static method table entry: `(method name, args)`, `None` when not found.
pub type StaticMethodFn = Arc<dyn Fn(&str, &[Value]) -> Option<SpelResult<Value>> + Send + Sync>;
/// Static field table entry.
pub type StaticFieldFn = Arc<dyn Fn(&str) -> Option<Value> + Send + Sync>;

/// One type known to the [`TypeRegistry`].
#[derive(Clone)]
pub struct TypeEntry {
    pub(crate) ty: JavaType,
    pub(crate) constructor: Option<ConstructorFn>,
    pub(crate) static_method: Option<StaticMethodFn>,
    pub(crate) static_field: Option<StaticFieldFn>,
}

impl TypeEntry {
    /// A type with no constructors or statics.
    pub fn new(ty: JavaType) -> Self {
        TypeEntry {
            ty,
            constructor: None,
            static_method: None,
            static_field: None,
        }
    }

    /// Adds `new Type(..)` support.
    pub fn constructor(
        mut self,
        f: impl Fn(&[Value]) -> Option<SpelResult<Value>> + Send + Sync + 'static,
    ) -> Self {
        self.constructor = Some(Arc::new(f));
        self
    }

    /// Adds `T(Type).method(..)` support.
    pub fn static_methods(
        mut self,
        f: impl Fn(&str, &[Value]) -> Option<SpelResult<Value>> + Send + Sync + 'static,
    ) -> Self {
        self.static_method = Some(Arc::new(f));
        self
    }

    /// Adds `T(Type).FIELD` support.
    pub fn static_fields(
        mut self,
        f: impl Fn(&str) -> Option<Value> + Send + Sync + 'static,
    ) -> Self {
        self.static_field = Some(Arc::new(f));
        self
    }
}

/// The registered type table behind `T(...)` and `new ...`.
///
/// Spring: `StandardTypeLocator` (with `registerImport`) — limited to registered types
/// because there is no class loading.
#[derive(Clone)]
pub struct TypeRegistry {
    types: HashMap<String, TypeEntry>,
    imports: Vec<String>,
}

impl TypeRegistry {
    /// The built-in `java.lang` / `java.util` / `java.math` subset, with `java.lang` imported.
    pub fn standard() -> Self {
        let mut r = TypeRegistry {
            types: HashMap::new(),
            imports: vec!["java.lang".to_string()],
        };
        crate::builtins::register_standard_types(&mut r);
        r
    }

    /// An empty registry (Spring: no `TypeLocator`, as in `SimpleEvaluationContext`).
    pub fn empty() -> Self {
        TypeRegistry {
            types: HashMap::new(),
            imports: Vec::new(),
        }
    }

    /// Registers (or replaces) a type.
    pub fn register(&mut self, entry: TypeEntry) {
        self.types.insert(entry.ty.name().to_string(), entry);
    }

    /// Spring: `StandardTypeLocator#registerImport`.
    pub fn register_import(&mut self, prefix: &str) {
        self.imports.push(prefix.to_string());
    }

    /// Spring: `StandardTypeLocator#getImportPrefixes`.
    pub fn import_prefixes(&self) -> &[String] {
        &self.imports
    }

    /// Spring: `TypeLocator#findType`.
    pub fn find_type(&self, name: &str) -> SpelResult<JavaType> {
        self.find_entry(name)
            .map(|e| e.ty.clone())
            .ok_or_else(|| eval_err(0, SpelMessage::TYPE_NOT_FOUND, vec![name.into()]))
    }

    pub(crate) fn find_entry(&self, name: &str) -> Option<&TypeEntry> {
        if let Some(e) = self.types.get(name) {
            return Some(e);
        }
        if !name.contains('.') || name.contains('$') {
            for prefix in &self.imports {
                if let Some(e) = self.types.get(&format!("{prefix}.{name}")) {
                    return Some(e);
                }
            }
        }
        None
    }

    pub(crate) fn entry_for(&self, ty: &JavaType) -> Option<&TypeEntry> {
        self.types.get(ty.name())
    }
}

impl Default for TypeRegistry {
    fn default() -> Self {
        Self::standard()
    }
}

/// Spring: `EvaluationContext` (`StandardEvaluationContext` / `SimpleEvaluationContext`).
///
/// Variables live behind a lock so expressions can assign them while evaluating.
pub struct EvaluationContext {
    root: RwLock<Value>,
    variables: RwLock<HashMap<String, Value>>,
    types: RwLock<Option<TypeRegistry>>,
    bean_resolver: RwLock<Option<Arc<dyn BeanResolver>>>,
    property_accessors: RwLock<Vec<Arc<dyn PropertyAccessor>>>,
    type_converter: RwLock<Arc<dyn TypeConverter>>,
    assignment_enabled: bool,
    variable_assignment: bool,
    method_invocation: bool,
}

/// Spring: `StandardEvaluationContext`.
pub type StandardEvaluationContext = EvaluationContext;

impl EvaluationContext {
    /// Spring: `new StandardEvaluationContext()`.
    pub fn standard() -> Self {
        EvaluationContext {
            root: RwLock::new(Value::Null),
            variables: RwLock::new(HashMap::new()),
            types: RwLock::new(Some(TypeRegistry::standard())),
            bean_resolver: RwLock::new(None),
            property_accessors: RwLock::new(Vec::new()),
            type_converter: RwLock::new(Arc::new(StandardTypeConverter)),
            assignment_enabled: true,
            variable_assignment: true,
            method_invocation: true,
        }
    }

    /// Spring: `new StandardEvaluationContext(rootObject)`.
    pub fn with_root(root: impl Into<Value>) -> Self {
        let c = Self::standard();
        c.set_root_object(root);
        c
    }

    /// Spring: `SimpleEvaluationContext.forReadOnlyDataBinding().build()` — no `T(..)`,
    /// constructors, bean references or assignment.
    pub fn simple_read_only() -> Self {
        EvaluationContext {
            types: RwLock::new(None),
            assignment_enabled: false,
            variable_assignment: false,
            ..Self::standard()
        }
    }

    /// Spring: `SimpleEvaluationContext.forReadWriteDataBinding().build()` — property writes
    /// allowed, variable assignment not.
    pub fn simple_read_write() -> Self {
        EvaluationContext {
            types: RwLock::new(None),
            assignment_enabled: true,
            variable_assignment: false,
            ..Self::standard()
        }
    }

    /// Disables method invocation (Spring: `SimpleEvaluationContext` without
    /// `withInstanceMethods()`).
    pub fn without_method_invocation(mut self) -> Self {
        self.method_invocation = false;
        self
    }

    /// Spring: `getRootObject`.
    pub fn root_object(&self) -> Value {
        self.root.read().clone()
    }

    /// Spring: `setRootObject`.
    pub fn set_root_object(&self, root: impl Into<Value>) {
        *self.root.write() = root.into();
    }

    /// Spring: `setVariable` (`None`/`Null` removes it).
    pub fn set_variable(&self, name: &str, value: impl Into<Value>) {
        let value = value.into();
        let mut vars = self.variables.write();
        if value.is_null() {
            vars.remove(name);
        } else {
            vars.insert(name.to_string(), value);
        }
    }

    /// Spring: `lookupVariable`.
    pub fn lookup_variable(&self, name: &str) -> Option<Value> {
        self.variables.read().get(name).cloned()
    }

    /// Spring: `registerFunction`.
    pub fn register_function(&self, name: &str, function: Function) {
        self.set_variable(name, Value::Function(Arc::new(function)));
    }

    /// Spring: `assignVariable` — fails with `VARIABLE_ASSIGNMENT_NOT_SUPPORTED` in simple contexts.
    pub fn assign_variable(&self, name: &str, value: Value) -> SpelResult<Value> {
        if !self.variable_assignment {
            return Err(eval_err(
                0,
                SpelMessage::VARIABLE_ASSIGNMENT_NOT_SUPPORTED,
                vec![format!("#{name}").into()],
            ));
        }
        self.set_variable(name, value.clone());
        Ok(value)
    }

    /// Spring: `isAssignmentEnabled`.
    pub fn is_assignment_enabled(&self) -> bool {
        self.assignment_enabled
    }

    /// Spring: `setBeanResolver`.
    pub fn set_bean_resolver(&self, resolver: Arc<dyn BeanResolver>) {
        *self.bean_resolver.write() = Some(resolver);
    }

    /// Spring: `getBeanResolver`.
    pub fn bean_resolver(&self) -> Option<Arc<dyn BeanResolver>> {
        self.bean_resolver.read().clone()
    }

    /// Spring: `addPropertyAccessor` (tried before the built-in accessors).
    pub fn add_property_accessor(&self, accessor: Arc<dyn PropertyAccessor>) {
        self.property_accessors.write().push(accessor);
    }

    pub(crate) fn property_accessors(&self) -> Vec<Arc<dyn PropertyAccessor>> {
        self.property_accessors.read().clone()
    }

    /// Spring: `setTypeConverter`.
    pub fn set_type_converter(&self, converter: Arc<dyn TypeConverter>) {
        *self.type_converter.write() = converter;
    }

    /// Spring: `getTypeConverter().convertValue(..)`.
    pub fn convert_value(&self, value: &Value, target: &JavaType) -> SpelResult<Value> {
        let conv = self.type_converter.read().clone();
        conv.convert_value(value, target)
    }

    /// Mutable access to the type table (Spring: `getTypeLocator()` + `registerImport`).
    ///
    /// # Panics
    /// Never; contexts without a type table get an empty one created on first use.
    pub fn with_types<R>(&self, f: impl FnOnce(&mut TypeRegistry) -> R) -> R {
        let mut guard = self.types.write();
        let reg = guard.get_or_insert_with(TypeRegistry::empty);
        f(reg)
    }

    /// Registers a type (constructors / statics) usable from `T(..)` and `new ..`.
    pub fn register_type(&self, entry: TypeEntry) {
        self.with_types(|r| r.register(entry));
    }

    /// Spring: `getTypeLocator().findType(name)`.
    pub fn find_type(&self, name: &str) -> SpelResult<JavaType> {
        match &*self.types.read() {
            Some(r) => r.find_type(name),
            None => Err(eval_err(0, SpelMessage::TYPE_NOT_FOUND, vec![name.into()])),
        }
    }

    pub(crate) fn type_entry(&self, ty: &JavaType) -> Option<TypeEntry> {
        self.types.read().as_ref()?.entry_for(ty).cloned()
    }

    pub(crate) fn find_type_entry(&self, name: &str) -> Option<TypeEntry> {
        self.types.read().as_ref()?.find_entry(name).cloned()
    }

    pub(crate) fn has_type_locator(&self) -> bool {
        self.types.read().is_some()
    }

    pub(crate) fn method_invocation_enabled(&self) -> bool {
        self.method_invocation
    }
}

impl Default for EvaluationContext {
    fn default() -> Self {
        Self::standard()
    }
}
