//! Port of `org.springframework.r2dbc.core.NamedParameterUtilsTests` (Spring v7.0.11).

#![allow(non_snake_case)]

use std::collections::HashMap;
use ultrafast_r2dbc::{
    BindMarkersFactory, BindTarget, MapBindParameterSource, Parameter, ParsedSql,
    parse_sql_statement, substitute_named_parameters,
};

fn indexed() -> BindMarkersFactory {
    BindMarkersFactory::indexed("$", 1)
}

fn anonymous() -> BindMarkersFactory {
    BindMarkersFactory::anonymous("?")
}

fn expand_parsed(p: &ParsedSql) -> String {
    ultrafast_r2dbc::named::substitute_parsed(p, &indexed(), MapBindParameterSource::new())
        .to_query()
        .to_string()
}

fn expand(sql: &str) -> String {
    substitute_named_parameters(sql, &indexed(), MapBindParameterSource::new())
        .unwrap()
        .to_query()
        .to_string()
}

#[derive(Default)]
struct Tracking {
    bindings: HashMap<usize, Parameter>,
}

impl BindTarget for Tracking {
    fn bind_index(&mut self, index: usize, value: Parameter) {
        self.bindings.insert(index, value);
    }
    fn bind_name(&mut self, _: &str, _: Parameter) {}
}

fn names(p: &ParsedSql) -> Vec<&str> {
    p.parameter_names().iter().map(|s| s.as_str()).collect()
}

#[test]
fn named_parameter_utils_tests__should_parse_sql() {
    let p = parse_sql_statement("xxx :a yyyy :b :c :a zzzzz").unwrap();
    assert_eq!(names(&p), ["a", "b", "c", "a"]);
    assert_eq!(p.total_parameter_count(), 4);
    assert_eq!(p.named_parameter_count(), 3);

    let p2 = parse_sql_statement("xxx &a yyyy ? zzzzz").unwrap();
    assert_eq!(names(&p2), ["a"]);
    assert_eq!(p2.total_parameter_count(), 1);
    assert_eq!(p2.named_parameter_count(), 1);

    let p3 = parse_sql_statement("xxx &ä+:ö\t:ü%10 yyyy ? zzzzz").unwrap();
    assert_eq!(names(&p3), ["ä", "ö", "ü"]);
}

#[test]
fn named_parameter_utils_tests__substitute_named_parameters() {
    let src = || {
        MapBindParameterSource::new()
            .add("a", Parameter::of("a"))
            .add("b", Parameter::of("b"))
            .add("c", Parameter::of("c"))
    };
    let op = substitute_named_parameters("xxx :a :b :c", &indexed(), src()).unwrap();
    assert_eq!(op.to_query(), "xxx $1 $2 $3");
    let op2 = substitute_named_parameters(
        "xxx :a :b :c",
        &BindMarkersFactory::named("@", "P", 8),
        src(),
    )
    .unwrap();
    assert_eq!(op2.to_query(), "xxx @P0a @P1b @P2c");
}

fn walter_flynn() -> MapBindParameterSource {
    MapBindParameterSource::new().add(
        "a",
        Parameter::tuples(vec![
            vec!["Walter".into(), "Heisenberg".into()],
            vec!["Walt Jr.".into(), "Flynn".into()],
        ]),
    )
}

#[test]
fn named_parameter_utils_tests__substitute_object_array() {
    let op = substitute_named_parameters("xxx :a", &indexed(), walter_flynn()).unwrap();
    assert_eq!(op.to_query(), "xxx ($1, $2), ($3, $4)");
}

#[test]
fn named_parameter_utils_tests__should_bind_object_array() {
    let op = substitute_named_parameters("xxx :a", &indexed(), walter_flynn()).unwrap();
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 4);
    assert_eq!(t.bindings[&0], Parameter::of("Walter"));
    assert_eq!(t.bindings[&1], Parameter::of("Heisenberg"));
    assert_eq!(t.bindings[&2], Parameter::of("Walt Jr."));
    assert_eq!(t.bindings[&3], Parameter::of("Flynn"));
}

#[test]
fn named_parameter_utils_tests__parse_sql_containing_comments() {
    let sql1 = "/*+ HINT */ xxx /* comment ? */ :a yyyy :b :c :a zzzzz -- :xx XX\n";
    let p1 = parse_sql_statement(sql1).unwrap();
    assert_eq!(
        expand_parsed(&p1),
        "/*+ HINT */ xxx /* comment ? */ $1 yyyy $2 $3 $1 zzzzz -- :xx XX\n"
    );
    let sql2 = "/*+ HINT */ xxx /* comment ? */ :a yyyy :b :c :a zzzzz -- :xx XX";
    let p2 = parse_sql_statement(sql2).unwrap();
    assert_eq!(
        expand_parsed(&p2),
        "/*+ HINT */ xxx /* comment ? */ $1 yyyy $2 $3 $1 zzzzz -- :xx XX"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_casting() {
    let sql =
        "select 'first name' from artists where id = :id and birth_date=:birthDate::timestamp";
    let op = substitute_named_parameters(sql, &indexed(), MapBindParameterSource::new()).unwrap();
    assert_eq!(
        op.to_query(),
        "select 'first name' from artists where id = $1 and birth_date=$2::timestamp"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_contained_operator() {
    let sql = "select 'first name' from artists where info->'stat'->'albums' = ?? :album and '[\"1\",\"2\",\"3\"]'::jsonb ?? '4'";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 1);
    assert_eq!(
        expand_parsed(&p),
        "select 'first name' from artists where info->'stat'->'albums' = ?? $1 and '[\"1\",\"2\",\"3\"]'::jsonb ?? '4'"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_any_array_strings_exists_operator()
 {
    let sql = "select '[\"3\", \"11\"]'::jsonb ?| '{1,3,11,12,17}'::text[]";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 0);
    assert_eq!(expand_parsed(&p), sql);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_all_array_strings_exists_operator()
 {
    let sql =
        "select '[\"3\", \"11\"]'::jsonb ?& '{1,3,11,12,17}'::text[] AND :album = 'Back in Black'";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 1);
    assert_eq!(
        expand_parsed(&p),
        "select '[\"3\", \"11\"]'::jsonb ?& '{1,3,11,12,17}'::text[] AND $1 = 'Back in Black'"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_escaped_colon() {
    let sql = "select '0\\:0' as a, foo from bar where baz < DATE(:p1 23\\:59\\:59) and baz = :p2";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(names(&p), ["p1", "p2"]);
    assert_eq!(
        expand_parsed(&p),
        "select '0\\:0' as a, foo from bar where baz < DATE($1 23:59:59) and baz = $2"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_bracket_delimited_parameter_names() {
    let p = parse_sql_statement("select foo from bar where baz = b:{p1}:{p2}z").unwrap();
    assert_eq!(names(&p), ["p1", "p2"]);
    assert_eq!(expand_parsed(&p), "select foo from bar where baz = b$1$2z");
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_empty_brackets_or_brackets_in_quotes() {
    let sql = "select foo from bar where baz = b:{}z";
    let p = parse_sql_statement(sql).unwrap();
    assert!(p.parameter_names().is_empty());
    assert_eq!(expand_parsed(&p), sql);

    let sql2 = "select foo from bar where baz = 'b:{p1}z'";
    let p2 = parse_sql_statement(sql2).unwrap();
    assert!(p2.parameter_names().is_empty());
    assert_eq!(expand_parsed(&p2), sql2);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_single_letter_in_brackets() {
    let p = parse_sql_statement("select foo from bar where baz = b:{p}z").unwrap();
    assert_eq!(names(&p), ["p"]);
    assert_eq!(expand_parsed(&p), "select foo from bar where baz = b$1z");
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_logical_and() {
    let sql = "xxx & yyyy";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(expand_parsed(&p), sql);
}

#[test]
fn named_parameter_utils_tests__substitute_named_parameters_with_logical_and() {
    assert_eq!(expand("xxx & yyyy"), "xxx & yyyy");
}

#[test]
fn named_parameter_utils_tests__variable_assignment_operator() {
    assert_eq!(expand("x := 1"), "x := 1");
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_parameters_inside_quotes_and_comments() {
    for sql in [
        "SELECT ':foo'':doo', :xxx FROM DUAL",
        "SELECT /*:doo*/':foo', :xxx FROM DUAL",
        "SELECT ':foo'/*:doo*/, :xxx FROM DUAL",
        "SELECT \":foo\"\":doo\", :xxx FROM DUAL",
        "SELECT `:foo``:doo`, :xxx FROM DUAL",
    ] {
        let p = parse_sql_statement(sql).unwrap();
        assert_eq!(p.total_parameter_count(), 1, "{sql}");
        assert_eq!(names(&p), ["xxx"], "{sql}");
    }
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_square_bracket() {
    let p = parse_sql_statement("SELECT ARRAY[:ext]").unwrap();
    assert_eq!(p.named_parameter_count(), 1);
    assert_eq!(names(&p), ["ext"]);
    assert_eq!(expand_parsed(&p), "SELECT ARRAY[$1]");
}

#[test]
fn named_parameter_utils_tests__param_name_with_nested_square_brackets() {
    let sql = "insert into GeneratedAlways (id, first_name, last_name) values \
               (:records[0].id, :records[0].firstName, :records[0].lastName), \
               (:records[1].id, :records[1].firstName, :records[1].lastName)";
    let p = parse_sql_statement(sql).unwrap();
    let mut got = names(&p);
    got.sort();
    let mut want = vec![
        "records[0].id",
        "records[0].firstName",
        "records[0].lastName",
        "records[1].id",
        "records[1].firstName",
        "records[1].lastName",
    ];
    want.sort();
    assert_eq!(got, want);
}

#[test]
fn named_parameter_utils_tests__named_param_map_reference() {
    let p = parse_sql_statement("insert into foos (id) values (:headers[id])").unwrap();
    assert_eq!(p.named_parameter_count(), 1);
    assert_eq!(names(&p), ["headers[id]"]);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_backticks() {
    let p = parse_sql_statement("select * from `tb&user` where id = :id").unwrap();
    assert_eq!(names(&p), ["id"]);
    assert_eq!(expand_parsed(&p), "select * from `tb&user` where id = $1");
}

#[test]
fn named_parameter_utils_tests__should_allow_parsing_multiple_use_of_parameter() {
    let p = parse_sql_statement("SELECT * FROM person where name = :id or lastname = :id").unwrap();
    assert_eq!(p.total_parameter_count(), 2);
    assert_eq!(p.named_parameter_count(), 1);
    assert_eq!(names(&p), ["id", "id"]);
}

const TWICE: &str = "SELECT * FROM person where name = :id or lastname = :id";

#[test]
fn named_parameter_utils_tests__multiple_equal_parameter_references_binds_value_once() {
    let src = MapBindParameterSource::new().add("id", Parameter::of("foo"));
    let op = substitute_named_parameters(TWICE, &indexed(), src).unwrap();
    assert_eq!(
        op.to_query(),
        "SELECT * FROM person where name = $1 or lastname = $1"
    );
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 1);
    assert_eq!(t.bindings[&0], Parameter::of("foo"));
}

#[test]
fn named_parameter_utils_tests__multiple_equal_collection_parameter_references_for_indexed_markers_binds_values_once()
 {
    let sql = "SELECT * FROM person where name IN (:ids) or lastname IN (:ids)";
    let src = MapBindParameterSource::new().add("ids", Parameter::list(["foo", "bar", "baz"]));
    let op = substitute_named_parameters(sql, &indexed(), src).unwrap();
    assert_eq!(
        op.to_query(),
        "SELECT * FROM person where name IN ($1, $2, $3) or lastname IN ($1, $2, $3)"
    );
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 3);
    assert_eq!(t.bindings[&0], Parameter::of("foo"));
    assert_eq!(t.bindings[&1], Parameter::of("bar"));
    assert_eq!(t.bindings[&2], Parameter::of("baz"));
}

#[test]
fn named_parameter_utils_tests__multiple_equal_collection_parameter_references_for_anonymous_markers_binds_values_twice()
 {
    let sql =
        "SELECT * FROM fund_info WHERE fund_code IN (:fundCodes) OR fund_code IN (:fundCodes)";
    let src =
        MapBindParameterSource::new().add("fundCodes", Parameter::list(["foo", "bar", "baz"]));
    let op = substitute_named_parameters(sql, &anonymous(), src).unwrap();
    assert_eq!(
        op.to_query(),
        "SELECT * FROM fund_info WHERE fund_code IN (?, ?, ?) OR fund_code IN (?, ?, ?)"
    );
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 6);
    for (i, v) in ["foo", "bar", "baz", "foo", "bar", "baz"]
        .iter()
        .enumerate()
    {
        assert_eq!(t.bindings[&i], Parameter::of(*v));
    }
}

#[test]
fn named_parameter_utils_tests__multiple_equal_parameter_references_for_anonymous_markers_binds_value_twice()
 {
    let src = MapBindParameterSource::new().add("id", Parameter::of("foo"));
    let op = substitute_named_parameters(TWICE, &anonymous(), src).unwrap();
    assert_eq!(
        op.to_query(),
        "SELECT * FROM person where name = ? or lastname = ?"
    );
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 2);
    assert_eq!(t.bindings[&0], Parameter::of("foo"));
    assert_eq!(t.bindings[&1], Parameter::of("foo"));
}

#[test]
fn named_parameter_utils_tests__multiple_equal_parameter_references_binds_null_once() {
    let src = MapBindParameterSource::new().add("id", Parameter::null::<String>());
    let op = substitute_named_parameters(TWICE, &indexed(), src).unwrap();
    assert_eq!(
        op.to_query(),
        "SELECT * FROM person where name = $1 or lastname = $1"
    );
    let mut t = Tracking::default();
    op.bind_to(&mut t).unwrap();
    assert_eq!(t.bindings.len(), 1);
    assert_eq!(t.bindings[&0], Parameter::null::<String>());
}
