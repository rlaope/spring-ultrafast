//! Ported from `org.springframework.expression.spel.SpelDocumentationTests` (the reference
//! manual examples). Examples that need `java.util.Date`, `String#formatted`,
//! `OperatorOverloader`, `IndexAccessor`, `java.math.RoundingMode` or `new String(byte[])` are listed in
//! `docs/compat/gaps-spring-expression.md`.
#![allow(non_snake_case)]

mod common;

use common::{Bean, INVENTOR, PLACE_OF_BIRTH, T, s, t, v};
use ultrafast_expression::{
    EvaluationContext, Function, JavaType, ParserContext, SpelExpressionParser, Value,
    convert::types,
};

const BOOLEAN: &str = "java.lang.Boolean";
const STRING: &str = "java.lang.String";
const IEEE: &str = "org.springframework.expression.spel.SpelDocumentationTests$IEEE";

fn pob(city: &str) -> Value {
    Bean::new(PLACE_OF_BIRTH)
        .field("city", city)
        .field("country", Value::Null)
        .writable("city", Some(types::string()))
        .writable("country", Some(types::string()))
        .into_value()
}

fn strings(xs: &[&str]) -> Value {
    Value::array(
        types::string(),
        xs.iter().map(|x| Value::from(*x)).collect(),
    )
}

/// `testresources.Inventor` with the given name/nationality, writable name, foo and counter.
fn inventor(name: &str, nationality: &str, place: Value, inventions: &[&str]) -> Value {
    Bean::new(INVENTOR)
        .field("name", name)
        .field("nationality", nationality)
        .field("placeOfBirth", place)
        .field("inventions", strings(inventions))
        .field("foo", Value::Null)
        .field("counter", 0)
        .writable("name", Some(types::string()))
        .writable("foo", Some(types::string()))
        .writable("counter", Some(JavaType::primitive("int")))
        .writable("placeOfBirth", Some(JavaType::class(PLACE_OF_BIRTH)))
        .into_value()
}

const TESLA_INVENTIONS: [&str; 9] = [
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

fn tesla() -> Value {
    inventor("Nikola Tesla", "Serbian", pob("Smiljan"), &TESLA_INVENTIONS)
}

fn pupin() -> Value {
    inventor("Pupin", "Idvor", pob("Idvor"), &[])
}

/// Spring's `SpelDocumentationTests$IEEE` society.
fn ieee() -> Value {
    let tesla = tesla();
    let pupin = pupin();
    let officers = Value::map(vec![
        (Value::from("president"), pupin.clone()),
        (Value::from("advisors"), Value::list(vec![tesla.clone()])),
    ]);
    Bean::new(IEEE)
        .field("name", Value::Null)
        .field("members", Value::list(vec![tesla, pupin]))
        .field("officers", officers.clone())
        .field("reverse", Value::list(vec![officers]))
        .writable("name", Some(types::string()))
        .writable("members", Some(types::list()))
        .methods(|_, m, args| match (m, args) {
            ("isMember", [_]) => Some(Ok(Value::Bool(true))),
            _ => None,
        })
        .into_value()
}

fn ieee_ctx() -> (EvaluationContext, Value) {
    let society = ieee();
    (EvaluationContext::with_root(society.clone()), society)
}

fn parser() -> SpelExpressionParser {
    SpelExpressionParser::new()
}

fn get(ctx: &EvaluationContext, e: &str) -> Value {
    parser()
        .parse_expression(e)
        .unwrap_or_else(|x| panic!("parse {e}: {x}"))
        .get_value_in(ctx)
        .unwrap_or_else(|x| panic!("eval {e}: {x}"))
}

fn get_as(ctx: &EvaluationContext, e: &str, ty: JavaType) -> Value {
    parser()
        .parse_expression(e)
        .unwrap()
        .get_value_as(ctx, &ty)
        .unwrap_or_else(|x| panic!("eval {e}: {x}"))
}

fn get_on(ctx: &EvaluationContext, root: &Value, e: &str) -> Value {
    parser()
        .parse_expression(e)
        .unwrap()
        .get_value_in_with_root(ctx, root.clone())
        .unwrap_or_else(|x| panic!("eval {e}: {x}"))
}

fn plain(e: &str) -> Value {
    get(&EvaluationContext::standard(), e)
}

fn name_of(v: &Value) -> Value {
    match v {
        Value::Object(o) => o.read_property("name").unwrap(),
        other => panic!("not an inventor: {other:?}"),
    }
}

fn set_members_null(society: &Value) {
    match society {
        Value::Object(o) => o.write_property("members", Value::Null).unwrap(),
        _ => unreachable!(),
    }
}

fn texts(xs: &[&str]) -> Vec<Value> {
    xs.iter().map(|x| Value::from(*x)).collect()
}

fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items(),
        // Spring converts a projected array to the requested `List`.
        Value::Array(a) => a.items(),
        other => panic!("not a list: {other:?}"),
    }
}

// ---------------------------------------------------------------- Miscellaneous

#[test]
fn spel_documentation_tests__miscellaneous__method_invocation() {
    t().evaluate("'Hello World'.concat('!')", s("Hello World!"), STRING);
}

#[test]
fn spel_documentation_tests__miscellaneous__array_length_access() {
    t().evaluate("'Hello World'.bytes.length", v(11), "java.lang.Integer");
}

#[test]
fn spel_documentation_tests__miscellaneous__root_object() {
    let ctx = EvaluationContext::standard();
    ctx.set_root_object(tesla());
    assert_eq!(get(&ctx, "name"), Value::from("Nikola Tesla"));
}

#[test]
fn spel_documentation_tests__miscellaneous__equality_check() {
    let ctx = EvaluationContext::standard();
    ctx.set_root_object(tesla());
    assert_eq!(
        get_as(&ctx, "name == 'Nikola Tesla'", types::boolean()),
        Value::Bool(true)
    );
}

// ---------------------------------------------------------------- ExpressionsInBeanDefinitions

#[test]
fn spel_documentation_tests__expressions_in_bean_definitions__xml_based_config() {
    t().evaluate("(T(java.lang.Math).random() * 100.0 )>0", v(true), BOOLEAN);
}

// ---------------------------------------------------------------- LiteralExpressions

#[test]
fn spel_documentation_tests__literal_expressions__literals() {
    assert_eq!(plain("'Hello World'"), Value::from("Hello World"));
    assert_eq!(plain("6.0221415E+23"), Value::Double(6.0221415E+23));
    assert_eq!(plain("0x7FFFFFFF"), Value::Int(i32::MAX));
    assert_eq!(plain("true"), Value::Bool(true));
    assert!(plain("null").is_null());
}

// ---------------------------------------------------------------- PropertiesArraysListsMapsAndIndexers

#[test]
fn spel_documentation_tests__properties_arrays_lists_maps_and_indexers__indexing_into_arrays_and_collections()
 {
    let tesla_ctx = common::test_context();
    let (society_ctx, _) = ieee_ctx();
    assert_eq!(
        get_as(&tesla_ctx, "inventions[3]", types::string()),
        Value::from("Induction motor")
    );
    assert_eq!(
        get_as(&society_ctx, "members[0].Name", types::string()),
        Value::from("Nikola Tesla")
    );
    assert_eq!(
        get_as(&society_ctx, "members[0].Inventions[6]", types::string()),
        Value::from("Wireless communication")
    );
}

#[test]
fn spel_documentation_tests__properties_arrays_lists_maps_and_indexers__indexing_into_strings() {
    let (ctx, _) = ieee_ctx();
    assert_eq!(
        get_as(&ctx, "members[0].name[7]", types::string()),
        Value::from("T")
    );
}

#[test]
fn spel_documentation_tests__properties_arrays_lists_maps_and_indexers__indexing_into_maps() {
    let (ctx, _) = ieee_ctx();
    let pupin = get(&ctx, "officers['president']");
    assert_eq!(name_of(&pupin), Value::from("Pupin"));
    assert_eq!(
        get_as(
            &ctx,
            "officers['president'].placeOfBirth.city",
            types::string()
        ),
        Value::from("Idvor")
    );
    let country = "officers['advisors'][0].placeOfBirth.Country";
    parser()
        .parse_expression(country)
        .unwrap()
        .set_value(&ctx, "Croatia")
        .unwrap();
    assert_eq!(
        get_as(&ctx, country, types::string()),
        Value::from("Croatia")
    );
}

#[test]
fn spel_documentation_tests__properties_arrays_lists_maps_and_indexers__indexing_into_objects() {
    let t = t();
    let tesla = inventor("Nikola Tesla", "", Value::Null, &[]);
    assert_eq!(
        get_on(&t.context, &tesla, "#root['name']"),
        Value::from("Nikola Tesla")
    );
}

// ---------------------------------------------------------------- Methods

#[test]
fn spel_documentation_tests__methods__method_invocation() {
    assert_eq!(plain("'abc'.substring(1, 3)"), Value::from("bc"));
    let (ctx, _) = ieee_ctx();
    assert_eq!(
        get_as(&ctx, "isMember('Mihajlo Pupin')", types::boolean()),
        Value::Bool(true)
    );
}

// ---------------------------------------------------------------- Operators

#[test]
fn spel_documentation_tests__operators__standard_relational_operators() {
    assert_eq!(plain("2 == 2"), Value::Bool(true));
    assert_eq!(plain("2 < -5.0"), Value::Bool(false));
    assert_eq!(plain("'black' < 'block'"), Value::Bool(true));
}

#[test]
fn spel_documentation_tests__operators__other_relational_operators() {
    for (e, r) in [
        ("1 between {1, 5}", true),
        ("1 between {10, 15}", false),
        ("'elephant' between {'aardvark', 'zebra'}", true),
        ("'elephant' between {'aardvark', 'cobra'}", false),
        ("123 instanceof T(Integer)", true),
        ("'xyz' instanceof T(Integer)", false),
        ("'5.00' matches '^-?\\d+(\\.\\d{2})?$'", true),
        ("'5.0067' matches '^-?\\d+(\\.\\d{2})?$'", false),
    ] {
        assert_eq!(plain(e), Value::Bool(r), "{e}");
    }
}

#[test]
fn spel_documentation_tests__operators__logical_operators() {
    let (ctx, _) = ieee_ctx();
    assert_eq!(plain("true and false"), Value::Bool(false));
    assert_eq!(
        get(
            &ctx,
            "isMember('Nikola Tesla') and isMember('Mihajlo Pupin')"
        ),
        Value::Bool(true)
    );
    assert_eq!(plain("true or false"), Value::Bool(true));
    assert_eq!(
        get(
            &ctx,
            "isMember('Nikola Tesla') or isMember('Albert Einstien')"
        ),
        Value::Bool(true)
    );
    assert_eq!(plain("!true"), Value::Bool(false));
    assert_eq!(
        get(
            &ctx,
            "isMember('Nikola Tesla') and !isMember('Mihajlo Pupin')"
        ),
        Value::Bool(false)
    );
}

#[test]
fn spel_documentation_tests__operators__string_operators() {
    assert_eq!(plain("'hello' + ' ' + 'world'"), Value::from("hello world"));
    assert_eq!(
        get_as(
            &EvaluationContext::standard(),
            "'d' - 3",
            JavaType::primitive("char")
        ),
        Value::Char('a')
    );
    assert_eq!(plain("'abc' * 2"), Value::from("abcabc"));
}

#[test]
fn spel_documentation_tests__operators__mathematical_operators() {
    let inv = inventor("", "", Value::Null, &[]);
    let ctx = EvaluationContext::simple_read_write();
    let int = |e: &str| {
        get_as(
            &EvaluationContext::standard(),
            e,
            JavaType::primitive("int"),
        )
    };
    let dbl = |e: &str| {
        get_as(
            &EvaluationContext::standard(),
            e,
            JavaType::primitive("double"),
        )
    };
    assert_eq!(int("1 + 1"), Value::Int(2));
    assert_eq!(int("1 - -3"), Value::Int(4));
    assert_eq!(dbl("1000.00 - 1e4"), Value::Double(-9000.0));
    assert_eq!(get_on(&ctx, &inv, "counter++ + 2"), Value::Int(2));
    assert_eq!(get_on(&ctx, &inv, "3 + ++counter"), Value::Int(5));
    assert_eq!(get_on(&ctx, &inv, "counter-- + 4"), Value::Int(6));
    assert_eq!(get_on(&ctx, &inv, "5 + --counter"), Value::Int(5));
    assert_eq!(int("-2 * -3"), Value::Int(6));
    assert_eq!(dbl("2.0 * 3e0 * 4"), Value::Double(24.0));
    assert_eq!(int("6 / -3"), Value::Int(-2));
    assert_eq!(dbl("8.0 / 4e0 / 2"), Value::Double(1.0));
    assert_eq!(int("7 % 4"), Value::Int(3));
    assert_eq!(int("8 / 5 % 2"), Value::Int(1));
    assert_eq!(int("(2^31) - 1"), Value::Int(i32::MAX));
    assert_eq!(int("-2^31"), Value::Int(i32::MIN));
    assert_eq!(int("1+2-3*8"), Value::Int(-21));
}

#[test]
fn spel_documentation_tests__operators__assignment() {
    let inv = inventor("", "", Value::Null, &[]);
    let ctx = EvaluationContext::simple_read_write();
    ctx.set_root_object(inv.clone());
    parser()
        .parse_expression("foo")
        .unwrap()
        .set_value(&ctx, "Alexander Seovic2")
        .unwrap();
    assert_eq!(get_on(&ctx, &inv, "foo"), Value::from("Alexander Seovic2"));
    let aleks = get_on(&ctx, &inv, "foo = 'Alexandar Seovic'");
    assert_eq!(get_on(&ctx, &inv, "foo"), Value::from("Alexandar Seovic"));
    assert_eq!(aleks, Value::from("Alexandar Seovic"));
}

// ---------------------------------------------------------------- Variables

#[test]
fn spel_documentation_tests__variables__variables() {
    let tesla = inventor("Nikola Tesla", "Serbian", Value::Null, &[]);
    let ctx = EvaluationContext::simple_read_write();
    ctx.set_variable("newName", "Mike Tesla");
    get_on(&ctx, &tesla, "name = #newName");
    assert_eq!(name_of(&tesla), Value::from("Mike Tesla"));
}

#[test]
fn spel_documentation_tests__variables__this_variable() {
    let ctx = EvaluationContext::simple_read_write();
    ctx.set_variable(
        "primes",
        Value::list(
            [2, 3, 5, 7, 11, 13, 17]
                .into_iter()
                .map(Value::Int)
                .collect(),
        ),
    );
    let r = get_as(&ctx, "#primes.?[#this > 10]", types::list());
    assert_eq!(
        items(&r),
        vec![Value::Int(11), Value::Int(13), Value::Int(17)]
    );
}

#[test]
fn spel_documentation_tests__variables__this_and_root_variables() {
    let ctx = EvaluationContext::simple_read_write();
    let tesla = inventor(
        "Nikola Tesla",
        "",
        Value::Null,
        &["Telephone repeater", "Tesla coil transformer"],
    );
    let r = get_on(
        &ctx,
        &tesla,
        "#root.inventions.![#root.name + ' invented the ' + #this + '.']",
    );
    assert_eq!(
        items(&r),
        texts(&[
            "Nikola Tesla invented the Telephone repeater.",
            "Nikola Tesla invented the Tesla coil transformer.",
        ])
    );
}

// ---------------------------------------------------------------- Functions

fn reverse_string() -> Function {
    Function::method("reverseString", vec![types::string()], |a| {
        Ok(Value::from(
            a[0].to_java_string().chars().rev().collect::<String>(),
        ))
    })
}

/// `String#formatted` restricted to `%s` (what these examples use).
fn format_s(template: &str, args: &[Value]) -> String {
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

#[test]
fn spel_documentation_tests__functions__register_function_via_method_with_standard_evaluation_context()
 {
    let ctx = EvaluationContext::standard();
    ctx.register_function("reverseString", reverse_string());
    assert_eq!(
        get_as(&ctx, "#reverseString('hello world')", types::string()),
        Value::from("dlrow olleh")
    );
}

#[test]
fn spel_documentation_tests__functions__register_function_via_method_with_simple_evaluation_context()
 {
    let ctx = EvaluationContext::simple_read_only();
    ctx.set_variable(
        "reverseString",
        Value::Function(std::sync::Arc::new(reverse_string())),
    );
    assert_eq!(
        get_as(&ctx, "#reverseString('hello world')", types::string()),
        Value::from("dlrow olleh")
    );
}

#[test]
fn spel_documentation_tests__functions__register_function_via_method_handle_not_bound() {
    let ctx = EvaluationContext::standard();
    ctx.register_function(
        "message",
        Function::method(
            "formatted",
            vec![types::string(), JavaType::array_of(&types::object())],
            |a| {
                let args = match &a[1] {
                    Value::Array(x) => x.items(),
                    _ => vec![],
                };
                Ok(Value::from(format_s(&a[0].to_java_string(), &args)))
            },
        )
        .varargs()
        .method_handle(),
    );
    assert_eq!(
        get_as(
            &ctx,
            "#message('Simple message: <%s>', 'Hello World', 'ignored')",
            types::string()
        ),
        Value::from("Simple message: <Hello World>")
    );
}

#[test]
fn spel_documentation_tests__functions__register_function_via_method_handle_fully_bound() {
    let ctx = EvaluationContext::standard();
    let template = "This is a %s message with %s words: <%s>";
    let bound = vec![
        Value::from("prerecorded"),
        Value::Int(3),
        Value::from("Oh Hello World!"),
        Value::from("ignored"),
    ];
    ctx.register_function(
        "message",
        Function::method("formatted", vec![], move |_| {
            Ok(Value::from(format_s(template, &bound)))
        })
        .method_handle(),
    );
    assert_eq!(
        get_as(&ctx, "#message()", types::string()),
        Value::from("This is a prerecorded message with 3 words: <Oh Hello World!>")
    );
}

// ---------------------------------------------------------------- Varargs

#[test]
fn spel_documentation_tests__varargs__varargs_method_invocation_with_type_conversion() {
    let ctx = EvaluationContext::simple_read_only();
    let f = Function::method(
        "reverseStrings",
        vec![JavaType::array_of(&types::string())],
        |a| {
            let mut xs: Vec<String> = match &a[0] {
                Value::Array(x) => x.items().iter().map(Value::to_java_string).collect(),
                _ => vec![],
            };
            xs.reverse();
            Ok(Value::from(xs.join(", ")))
        },
    )
    .varargs();
    ctx.set_variable("reverseStrings", Value::Function(std::sync::Arc::new(f)));
    assert_eq!(
        get_as(
            &ctx,
            "#reverseStrings('SpEL', 1, 10F / 5, 3.0000)",
            types::string()
        ),
        Value::from("3.0, 2.0, 1, SpEL")
    );
}

// ---------------------------------------------------------------- TernaryOperator

#[test]
fn spel_documentation_tests__ternary_operator__ternary() {
    assert_eq!(
        plain("false ? 'trueExp' : 'falseExp'"),
        Value::from("falseExp")
    );
    let (ctx, _) = ieee_ctx();
    parser()
        .parse_expression("Name")
        .unwrap()
        .set_value(&ctx, "IEEE")
        .unwrap();
    ctx.set_variable("queryName", "Nikola Tesla");
    let e = "isMember(#queryName) ? #queryName + ' is a member of the ' \
             + Name + ' Society' : #queryName + ' is not a member of the ' + Name + ' Society'";
    assert_eq!(
        get_as(&ctx, e, types::string()),
        Value::from("Nikola Tesla is a member of the IEEE Society")
    );
}

// ---------------------------------------------------------------- SaveNavigationOperator

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_property_access() {
    let t: T = t();
    let tesla = inventor("Nikola Tesla", "Serbian", pob("Smiljan"), &[]);
    assert_eq!(
        get_on(&t.context, &tesla, "placeOfBirth?.city"),
        Value::from("Smiljan")
    );
    match &tesla {
        Value::Object(o) => o.write_property("placeOfBirth", Value::Null).unwrap(),
        _ => unreachable!(),
    }
    assert!(get_on(&t.context, &tesla, "placeOfBirth?.city").is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_indexing() {
    let (ctx, society) = ieee_ctx();
    assert_eq!(
        name_of(&get(&ctx, "members?.[0]")),
        Value::from("Nikola Tesla")
    );
    set_members_null(&society);
    assert!(get(&ctx, "members?.[0]").is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_selection() {
    let (ctx, society) = ieee_ctx();
    let e = "members?.?[nationality == 'Serbian']";
    let names: Vec<Value> = items(&get(&ctx, e)).iter().map(name_of).collect();
    assert_eq!(names, texts(&["Nikola Tesla"]));
    set_members_null(&society);
    assert!(get(&ctx, e).is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_select_first() {
    let (ctx, society) = ieee_ctx();
    let e = "members?.^[nationality == 'Serbian' || nationality == 'Idvor']";
    assert_eq!(name_of(&get(&ctx, e)), Value::from("Nikola Tesla"));
    set_members_null(&society);
    assert!(get(&ctx, e).is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_select_first_and_property_access()
{
    let (ctx, society) = ieee_ctx();
    let e = "members?.^[nationality == 'Serbian']?.name";
    assert_eq!(get(&ctx, e), Value::from("Nikola Tesla"));
    set_members_null(&society);
    assert!(get(&ctx, e).is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_select_last() {
    let (ctx, society) = ieee_ctx();
    let e = "members?.$[nationality == 'Serbian' || nationality == 'Idvor']";
    assert_eq!(name_of(&get(&ctx, e)), Value::from("Pupin"));
    set_members_null(&society);
    assert!(get(&ctx, e).is_null());
}

#[test]
fn spel_documentation_tests__save_navigation_operator__null_safe_projection() {
    let (ctx, society) = ieee_ctx();
    let e = "members?.![placeOfBirth.city]";
    assert_eq!(items(&get(&ctx, e)), texts(&["Smiljan", "Idvor"]));
    set_members_null(&society);
    assert!(get(&ctx, e).is_null());
}

// ---------------------------------------------------------------- CollectionSelection / Projection

#[test]
fn spel_documentation_tests__collection_selection__selection() {
    let (ctx, _) = ieee_ctx();
    let names: Vec<Value> = items(&get(&ctx, "members.?[nationality == 'Serbian']"))
        .iter()
        .map(name_of)
        .collect();
    assert_eq!(names, texts(&["Nikola Tesla"]));
}

#[test]
fn spel_documentation_tests__collection_projection__projection() {
    let (ctx, _) = ieee_ctx();
    assert_eq!(
        items(&get(&ctx, "members.![placeOfBirth.city]")),
        texts(&["Smiljan", "Idvor"])
    );
}

// ---------------------------------------------------------------- ExpressionTemplating

#[test]
fn spel_documentation_tests__expression_templating__templating() {
    let phrase = parser()
        .parse_template(
            "random number is ${T(java.lang.Math).random()}",
            &ParserContext::template("${", "}"),
        )
        .unwrap()
        .get_value()
        .unwrap();
    assert!(
        phrase.as_str().unwrap().starts_with("random number"),
        "{phrase:?}"
    );
}
