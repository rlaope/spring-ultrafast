//! Ported from `org.springframework.expression.spel.MapTests`.
#![allow(non_snake_case)]

mod common;

use common::{Bean, s, t};
use ultrafast_expression::{
    EvaluationContext, ExceptionKind, Map, MapKind, SpelExpressionParser, SpelMessage, Value,
    ast::NodeKind,
};

const UNMODIFIABLE_MAP: &str = "java.util.Collections$UnmodifiableMap";
const LINKED_HASH_MAP: &str = "java.util.LinkedHashMap";
const BOOLEAN: &str = "java.lang.Boolean";

#[test]
fn map_tests__inline_map_creation_for_literals() {
    let t = t();
    t.evaluate(
        "{'a':1, 'b':2, 'c':3, 'd':4, 'e':5}",
        s("{a=1, b=2, c=3, d=4, e=5}"),
        UNMODIFIABLE_MAP,
    );
    t.evaluate("{'a':1}", s("{a=1}"), UNMODIFIABLE_MAP);
    t.evaluate(
        "{'abc':'def', 'uvw':'xyz'}",
        s("{abc=def, uvw=xyz}"),
        UNMODIFIABLE_MAP,
    );
    t.evaluate("{:}", s("{}"), UNMODIFIABLE_MAP);
}

#[test]
fn map_tests__inline_map_creation_for_non_literals() {
    let t = t();
    t.evaluate("{'key':'abc'=='xyz'}", s("{key=false}"), LINKED_HASH_MAP);
    t.evaluate("{key:'abc'=='xyz'}", s("{key=false}"), LINKED_HASH_MAP);
    t.evaluate("{key:'abc'=='xyz',key2:true}[key]", s("false"), BOOLEAN);
    t.evaluate(
        "{key:'abc'=='xyz',key2:true}.get('key2')",
        s("true"),
        BOOLEAN,
    );
    t.evaluate("{key:'abc'=='xyz',key2:true}['key2']", s("true"), BOOLEAN);
}

#[test]
fn map_tests__inline_map_and_nesting() {
    let t = t();
    t.evaluate(
        "{a:{a:1,b:2,c:3},b:{d:4,e:5,f:6}}",
        s("{a={a=1, b=2, c=3}, b={d=4, e=5, f=6}}"),
        UNMODIFIABLE_MAP,
    );
    t.evaluate(
        "{a:{x:1,y:'2',z:3},b:{u:4,v:{'a','b'},w:5,x:6}}",
        s("{a={x=1, y=2, z=3}, b={u=4, v=[a, b], w=5, x=6}}"),
        UNMODIFIABLE_MAP,
    );
    t.evaluate(
        "{a:{1,2,3},b:{4,5,6}}",
        s("{a=[1, 2, 3], b=[4, 5, 6]}"),
        UNMODIFIABLE_MAP,
    );
}

#[test]
fn map_tests__inline_map_with_funky_keys() {
    t().evaluate(
        "{#root.name:true}",
        s("{Nikola Tesla=true}"),
        LINKED_HASH_MAP,
    );
}

#[test]
fn map_tests__inline_map_syntax_error() {
    t().parse_and_check_error("{key:'abc'", SpelMessage::OOD, None, &[]);
}

#[test]
fn map_tests__inline_map_is_instance_of_map() {
    t().evaluate("{a:1, b:2} instanceof T(java.util.Map)", s("true"), BOOLEAN);
}

#[test]
fn map_tests__inline_map_projection() {
    let t = t();
    let al = "java.util.ArrayList";
    t.evaluate(
        "{a:1,b:2,c:3,d:4}.![value > 2]",
        s("[false, false, true, true]"),
        al,
    );
    t.evaluate(
        "{a:1,b:2,c:3,d:4}.![value % 2 == 0]",
        s("[false, true, false, true]"),
        al,
    );
    t.evaluate(
        "{a:1,b:2,c:3,d:4}.![#isEven(value) == 'y']",
        s("[false, true, false, true]"),
        al,
    );
    t.evaluate(
        "{'a':'y','b':'n','c':'y'}.![value == 'y' ? key : null]",
        s("[a, null, c]"),
        al,
    );
}

#[test]
fn map_tests__inline_map_selection() {
    let t = t();
    let hm = "java.util.HashMap";
    t.evaluate("{a:1,b:2,c:3,d:4}.?[value > 2]", s("{c=3, d=4}"), hm);
    t.evaluate(
        "{a:1,b:2,c:3,d:4,e:5,f:6}.?[value % 2 == 0]",
        s("{b=2, d=4, f=6}"),
        hm,
    );
    t.evaluate(
        "{a:1,b:2,c:3,d:4,e:5,f:6}.?[#isEven(value) == 'y']",
        s("{b=2, d=4, f=6}"),
        hm,
    );
}

#[test]
fn map_tests__map_construction() {
    let t = t();
    assert!(
        t.value("new java.util.HashMap().putAll({a:'a',b:'b'})")
            .is_null()
    );
}

#[test]
fn map_tests__constant_maps() {
    let parser = SpelExpressionParser::new();
    for (e, constant) in [
        ("{f:{'a','b','c'}}", true),
        ("{'a':1,'b':2,'c':3,'d':4,'e':5}", true),
        ("{aaa:'abc'}", true),
        ("{:}", true),
        ("{a:#a,b:2,c:3}", false),
        ("{a:1,b:2,c:Integer.valueOf(4)}", false),
        ("{a:1,b:2,c:{#a}}", false),
        ("{#root.name:true}", false),
        ("{a:1,b:2,c:{d:true,e:false}}", true),
        ("{a:1,b:2,c:{d:{1,2,3},e:{4,5,6},f:{'a','b','c'}}}", true),
        ("{a:{k:#d}}", false),
        ("{@bean:@bean}", false),
    ] {
        let expr = parser.parse_raw(e).unwrap();
        let ast = expr.ast();
        assert!(
            matches!(ast.kind, NodeKind::InlineMap { .. }),
            "{e} should be an InlineMap"
        );
        assert_eq!(ast.is_constant(), constant, "isConstant of {e}");
    }
}

#[test]
fn map_tests__inline_map_is_unmodifiable() {
    let t = t();
    let err = t
        .parser
        .parse_expression("{a:1}[a] = 6")
        .unwrap()
        .get_value_in(&t.context)
        .expect_err("writing into an inline map");
    assert_eq!(err.kind(), &ExceptionKind::UnsupportedOperation);
}

/// Spring's `MapTests$MapHolder` (a public `Map foo` field).
fn map_holder() -> Value {
    let entries = [
        ("NEW", "VALUE"),
        ("new", "value"),
        ("T", "TV"),
        ("t", "tv"),
        ("abc.def", "value"),
        ("VALUE", "37"),
        ("value", "38"),
        ("TV", "new"),
    ];
    let foo_map = Map::new(
        MapKind::HashMap,
        entries
            .iter()
            .map(|(k, v)| (Value::from(*k), Value::from(*v)))
            .collect(),
    );
    Bean::new("org.springframework.expression.spel.MapTests$MapHolder")
        .field("foo", Value::Map(foo_map))
        .into_value()
}

#[test]
fn map_tests__map_keys_that_are_also_sp_el_keywords() {
    let parser = SpelExpressionParser::new();
    for (e, expected) in [
        ("foo[T]", "TV"),
        ("foo[t]", "tv"),
        ("foo['NEW']", "VALUE"),
        ("foo[NEW]", "VALUE"),
        ("foo[new]", "value"),
        ("foo['abc.def']", "value"),
        ("foo[foo[NEW]]", "37"),
        ("foo[foo[new]]", "38"),
        ("foo[foo[foo[T]]]", "value"),
    ] {
        let ctx = EvaluationContext::with_root(map_holder());
        let o = parser
            .parse_expression(e)
            .unwrap()
            .get_value_in(&ctx)
            .unwrap_or_else(|x| panic!("{e}: {x}"));
        assert_eq!(o, Value::from(expected), "{e}");
    }
}
