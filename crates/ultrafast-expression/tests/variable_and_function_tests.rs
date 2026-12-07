//! Ported from `org.springframework.expression.spel.VariableAndFunctionTests`.
#![allow(non_snake_case)]

mod common;

use std::any::Any;
use std::sync::Arc;

use common::{arrays_to_string, i, s, st, t, test_context, v};
use ultrafast_expression::{
    Function, Insert, JavaType, SpelExpressionParser, SpelMessage, SpelObject, SpelResult,
    TypeConverter, Value, convert::types,
};

const STRING: &str = "java.lang.String";

#[test]
fn variable_and_function_tests__variable_access() {
    let t = t();
    t.evaluate_w("#answer", s("42"), "java.lang.Integer", true);
    t.evaluate_w("#answer / 2", v(21), "java.lang.Integer", false);
}

#[test]
fn variable_and_function_tests__variable_access_with_well_known_variables() {
    let t = t();
    t.evaluate("#this.getName()", s("Nikola Tesla"), STRING);
    t.evaluate("#root.getName()", s("Nikola Tesla"), STRING);
}

#[test]
fn variable_and_function_tests__function_invocation_with_incorrect_number_of_arguments() {
    let t = t();
    let m = SpelMessage::INCORRECT_NUMBER_OF_ARGUMENTS_TO_FUNCTION;
    t.evaluate_and_check_error("#reverseInt()", m, Some(0), &[st("reverseInt"), i(0), i(3)]);
    t.evaluate_and_check_error(
        "#reverseInt(1,2)",
        m,
        Some(0),
        &[st("reverseInt"), i(2), i(3)],
    );
    t.evaluate_and_check_error(
        "#reverseInt(1,2,3,4)",
        m,
        Some(0),
        &[st("reverseInt"), i(4), i(3)],
    );
    t.evaluate_and_check_error(
        "#message()",
        m,
        Some(0),
        &[st("message"), i(0), st("1 or more")],
    );
    t.evaluate_and_check_error("#add()", m, Some(0), &[st("add"), i(0), i(2)]);
    t.evaluate_and_check_error("#add(1)", m, Some(0), &[st("add"), i(1), i(2)]);
    t.evaluate_and_check_error("#add(1, 2, 3)", m, Some(0), &[st("add"), i(3), i(2)]);
}

#[test]
fn variable_and_function_tests__function_invocation_with_primitive_arguments() {
    let t = t();
    t.evaluate("#reverseInt(1,2,3)", s("int[3]{3,2,1}"), "int[]");
    t.evaluate("#reverseInt('1',2,3)", s("int[3]{3,2,1}"), "int[]");
}

#[test]
fn variable_and_function_tests__function_invocation_with_string_argument() {
    let t = t();
    t.evaluate("#reverseString('hello')", s("olleh"), STRING);
    t.evaluate("#reverseString(37)", s("73"), STRING);
}

fn strs(t: &common::T, cases: &[(&str, &'static str)]) {
    for (e, x) in cases {
        t.evaluate(e, s(x), STRING);
    }
}

#[test]
fn variable_and_function_tests__function_with_varargs() {
    let t = t();
    strs(
        &t,
        &[
            ("#varargsFunction()", "[]"),
            ("#varargsFunction(new String[0])", "[]"),
            ("#varargsFunction('a')", "[a]"),
            ("#varargsFunction('a','b','c')", "[a, b, c]"),
            ("#varargsFunction(new String[]{'a','b','c'})", "[a, b, c]"),
            ("#varargsFunction(25)", "[25]"),
            ("#varargsFunction('b',25)", "[b, 25]"),
            ("#varargsFunction(new int[]{1, 2, 3})", "[1, 2, 3]"),
            ("#varargsFunction('a,b')", "[a,b]"),
            ("#varargsFunction('a', 'x,y', 'd')", "[a, x,y, d]"),
            ("#varargsFunction(null)", "[null]"),
            ("#varargsFunction('a',null,'b')", "[a, null, b]"),
            ("#varargsFunction2(9)", "9-[]"),
            ("#varargsFunction2(9, new String[0])", "9-[]"),
            ("#varargsFunction2(9,'a')", "9-[a]"),
            ("#varargsFunction2(9,'a','b','c')", "9-[a, b, c]"),
            ("#varargsFunction2(9,25)", "9-[25]"),
            ("#varargsFunction2(9,'b',25)", "9-[b, 25]"),
            ("#varargsFunction2(9, 'a,b')", "9-[a,b]"),
            ("#varargsFunction2(9, 'a', 'x,y', 'd')", "9-[a, x,y, d]"),
            ("#varargsFunction2(9,null)", "9-[null]"),
            ("#varargsFunction2(9,'a',null,'b')", "9-[a, null, b]"),
            ("#varargsObjectFunction()", "[]"),
            ("#varargsObjectFunction(new String[0])", "[]"),
            ("#varargsObjectFunction('a')", "[a]"),
            ("#varargsObjectFunction('a','b','c')", "[a, b, c]"),
            (
                "#varargsObjectFunction(new String[]{'a','b','c'})",
                "[a, b, c]",
            ),
            ("#varargsObjectFunction(25)", "[25]"),
            ("#varargsObjectFunction('b',25)", "[b, 25]"),
            ("#varargsObjectFunction('a,b')", "[a,b]"),
            ("#varargsObjectFunction('a', 'x,y', 'd')", "[a, x,y, d]"),
            ("#varargsObjectFunction(null)", "[null]"),
            ("#varargsObjectFunction('a',null,'b')", "[a, null, b]"),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_with_varargs_via_method_handle() {
    let t = t();
    strs(
        &t,
        &[("#message('x')", "x"), ("#formatObjectVarargs('x')", "x")],
    );
    strs(
        &t,
        &[("#message(9)", "9"), ("#formatObjectVarargs(9)", "9")],
    );
    t.evaluate("#add(3, 4)", v(7), "java.lang.Integer");
    strs(
        &t,
        &[
            ("#message('x -> %s %s %s', 'a', 'b', 'c')", "x -> a b c"),
            ("#formatObjectVarargs('x -> %s', '')", "x -> "),
            ("#formatObjectVarargs('x -> %s', ' ')", "x ->  "),
            ("#formatObjectVarargs('x -> %s', 'a')", "x -> a"),
            (
                "#formatObjectVarargs('x -> %s %s %s', 'a', 'b', 'c')",
                "x -> a b c",
            ),
            (
                "#message('x -> %s %s %s', new Object[]{'a', 'b', 'c'})",
                "x -> a b c",
            ),
            (
                "#message('x -> %s %s %s', new String[]{'a', 'b', 'c'})",
                "x -> a b c",
            ),
            (
                "#message('x -> %s %s %s', new Integer[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            ("#formatObjectVarargs('x -> %s %s', 2, 3)", "x -> 2 3"),
            (
                "#formatObjectVarargs('x -> %s %s', 'a', 3.0F)",
                "x -> a 3.0",
            ),
            ("#formatObjectVarargs('x -> %s', new Object[]{''})", "x -> "),
            ("#formatObjectVarargs('x -> %s', new String[]{''})", "x -> "),
            (
                "#formatObjectVarargs('x -> %s', new Object[]{' '})",
                "x ->  ",
            ),
            (
                "#formatObjectVarargs('x -> %s', new String[]{' '})",
                "x ->  ",
            ),
            (
                "#formatObjectVarargs('x -> %s', new Object[]{'a'})",
                "x -> a",
            ),
            (
                "#formatObjectVarargs('x -> %s', new String[]{'a'})",
                "x -> a",
            ),
            (
                "#formatObjectVarargs('x -> %s %s %s', new Object[]{'a', 'b', 'c'})",
                "x -> a b c",
            ),
            (
                "#formatObjectVarargs('x -> %s %s %s', new String[]{'a', 'b', 'c'})",
                "x -> a b c",
            ),
        ],
    );
    t.evaluate("#add('2', 5.0)", v(7), "java.lang.Integer");
    strs(
        &t,
        &[
            ("#messageStatic('x -> %s %s %s', 1, 2, 3)", "x -> 1 2 3"),
            (
                "#messageStatic('x -> %s %s %s', new Integer[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#messageStatic('x -> %s %s %s', new int[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#messageStatic('x -> %s %s %s', new short[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#formatObjectVarargs('x -> %s %s %s', new Integer[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#formatObjectVarargs('foo -> %s %s', ',', 'baz')",
                "foo -> , baz",
            ),
            (
                "#formatObjectVarargs('foo -> %s %s', 'bar', ',baz')",
                "foo -> bar ,baz",
            ),
            (
                "#formatObjectVarargs('foo -> %s %s', 'bar,', 'baz')",
                "foo -> bar, baz",
            ),
            ("#formatObjectVarargs('foo -> %s', ',')", "foo -> ,"),
            ("#formatObjectVarargs('foo -> %s', ',bar')", "foo -> ,bar"),
            ("#formatObjectVarargs('foo -> %s', 'bar,')", "foo -> bar,"),
            (
                "#formatObjectVarargs('foo -> %s', 'bar,baz')",
                "foo -> bar,baz",
            ),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_with_primitive_varargs_via_method_handle() {
    strs(
        &t(),
        &[
            ("#formatPrimitiveVarargs(9)", "9"),
            ("#formatPrimitiveVarargs('7')", "7"),
            ("#formatPrimitiveVarargs('x -> %s', 9)", "x -> 9"),
            (
                "#formatPrimitiveVarargs('x -> %s %s %s', 1, 2, 3)",
                "x -> 1 2 3",
            ),
            ("#formatPrimitiveVarargs('x -> %s', new int[]{1})", "x -> 1"),
            (
                "#formatPrimitiveVarargs('x -> %s %s %s', new int[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#formatPrimitiveVarargs('x -> %s %s', '2', '3')",
                "x -> 2 3",
            ),
            (
                "#formatPrimitiveVarargs('x -> %s %s', '2', 3.0F)",
                "x -> 2 3",
            ),
            (
                "#formatPrimitiveVarargs('x -> %s %s %s', new Integer[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#formatPrimitiveVarargs('x -> %s %s %s', new String[]{'1', '2', '3'})",
                "x -> 1 2 3",
            ),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_from_method_with_varargs_and_primitive_array_to_object_array_conversion()
 {
    strs(
        &t(),
        &[
            ("#varargsObjectFunction(new short[]{1, 2, 3})", "[1, 2, 3]"),
            ("#varargsObjectFunction(new int[]{1, 2, 3})", "[1, 2, 3]"),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_from_method_handle_with_varargs_and_primitive_array_to_object_array_conversion()
 {
    strs(
        &t(),
        &[
            (
                "#message('x -> %s %s %s', new short[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#message('x -> %s %s %s', new int[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
            (
                "#formatObjectVarargs('x -> %s %s %s', new int[]{1, 2, 3})",
                "x -> 1 2 3",
            ),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_from_method_with_list_converted_to_varargs_array() {
    let t = t();
    t.context.with_types(|r| r.register_import("java.util"));
    strs(
        &t,
        &[
            ("#varargsFunction(T(List).of('a', 'b', 'c'))", "[a, b, c]"),
            ("#varargsFunction({'a', 'b', 'c'})", "[a, b, c]"),
            (
                "#varargsObjectFunction(T(List).of('a', 'b', 'c'))",
                "[a, b, c]",
            ),
            ("#varargsObjectFunction({'a', 'b', 'c'})", "[a, b, c]"),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_from_method_handle_with_list_converted_to_varargs_array() {
    let t = t();
    t.context.with_types(|r| r.register_import("java.util"));
    strs(
        &t,
        &[
            (
                "#message('x -> %s %s %s', T(List).of('a', 'b', 'c'))",
                "x -> a b c",
            ),
            ("#message('x -> %s %s %s', {'a', 'b', 'c'})", "x -> a b c"),
            (
                "#formatObjectVarargs('x -> %s %s %s', T(List).of('a', 'b', 'c'))",
                "x -> a b c",
            ),
            (
                "#formatObjectVarargs('x -> %s %s %s', {'a', 'b', 'c'})",
                "x -> a b c",
            ),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_via_method_handle_for_static_method_that_accepts_only_varargs()
 {
    strs(
        &t(),
        &[
            ("#varargsFunctionHandle()", "[]"),
            ("#varargsFunctionHandle(new String[0])", "[]"),
            ("#varargsFunctionHandle('a')", "[a]"),
            ("#varargsFunctionHandle('a','b','c')", "[a, b, c]"),
            (
                "#varargsFunctionHandle(new String[]{'a','b','c'})",
                "[a, b, c]",
            ),
            ("#varargsFunctionHandle(25)", "[25]"),
            ("#varargsFunctionHandle('b',25)", "[b, 25]"),
            ("#varargsFunctionHandle(new int[]{1, 2, 3})", "[1, 2, 3]"),
            ("#varargsFunctionHandle('a,b')", "[a,b]"),
            ("#varargsFunctionHandle('a', 'x,y', 'd')", "[a, x,y, d]"),
            ("#varargsFunctionHandle(null)", "[null]"),
            ("#varargsFunctionHandle('a',null,'b')", "[a, null, b]"),
        ],
    );
}

#[test]
fn variable_and_function_tests__function_method_must_be_static() {
    let t = t();
    t.context.register_function(
        "nonStatic",
        Function::method("nonStatic", vec![], |_| Ok(Value::Null)).non_static(),
    );
    let err = SpelExpressionParser::new()
        .parse_raw("#nonStatic()")
        .unwrap()
        .get_value_in(&t.context)
        .unwrap_err();
    assert_eq!(
        err.message_code(),
        Some(SpelMessage::FUNCTION_MUST_BE_STATIC)
    );
}

// ------------------------------------------------------------------ VarargsAndPojoToArrayConversionTests

const ARRAY_HOLDER: &str = "org.springframework.expression.spel.VariableAndFunctionTests$VarargsAndPojoToArrayConversionTests$ArrayHolder";

/// Spring's `record ArrayHolder(String... array)`.
struct ArrayHolder(Vec<&'static str>);

impl SpelObject for ArrayHolder {
    fn type_name(&self) -> &str {
        ARRAY_HOLDER
    }
    fn to_java_string(&self) -> String {
        format!("ArrayHolder[array={:p}]", self)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Spring's `ArrayHolderConverter` registered in a `DefaultConversionService`.
struct ArrayHolderConverter;

impl TypeConverter for ArrayHolderConverter {
    fn convert_value(&self, value: &Value, target: &JavaType) -> SpelResult<Value> {
        if let (Value::Object(o), true) = (value, target.is_array())
            && let Some(h) = o.as_any().downcast_ref::<ArrayHolder>()
        {
            let items = h.0.iter().map(|s| Value::from(*s)).collect();
            return Ok(Value::array(types::string(), items));
        }
        ultrafast_expression::convert::convert(value, target)
    }
}

fn pojo_ctx() -> (ultrafast_expression::EvaluationContext, Value) {
    let ctx = test_context();
    ctx.set_type_converter(Arc::new(ArrayHolderConverter));
    let holder = Value::Object(Arc::new(ArrayHolder(vec!["a", "b", "c"])));
    ctx.set_variable("arrayHolder", holder.clone());
    (ctx, holder)
}

fn eval_in(ctx: &ultrafast_expression::EvaluationContext, e: &str) -> Value {
    SpelExpressionParser::new()
        .parse_expression(e)
        .unwrap()
        .get_value_in(ctx)
        .unwrap_or_else(|err| panic!("{e}: {err}"))
}

#[test]
fn variable_and_function_tests__varargs_and_pojo_to_array_conversion_tests__function_with_varargs_and_pojo_to_array_conversion()
 {
    let (ctx, holder) = pojo_ctx();
    assert_eq!(
        eval_in(&ctx, "#varargsFunction(#arrayHolder)"),
        Value::from("[a, b, c]")
    );
    assert_eq!(
        eval_in(&ctx, "#varargsObjectFunction(#arrayHolder)"),
        Value::from(format!("[{}]", holder.to_java_string()))
    );
}

#[test]
fn variable_and_function_tests__varargs_and_pojo_to_array_conversion_tests__function_with_varargs_and_pojo_to_array_conversion_via_method_handle()
 {
    let (ctx, holder) = pojo_ctx();
    assert_eq!(
        eval_in(&ctx, "#varargsFunctionHandle(#arrayHolder)"),
        Value::from("[a, b, c]")
    );
    assert_eq!(
        eval_in(&ctx, "#varargsObjectFunctionHandle(#arrayHolder)"),
        Value::from(format!("[{}]", holder.to_java_string()))
    );
}

#[allow(dead_code)]
fn _unused() -> (Insert, String) {
    (st(""), arrays_to_string(&Value::Null))
}
