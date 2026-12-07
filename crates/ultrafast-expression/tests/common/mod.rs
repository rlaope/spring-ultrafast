//! Test support ported from Spring's `AbstractExpressionTests` and `TestScenarioCreator`.
#![allow(dead_code)]

use std::any::Any;
use std::sync::{Arc, Mutex};

use ultrafast_expression::{
    EvaluationContext, ExpressionException, Function, Insert, JavaType, ParserConfiguration,
    SpelExpressionParser, SpelMessage, SpelObject, SpelResult, TypeKind, Value, convert::types,
};

type MethodFn = dyn Fn(&Bean, &str, &[Value]) -> Option<SpelResult<Value>> + Send + Sync;

/// A reflection-free stand-in for a Java test bean: named fields (some writable, some typed)
/// plus a method table.
pub struct Bean {
    type_name: String,
    fields: Mutex<Vec<(String, Value)>>,
    writable: Vec<String>,
    typed: Vec<(String, JavaType)>,
    methods: Option<Box<MethodFn>>,
    to_string: Option<String>,
}

impl Bean {
    pub fn new(type_name: &str) -> Self {
        Bean {
            type_name: type_name.to_string(),
            fields: Mutex::new(Vec::new()),
            writable: Vec::new(),
            typed: Vec::new(),
            methods: None,
            to_string: None,
        }
    }

    pub fn field(self, name: &str, v: impl Into<Value>) -> Self {
        self.fields
            .lock()
            .unwrap()
            .push((name.to_string(), v.into()));
        self
    }

    pub fn writable(mut self, name: &str, ty: Option<JavaType>) -> Self {
        self.writable.push(name.to_string());
        if let Some(t) = ty {
            self.typed.push((name.to_string(), t));
        }
        self
    }

    pub fn methods(
        mut self,
        f: impl Fn(&Bean, &str, &[Value]) -> Option<SpelResult<Value>> + Send + Sync + 'static,
    ) -> Self {
        self.methods = Some(Box::new(f));
        self
    }

    pub fn display(mut self, s: &str) -> Self {
        self.to_string = Some(s.to_string());
        self
    }

    pub fn get(&self, name: &str) -> Value {
        self.lookup(name).unwrap_or_default()
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        let f = self.fields.lock().unwrap();
        f.iter()
            .find(|(k, _)| k == name)
            .or_else(|| {
                f.iter()
                    .find(|(k, _)| decap(k) == decap(name) && k.len() > 1)
            })
            .map(|(_, v)| v.clone())
    }

    pub fn set(&self, name: &str, v: Value) {
        let mut f = self.fields.lock().unwrap();
        match f.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = v,
            None => f.push((name.to_string(), v)),
        }
    }

    pub fn into_value(self) -> Value {
        Value::Object(Arc::new(self))
    }
}

fn decap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

impl SpelObject for Bean {
    fn type_name(&self) -> &str {
        &self.type_name
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        self.lookup(name)
    }
    fn can_write_property(&self, name: &str) -> bool {
        self.writable
            .iter()
            .any(|w| w == name || decap(w) == decap(name))
    }
    fn write_property(&self, name: &str, value: Value) -> SpelResult<()> {
        let key = self
            .writable
            .iter()
            .find(|w| *w == name || decap(w) == decap(name))
            .cloned()
            .unwrap_or_else(|| name.to_string());
        self.set(&key, value);
        Ok(())
    }
    fn property_type(&self, name: &str) -> Option<JavaType> {
        self.typed
            .iter()
            .find(|(k, _)| k == name || decap(k) == decap(name))
            .map(|(_, t)| t.clone())
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<SpelResult<Value>> {
        self.methods.as_ref().and_then(|m| m(self, name, args))
    }
    fn to_java_string(&self) -> String {
        self.to_string
            .clone()
            .unwrap_or_else(|| format!("{}@bean", self.type_name))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub const INVENTOR: &str = "org.springframework.expression.spel.testresources.Inventor";
pub const PLACE_OF_BIRTH: &str = "org.springframework.expression.spel.testresources.PlaceOfBirth";

pub fn int_arg(v: &Value) -> i32 {
    match ultrafast_expression::convert::convert(v, &types::integer()) {
        Ok(Value::Int(i)) => i,
        _ => 0,
    }
}

pub fn place_of_birth(city: &str) -> Value {
    Bean::new(PLACE_OF_BIRTH)
        .field("city", city)
        .field("Country", Value::Null)
        .writable("city", Some(types::string()))
        .display(city)
        .methods(|_, name, args| match (name, args) {
            ("doubleIt", [i]) => Some(Ok(Value::Int(int_arg(i) * 2))),
            _ => None,
        })
        .into_value()
}

fn int_array(vals: &[i32]) -> Value {
    Value::array(
        JavaType::primitive("int"),
        vals.iter().map(|v| Value::Int(*v)).collect(),
    )
}

pub fn array_container() -> Value {
    let arr = |t: &str, first: Value, zero: Value| {
        Value::array(JavaType::primitive(t), vec![first, zero.clone(), zero])
    };
    Bean::new("org.springframework.expression.spel.testresources.ArrayContainer")
        .field("ints", arr("int", Value::Int(42), Value::Int(0)))
        .field("longs", arr("long", Value::Long(42), Value::Long(0)))
        .field(
            "doubles",
            arr("double", Value::Double(42.0), Value::Double(0.0)),
        )
        .field("bytes", arr("byte", Value::Byte(42), Value::Byte(0)))
        .field("chars", arr("char", Value::Char('*'), Value::Char('\0')))
        .field("shorts", arr("short", Value::Short(42), Value::Short(0)))
        .field(
            "booleans",
            arr("boolean", Value::Bool(true), Value::Bool(false)),
        )
        .field(
            "floats",
            arr("float", Value::Float(42.0), Value::Float(0.0)),
        )
        .into_value()
}

/// Spring: `TestScenarioCreator#setupRootContextObject` — Nikola Tesla.
pub fn tesla() -> Value {
    let inventions = [
        "Telephone repeater",
        "Rotating magnetic field principle",
        "Polyphase alternating-current system",
        "Induction motor",
        "Alternating-current power transmission",
        "Tesla coil transformer",
        "Wireless communication",
        "Radio",
        "Fluorescent lights",
    ];
    let pob = place_of_birth("Smiljan");
    let days = [
        ("monday", "montag"),
        ("tuesday", "dienstag"),
        ("wednesday", "mittwoch"),
        ("thursday", "donnerstag"),
        ("friday", "freitag"),
        ("saturday", "samstag"),
        ("sunday", "sonntag"),
    ];
    let numbers = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    Bean::new(INVENTOR)
        .field("name", "Nikola Tesla")
        .field("_name", "Nikola Tesla")
        .field("_name_", "Nikola Tesla")
        .field("publicName", Value::Null)
        .field("nationality", "Serbian")
        .field("placeOfBirth", pob.clone())
        .field(
            "inventions",
            Value::array(
                types::string(),
                inventions.iter().map(|s| Value::from(*s)).collect(),
            ),
        )
        .field("randomField", Value::Null)
        .field(
            "testMap",
            Value::Map(ultrafast_expression::Map::new(
                ultrafast_expression::MapKind::HashMap,
                days.iter()
                    .map(|(k, v)| (Value::from(*k), Value::from(*v)))
                    .collect(),
            )),
        )
        .field("wonNobelPrize", false)
        .field(
            "placesLived",
            Value::array(JavaType::class(PLACE_OF_BIRTH), vec![pob.clone()]),
        )
        .field("placesLivedList", Value::list(vec![pob]))
        .field("arrayContainer", array_container())
        .field("publicBoolean", false)
        .field("SomeProperty", false)
        .field("listOfInteger", Value::list(vec![]))
        .field(
            "booleanList",
            Value::list(vec![Value::Bool(false), Value::Bool(false)]),
        )
        .field("mapOfStringToBoolean", Value::map(vec![]))
        .field(
            "mapOfNumbersUpToTen",
            Value::map(
                numbers
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (Value::Int(i as i32 + 1), Value::from(*n)))
                    .collect(),
            ),
        )
        .field(
            "listOfNumbersUpToTen",
            Value::list((1..=10).map(Value::Int).collect()),
        )
        .field(
            "listOneFive",
            Value::list(vec![Value::Int(1), Value::Int(5)]),
        )
        .field(
            "stringArrayOfThreeItems",
            Value::array(types::string(), vec!["1".into(), "2".into(), "3".into()]),
        )
        .field("foo", Value::Null)
        .field("counter", 0)
        .writable("name", Some(types::string()))
        .writable("publicName", Some(types::string()))
        .writable("wonNobelPrize", Some(JavaType::primitive("boolean")))
        .writable("publicBoolean", Some(JavaType::primitive("boolean")))
        .writable("SomeProperty", Some(JavaType::primitive("boolean")))
        .writable("placeOfBirth", None)
        .writable("foo", Some(types::string()))
        .writable("randomField", Some(types::string()))
        .methods(|bean, name, args| match (name, args) {
            ("echo", [o]) => Some(Ok(Value::from(o.to_java_string()))),
            ("sayHelloTo", [p]) => Some(Ok(Value::from(format!("hello {}", p.to_java_string())))),
            ("getName", []) => Some(Ok(bean.get("name"))),
            ("getPlaceOfBirth", []) => Some(Ok(bean.get("placeOfBirth"))),
            ("joinThreeStrings", [a, b, c]) => Some(Ok(Value::from(format!(
                "{}{}{}",
                a.to_java_string(),
                b.to_java_string(),
                c.to_java_string()
            )))),
            _ => None,
        })
        .into_value()
}

fn java_format(template: &str, args: &[Value]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = template;
    while let Some(i) = rest.find("%s") {
        out.push_str(&rest[..i]);
        out.push_str(&it.next().map(Value::to_java_string).unwrap_or_default());
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Java `Arrays.toString(Object[])`.
pub fn arrays_to_string(v: &Value) -> String {
    match v {
        Value::Array(a) => {
            let parts: Vec<String> = a.items().iter().map(Value::to_java_string).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Null => "null".into(),
        other => other.to_java_string(),
    }
}

fn array_items(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.items(),
        _ => vec![],
    }
}

/// Spring: `TestScenarioCreator.getTestEvaluationContext()`.
pub fn test_context() -> EvaluationContext {
    let ctx = EvaluationContext::with_root(tesla());
    ctx.set_variable("answer", 42);
    let int = || JavaType::primitive("int");
    let string = types::string;
    let strings = || JavaType::array_of(&types::string());
    let objects = || JavaType::array_of(&types::object());
    ctx.register_function(
        "isEven",
        Function::method("isEven", vec![int()], |a| {
            Ok(Value::from(if int_arg(&a[0]) % 2 == 0 { "y" } else { "n" }))
        }),
    );
    ctx.register_function(
        "reverseInt",
        Function::method("reverseInt", vec![int(), int(), int()], |a| {
            Ok(int_array(&[int_arg(&a[2]), int_arg(&a[1]), int_arg(&a[0])]))
        }),
    );
    ctx.register_function(
        "reverseString",
        Function::method("reverseString", vec![string()], |a| {
            Ok(Value::from(
                a[0].to_java_string().chars().rev().collect::<String>(),
            ))
        }),
    );
    ctx.register_function(
        "varargsFunction",
        Function::method("varargsFunction", vec![strings()], |a| {
            Ok(Value::from(arrays_to_string(&a[0])))
        })
        .varargs(),
    );
    ctx.register_function(
        "varargsFunction2",
        Function::method("varargsFunction2", vec![int(), strings()], |a| {
            Ok(Value::from(format!(
                "{}-{}",
                int_arg(&a[0]),
                arrays_to_string(&a[1])
            )))
        })
        .varargs(),
    );
    ctx.register_function(
        "varargsObjectFunction",
        Function::method("varargsObjectFunction", vec![objects()], |a| {
            Ok(Value::from(arrays_to_string(&a[0])))
        })
        .varargs(),
    );
    ctx.register_function(
        "message",
        Function::method("formatted", vec![string(), objects()], |a| {
            Ok(Value::from(java_format(
                &a[0].to_java_string(),
                &array_items(&a[1]),
            )))
        })
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "messageStatic",
        Function::method("message", vec![string(), strings()], |a| {
            Ok(Value::from(java_format(
                &a[0].to_java_string(),
                &array_items(&a[1]),
            )))
        })
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "formatObjectVarargs",
        Function::method("formatObjectVarargs", vec![string(), objects()], |a| {
            Ok(Value::from(java_format(
                &a[0].to_java_string(),
                &array_items(&a[1]),
            )))
        })
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "formatPrimitiveVarargs",
        Function::method(
            "formatPrimitiveVarargs",
            vec![string(), JavaType::array_of(&int())],
            |a| {
                Ok(Value::from(java_format(
                    &a[0].to_java_string(),
                    &array_items(&a[1]),
                )))
            },
        )
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "varargsFunctionHandle",
        Function::method("varargsFunction", vec![strings()], |a| {
            Ok(Value::from(arrays_to_string(&a[0])))
        })
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "varargsObjectFunctionHandle",
        Function::method("varargsObjectFunction", vec![objects()], |a| {
            Ok(Value::from(arrays_to_string(&a[0])))
        })
        .varargs()
        .method_handle(),
    );
    ctx.register_function(
        "add",
        Function::method("add", vec![int(), int()], |a| {
            Ok(Value::Int(int_arg(&a[0]) + int_arg(&a[1])))
        })
        .method_handle(),
    );
    ctx
}

/// JVM `Class#getName` for array types (`[Ljava.lang.String;`).
fn jvm_name(t: &JavaType) -> String {
    match t.component() {
        Some(c) => {
            let inner = if c.is_array() {
                jvm_name(&c)
            } else if c.kind() == TypeKind::Primitive {
                match c.name() {
                    "int" => "I".into(),
                    "long" => "J".into(),
                    "boolean" => "Z".into(),
                    "byte" => "B".into(),
                    "char" => "C".into(),
                    "short" => "S".into(),
                    "float" => "F".into(),
                    _ => "D".into(),
                }
            } else {
                format!("L{};", c.name())
            };
            format!("[{inner}")
        }
        None => t.name().to_string(),
    }
}

/// Spring: `AbstractExpressionTests.stringValueOf`.
pub fn string_value_of(v: &Value, nested: bool) -> String {
    let Value::Array(a) = v else {
        return v.to_java_string();
    };
    let comp = a.component();
    let items = a.items();
    let mut sb = String::new();
    if comp.kind() == TypeKind::Primitive {
        sb.push_str(&format!("{}[{}]{{", comp.name(), items.len()));
        let parts: Vec<String> = items.iter().map(Value::to_java_string).collect();
        sb.push_str(&parts.join(","));
        sb.push('}');
    } else {
        if !nested {
            if comp.is_array() {
                sb.push_str(&jvm_name(comp));
            } else {
                sb.push_str(comp.name());
            }
        }
        sb.push_str(&format!("[{}]{{", items.len()));
        let parts: Vec<String> = items
            .iter()
            .map(|x| string_value_of(x, comp.is_array()))
            .collect();
        sb.push_str(&parts.join(","));
        sb.push('}');
    }
    sb
}

/// Spring: `AbstractExpressionTests` with its parser and `TestScenarioCreator` context.
pub struct T {
    pub parser: SpelExpressionParser,
    pub context: EvaluationContext,
}

pub fn t() -> T {
    T {
        parser: SpelExpressionParser::new(),
        context: test_context(),
    }
}

/// Expected value for [`T::evaluate`].
pub enum Exp {
    /// Compared against `stringValueOf(result)`.
    S(&'static str),
    /// Compared with `==`.
    V(Value),
    /// Result must be `null`.
    Null,
}

pub fn s(x: &'static str) -> Exp {
    Exp::S(x)
}

pub fn v(x: impl Into<Value>) -> Exp {
    Exp::V(x.into())
}

impl T {
    pub fn value(&self, expr: &str) -> Value {
        let e = self
            .parser
            .parse_expression(expr)
            .unwrap_or_else(|e| panic!("parse {expr}: {e}"));
        e.get_value_in(&self.context)
            .unwrap_or_else(|e| panic!("eval {expr}: {e}"))
    }

    /// Spring: `evaluate(expression, expectedValue, expectedResultType)`.
    pub fn evaluate(&self, expr: &str, expected: Exp, class: &str) {
        let value = self.value(expr);
        check(expr, &value, expected, class);
    }

    /// Spring: `evaluate(expression, expectedValue, expectedResultType, shouldBeWritable)`.
    pub fn evaluate_w(&self, expr: &str, expected: Exp, class: &str, writable: bool) {
        self.evaluate(expr, expected, class);
        let e = self.parser.parse_expression(expr).unwrap();
        assert_eq!(
            e.is_writable(&self.context).unwrap(),
            writable,
            "isWritable {expr}"
        );
    }

    /// Spring: `evaluateAndAskForReturnType`.
    pub fn evaluate_as(&self, expr: &str, expected: Value, target: JavaType) {
        let e = self.parser.parse_expression(expr).unwrap();
        let value = e
            .get_value_as(&self.context, &target)
            .unwrap_or_else(|e| panic!("eval {expr}: {e}"));
        assert_eq!(value.class_name(), expected.class_name(), "type of {expr}");
        assert_eq!(value, expected, "value of {expr}");
    }

    /// Spring: `evaluateAndCheckError(expression, message, position?, inserts...)`.
    pub fn evaluate_and_check_error(
        &self,
        expr: &str,
        msg: SpelMessage,
        pos: Option<i32>,
        inserts: &[Insert],
    ) {
        let err = self
            .parser
            .parse_expression(expr)
            .and_then(|e| e.get_value_in(&self.context))
            .expect_err(expr);
        check_error(expr, &err, msg, pos, inserts, false);
    }

    /// `evaluateAndCheckError` with a requested return type.
    pub fn evaluate_as_and_check_error(
        &self,
        expr: &str,
        target: JavaType,
        msg: SpelMessage,
        pos: Option<i32>,
        inserts: &[Insert],
    ) {
        let err = self
            .parser
            .parse_expression(expr)
            .and_then(|e| e.get_value_as(&self.context, &target))
            .expect_err(expr);
        check_error(expr, &err, msg, pos, inserts, false);
    }

    /// Spring: `parseAndCheckError`.
    pub fn parse_and_check_error(
        &self,
        expr: &str,
        msg: SpelMessage,
        pos: Option<i32>,
        inserts: &[Insert],
    ) {
        let err = self.parser.parse_expression(expr).expect_err(expr);
        check_error(expr, &err, msg, pos, inserts, true);
    }
}

pub fn check(expr: &str, value: &Value, expected: Exp, class: &str) {
    match expected {
        Exp::Null => assert!(value.is_null(), "{expr} should be null, was {value:?}"),
        Exp::S(sv) => {
            assert_eq!(string_value_of(value, false), sv, "value of {expr}");
            assert_eq!(value.class_name(), class, "type of {expr}");
        }
        Exp::V(ev) => {
            assert_eq!(value, &ev, "value of {expr}");
            assert_eq!(value.class_name(), class, "type of {expr}");
        }
    }
}

pub fn check_error(
    expr: &str,
    err: &ExpressionException,
    msg: SpelMessage,
    pos: Option<i32>,
    inserts: &[Insert],
    parse: bool,
) {
    assert_eq!(
        err.message_code(),
        Some(msg),
        "message code for {expr}: {err}"
    );
    if parse {
        assert!(
            err.is_parse_exception(),
            "{expr}: expected SpelParseException, got {err}"
        );
    } else {
        assert!(
            err.is_evaluation_exception(),
            "{expr}: expected SpelEvaluationException, got {err}"
        );
    }
    if let Some(p) = pos {
        assert_eq!(err.position(), p, "position for {expr}: {err}");
    }
    if !inserts.is_empty() {
        assert_eq!(
            &err.inserts()[..inserts.len()],
            inserts,
            "inserts for {expr}"
        );
    }
}

/// Spring: `AbstractExpressionTests#assertMaxOperations`.
pub fn assert_max_operations(expr: &str, root: Value, expected: usize) {
    let ctx = EvaluationContext::simple_read_only();
    let ok = SpelExpressionParser::with_config(
        ParserConfiguration::with_defaults().maximum_operations(expected + 1),
    );
    ok.parse_expression(expr)
        .unwrap()
        .get_value_in_with_root(&ctx, root.clone())
        .unwrap_or_else(|e| panic!("{expr} with {} ops: {e}", expected + 1));
    let limited = SpelExpressionParser::with_config(
        ParserConfiguration::with_defaults().maximum_operations(expected),
    );
    let err = limited
        .parse_expression(expr)
        .unwrap()
        .get_value_in_with_root(&ctx, root)
        .expect_err(expr);
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::MAX_OPERATIONS_EXCEEDED),
        "{expr}: {err}"
    );
    assert_eq!(err.inserts(), &[Insert::from(expected)]);
}

pub fn i(n: i64) -> Insert {
    Insert::Int(n)
}

pub fn st(x: &str) -> Insert {
    Insert::from(x)
}

pub fn bd(x: &str) -> Value {
    Value::big_decimal(x)
}

pub fn class(name: &str) -> JavaType {
    JavaType::class(name)
}
