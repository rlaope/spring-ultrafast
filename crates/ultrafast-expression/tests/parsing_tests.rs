//! Ported from `org.springframework.expression.spel.ParsingTests`: parse an expression and
//! compare `toStringAST()` with the expected canonical form.
#![allow(non_snake_case)]

mod common;

use common::{i, st, t};
use ultrafast_expression::{Insert, SpelExpressionParser, SpelMessage};

fn parse_check(expr: &str) {
    parse_check2(expr, expr);
}

fn parse_check2(expr: &str, expected: &str) {
    let e = SpelExpressionParser::new()
        .parse_raw(expr)
        .unwrap_or_else(|e| panic!("parse {expr}: {e}"));
    assert_eq!(e.to_string_ast(), expected, "AST of {expr}");
}

// ------------------------------------------------------------------ Miscellaneous

#[test]
fn parsing_tests__miscellaneous__compound_expressions() {
    parse_check("#var1.methodOne().methodTwo(42)");
    parse_check("#func1().methodOne().methodTwo(42)");
    parse_check("#func2('enigma').methodOne().methodTwo(42)");
    parse_check("property1.property2.methodOne()");
    parse_check("property1.methodOne('enigma').methodTwo(42)");
    parse_check("property1.methodOne().property2.methodTwo()");
    parse_check("property1[0].property2['key'].methodTwo()");
    parse_check("property1[0][1].property2['key'][42].methodTwo()");
    parse_check("#var1?.methodOne()?.methodTwo(42)");
    parse_check("#func1()?.methodOne()?.methodTwo(42)");
    parse_check("#func2('enigma')?.methodOne()?.methodTwo(42)");
    parse_check("property1?.property2?.methodOne()");
    parse_check("property1?.methodOne('enigma')?.methodTwo(42)");
    parse_check("property1?.methodOne()?.property2?.methodTwo()");
    parse_check("property1?.[0]?.property2?.['key']?.methodTwo()");
    parse_check("property1?.[0]?.[1]?.property2?.['key']?.[42]?.methodTwo()");
}

#[test]
fn parsing_tests__miscellaneous__supported_characters_in_identifiers() {
    for e in [
        "#var='value'",
        "#Varz='value'",
        "#VarZ='value'",
        "#_var='value'",
        "#$var='value'",
        "#_$_='value'",
        "age",
        "getAge()",
        "get$age()",
        "Age",
        "__age",
        "get__age()",
        "person.age",
        "person.getAge()",
        "person.get$age()",
        "person$1.age",
        "person_1.Age",
        "person_1.__age",
        "Person_1.get__age()",
        "begrüssung",
        "#begrüssung",
        "begrüssung[1]",
        "service.begrüssung",
        "service.getBegrüssung()",
        "Spaß",
        "buenos_sueños",
        "have乐趣()",
    ] {
        parse_check(e);
    }
}

#[test]
fn parsing_tests__miscellaneous__unsupported_character() {
    let t = t();
    for (expr, ch, pos) in [
        ("apple~banana", '~', 6),
        ("map[‘c]", '‘', 5),
        ("A § B", '§', 3),
    ] {
        t.parse_and_check_error(
            expr,
            SpelMessage::UNSUPPORTED_CHARACTER,
            Some(pos),
            &[Insert::Char(ch), i(ch as i64)],
        );
    }
}

#[test]
fn parsing_tests__miscellaneous__null_literal() {
    parse_check("null");
}

#[test]
fn parsing_tests__miscellaneous__mixed_operators() {
    parse_check2("true and 5>3", "(true and (5 > 3))");
}

#[test]
fn parsing_tests__miscellaneous__assignment_to_variables() {
    parse_check("#var1='value1'");
}

#[test]
fn parsing_tests__miscellaneous__indexing() {
    parse_check("#var[2]");
    parse_check("person['name']");
    parse_check("person[name]");
    parse_check("array[2]");
    parse_check("array[2][3]");
    parse_check("func()[2]");
    parse_check("#func()[2]");
    parse_check("'abc'[2]");
    parse_check2("\"abc\"[2]", "'abc'[2]");
    parse_check("{1,2,3}[2]");
    parse_check("{'k':'v'}['k']");
    parse_check("{'k':'v'}[k]");
    parse_check("{'k1':'v1','k2':'v2'}['k2']");
    parse_check("{'k1':'v1','k2':'v2'}[k2]");
}

#[test]
fn parsing_tests__miscellaneous__projection() {
    parse_check("{1,2,3}.![#isEven()]");
    parse_check("{1,2,3}?.![#isEven()]");
}

#[test]
fn parsing_tests__miscellaneous__selection() {
    parse_check("{1,2,3}.?[#isEven(#this)]");
    parse_check("{1,2,3}?.?[#isEven(#this)]");
}

#[test]
fn parsing_tests__miscellaneous__select_first() {
    parse_check("{1,2,3}.^[#isEven(#this)]");
    parse_check("{1,2,3}?.^[#isEven(#this)]");
}

#[test]
fn parsing_tests__miscellaneous__select_last() {
    parse_check("{1,2,3}.$[#isEven(#this)]");
    parse_check("{1,2,3}?.$[#isEven(#this)]");
}

// ------------------------------------------------------------------ LiteralBooleans

#[test]
fn parsing_tests__literal_booleans__literal_boolean_false() {
    parse_check("false");
}

#[test]
fn parsing_tests__literal_booleans__literal_boolean_true() {
    parse_check("true");
}

#[test]
fn parsing_tests__literal_booleans__literal_boolean_not_true() {
    parse_check("!true");
    parse_check2("not true", "!true");
}

// ------------------------------------------------------------------ LiteralNumbers

#[test]
fn parsing_tests__literal_numbers__literal_long() {
    parse_check2("37L", "37");
}

#[test]
fn parsing_tests__literal_numbers__literal_integers() {
    parse_check("1");
    parse_check("1415");
}

#[test]
fn parsing_tests__literal_numbers__literal_real() {
    parse_check2("6.0221415E+23", "6.0221415E23");
}

#[test]
fn parsing_tests__literal_numbers__literal_hex() {
    parse_check2("0x7FFFFFFF", "2147483647");
}

// ------------------------------------------------------------------ LiteralStrings

#[test]
fn parsing_tests__literal_strings__inside_single_quotes() {
    parse_check("'hello'");
    parse_check("'hello world'");
}

#[test]
fn parsing_tests__literal_strings__inside_double_quotes() {
    parse_check2("\"hello\"", "'hello'");
    parse_check2("\"hello world\"", "'hello world'");
}

#[test]
fn parsing_tests__literal_strings__single_quotes_inside_single_quotes() {
    parse_check("'Tony''s Pizza'");
    parse_check("'big ''''pizza'''' parlor'");
}

#[test]
fn parsing_tests__literal_strings__double_quotes_inside_double_quotes() {
    parse_check2("\"big \"\"pizza\"\" parlor\"", "'big \"pizza\" parlor'");
    parse_check2(
        "\"big \"\"\"\"pizza\"\"\"\" parlor\"",
        "'big \"\"pizza\"\" parlor'",
    );
}

#[test]
fn parsing_tests__literal_strings__single_quotes_inside_double_quotes() {
    parse_check2("\"Tony's Pizza\"", "'Tony''s Pizza'");
    parse_check2("\"big ''pizza'' parlor\"", "'big ''''pizza'''' parlor'");
}

#[test]
fn parsing_tests__literal_strings__double_quotes_inside_single_quotes() {
    parse_check("'big \"pizza\" parlor'");
    parse_check("'two double \"\" quotes'");
}

#[test]
fn parsing_tests__literal_strings__in_compound_expressions() {
    parse_check2("'123''4' == '123''4'", "('123''4' == '123''4')");
    parse_check2("('123''4'=='123''4')", "('123''4' == '123''4')");
    parse_check2("\"123\"\"4\" == \"123\"\"4\"", "('123\"4' == '123\"4')");
}

// ------------------------------------------------------------------ BooleanOperators

#[test]
fn parsing_tests__boolean_operators__boolean_operators_or01() {
    parse_check2("false or false", "(false or false)");
}

#[test]
fn parsing_tests__boolean_operators__boolean_operators_or02() {
    parse_check2("false or true", "(false or true)");
}

#[test]
fn parsing_tests__boolean_operators__boolean_operators_or03() {
    parse_check2("true or false", "(true or false)");
}

#[test]
fn parsing_tests__boolean_operators__boolean_operators_or04() {
    parse_check2("true or false", "(true or false)");
}

#[test]
fn parsing_tests__boolean_operators__boolean_operators_mix() {
    parse_check2("false or true and false", "(false or (true and false))");
}

// ------------------------------------------------------------------ RelationalOperators

#[test]
fn parsing_tests__relational_operators__rel_operators_g_t() {
    parse_check2("3>6", "(3 > 6)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_l_t() {
    parse_check2("3<6", "(3 < 6)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_l_e() {
    parse_check2("3<=6", "(3 <= 6)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_g_e01() {
    parse_check2("3>=6", "(3 >= 6)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_g_e02() {
    parse_check2("3>=3", "(3 >= 3)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_between_numbers() {
    parse_check2("1 between {1, 5}", "(1 between {1,5})");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_between_strings() {
    parse_check2(
        "'efg' between {'abc', 'xyz'}",
        "('efg' between {'abc','xyz'})",
    );
}

#[test]
fn parsing_tests__relational_operators__rel_operators_instance_of_int() {
    parse_check2("'xyz' instanceof int", "('xyz' instanceof int)");
}

#[test]
fn parsing_tests__relational_operators__rel_operators_instance_of_list() {
    parse_check2(
        "{1, 2, 3, 4, 5} instanceof List",
        "({1,2,3,4,5} instanceof List)",
    );
}

#[test]
fn parsing_tests__relational_operators__rel_operators_matches() {
    parse_check2(
        "'5.0067' matches '^-?\\d+(\\.\\d{2})?$'",
        "('5.0067' matches '^-?\\d+(\\.\\d{2})?$')",
    );
    parse_check2(
        "'5.00' matches '^-?\\d+(\\.\\d{2})?$'",
        "('5.00' matches '^-?\\d+(\\.\\d{2})?$')",
    );
}

// ------------------------------------------------------------------ StringOperators

#[test]
fn parsing_tests__string_operators__string_concatenation() {
    parse_check2("'a' + 'b'", "('a' + 'b')");
    parse_check2("'hello' + ' ' + 'world'", "(('hello' + ' ') + 'world')");
}

#[test]
fn parsing_tests__string_operators__character_subtraction() {
    parse_check2("'X' - 3", "('X' - 3)");
    parse_check2("'X' - 2 - 1", "(('X' - 2) - 1)");
}

#[test]
fn parsing_tests__string_operators__string_repeat() {
    parse_check2("'abc' * 2", "('abc' * 2)");
    parse_check2("'abc' * 2 * 2", "(('abc' * 2) * 2)");
}

// ------------------------------------------------------------------ MathematicalOperators

#[test]
fn parsing_tests__mathematical_operators__math_operators_add_integers() {
    parse_check2("2+4", "(2 + 4)");
}

#[test]
fn parsing_tests__mathematical_operators__math_operators_subtract() {
    parse_check2("5-4", "(5 - 4)");
}

#[test]
fn parsing_tests__mathematical_operators__math_operators_multiply() {
    parse_check2("7*4", "(7 * 4)");
}

#[test]
fn parsing_tests__mathematical_operators__math_operators_divide() {
    parse_check2("8/4", "(8 / 4)");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_modulus() {
    parse_check2("7 % 4", "(7 % 4)");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_increment_prefix() {
    parse_check2("++foo", "++foo");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_increment_postfix() {
    parse_check2("foo++", "foo++");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_decrement_prefix() {
    parse_check2("--foo", "--foo");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_decrement_postfix() {
    parse_check2("foo--", "foo--");
}

#[test]
fn parsing_tests__mathematical_operators__math_operator_power() {
    parse_check2("3^2", "(3 ^ 2)");
    parse_check2("3.0d^2.0d", "(3.0 ^ 2.0)");
    parse_check2("3L^2L", "(3 ^ 2)");
    parse_check2("(2^32)^2", "((2 ^ 32) ^ 2)");
    parse_check2(
        "new java.math.BigDecimal('5') ^ 3",
        "(new java.math.BigDecimal('5') ^ 3)",
    );
}

// ------------------------------------------------------------------ BeanReferences

#[test]
fn parsing_tests__bean_references__references() {
    parse_check("@foo");
    parse_check("@'foo.bar'");
    parse_check2("@\"foo.bar.goo\"", "@'foo.bar.goo'");
    parse_check("@$$foo");
}

// ------------------------------------------------------------------ Properties

#[test]
fn parsing_tests__properties__properties_single() {
    parse_check("name");
}

#[test]
fn parsing_tests__properties__properties_double() {
    parse_check("placeofbirth.CitY");
}

#[test]
fn parsing_tests__properties__properties_multiple() {
    parse_check("a.b.c.d.e");
}

// ------------------------------------------------------------------ InlineCollections

#[test]
fn parsing_tests__inline_collections__inline_list_of_integers() {
    parse_check("{1,2,3,4}");
    parse_check2("{1, 2, 3, 4, 5}", "{1,2,3,4,5}");
}

#[test]
fn parsing_tests__inline_collections__inline_list_of_strings() {
    parse_check2("{'abc','xyz'}", "{'abc','xyz'}");
    parse_check2("{\"abc\",  'xyz'}", "{'abc','xyz'}");
}

#[test]
fn parsing_tests__inline_collections__inline_map_string_to_object() {
    parse_check("{'key1':'Value 1','today':DateTime.Today}");
}

#[test]
fn parsing_tests__inline_collections__inline_map_integer_to_string() {
    parse_check("{1:'January',2:'February',3:'March'}");
}

// ------------------------------------------------------------------ MethodsConstructorsAndArrays

#[test]
fn parsing_tests__methods_constructors_and_arrays__methods() {
    parse_check("echo()");
    parse_check("echo(12)");
    parse_check("echo(name)");
    parse_check("echo('Jane')");
    parse_check("echo('Jane',32)");
    parse_check2("echo('Jane', 32)", "echo('Jane',32)");
    parse_check("age.doubleItAndAdd(12)");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__constructor_with_no_arguments() {
    parse_check("new Foo()");
    parse_check("new example.Foo()");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__constructor_with_one_argument() {
    parse_check("new String('hello')");
    parse_check2("new String( 'hello' )", "new String('hello')");
    parse_check2("new String(\"hello\" )", "new String('hello')");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__constructor_with_multiple_arguments() {
    parse_check("new example.Person('Jane',32,true)");
    parse_check2(
        "new example.Person('Jane', 32, true)",
        "new example.Person('Jane',32,true)",
    );
    parse_check2(
        "new example.Person('Jane', 2 * 16, true)",
        "new example.Person('Jane',(2 * 16),true)",
    );
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_one_dimensional_reference_type()
 {
    parse_check("new String[3]");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_one_dimensional_fully_qualified_reference_type()
 {
    parse_check("new java.lang.String[3]");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_one_dimensional_primitive_type()
 {
    parse_check("new int[3]");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_multi_dimensional_reference_type()
 {
    parse_check("new Float[3][4]");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_multi_dimensional_primitive_type()
 {
    parse_check("new int[3][4]");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_one_dimensional_reference_type_with_initializer()
 {
    parse_check("new String[] {'abc','xyz'}");
    parse_check2("new String[] {'abc', 'xyz'}", "new String[] {'abc','xyz'}");
}

#[test]
fn parsing_tests__methods_constructors_and_arrays__array_construction_with_one_dimensional_primitive_type_with_initializer()
 {
    parse_check("new int[] {1,2,3,4,5}");
    parse_check2("new int[] {1, 2, 3, 4, 5}", "new int[] {1,2,3,4,5}");
}

// ------------------------------------------------------------------ VariablesAndFunctions

#[test]
fn parsing_tests__variables_and_functions__variables() {
    parse_check("#foo");
}

#[test]
fn parsing_tests__variables_and_functions__functions() {
    parse_check("#fn(1,2,3)");
    parse_check("#fn('hello')");
}

// ------------------------------------------------------------------ ElvisAndTernaryOperators

#[test]
fn parsing_tests__elvis_and_ternary_operators__elvis() {
    parse_check2("3?:1", "(3 ?: 1)");
    parse_check2("(2*3)?:1*10", "((2 * 3) ?: (1 * 10))");
    parse_check2("((2*3)?:1)*10", "(((2 * 3) ?: 1) * 10)");
}

#[test]
fn parsing_tests__elvis_and_ternary_operators__ternary() {
    parse_check2("1>2?3:4", "((1 > 2) ? 3 : 4)");
    parse_check2("(a ? 1 : 0) * 10", "((a ? 1 : 0) * 10)");
    parse_check2("(a?1:0)*10", "((a ? 1 : 0) * 10)");
    parse_check2(
        "(4 % 2 == 0 ? 1 : 0) * 10",
        "((((4 % 2) == 0) ? 1 : 0) * 10)",
    );
    parse_check2(
        "((4 % 2 == 0) ? 1 : 0) * 10",
        "((((4 % 2) == 0) ? 1 : 0) * 10)",
    );
    parse_check2(
        "{1}.#isEven(#this) == 'y'?'it is even':'it is odd'",
        "(({1}.#isEven(#this) == 'y') ? 'it is even' : 'it is odd')",
    );
}

// ------------------------------------------------------------------ TypeReferences

#[test]
fn parsing_tests__type_references__type_references01() {
    parse_check("T(java.lang.String)");
}

#[test]
fn parsing_tests__type_references__type_references02() {
    parse_check("T(String)");
}

#[allow(dead_code)]
fn _unused() -> Insert {
    st("")
}
