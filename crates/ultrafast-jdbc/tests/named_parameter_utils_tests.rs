#![allow(non_snake_case)]
//! Ports of Spring's `NamedParameterUtilsTests`, `SQLStateSQLExceptionTranslatorTests` and
//! `KeyHolderTests` (spring-jdbc). No database needed.

use ultrafast_jdbc::named::{
    build_sql_parameter_list, build_sql_type_array, build_value_array, build_value_array_sql,
    parse_sql_statement, substitute_named_parameters, substitute_named_parameters_sql,
    to_postgres_placeholders,
};
use ultrafast_jdbc::translate::{SqlError, SqlExceptionTranslator, SqlStateSqlExceptionTranslator};
use ultrafast_jdbc::{ColumnMap, DataAccessError, KeyHolder, MapSqlParameterSource, SqlValue};

fn subst(sql: &str) -> String {
    substitute_named_parameters(&parse_sql_statement(sql).unwrap(), None)
}

fn names(sql: &str) -> Vec<String> {
    parse_sql_statement(sql).unwrap().parameter_names().to_vec()
}

fn abc() -> MapSqlParameterSource {
    MapSqlParameterSource::new()
        .add_value("a", "a")
        .add_value("b", "b")
        .add_value("c", "c")
}

// ----------------------------------------------------------------- NamedParameterUtilsTests

#[test]
fn named_parameter_utils_tests__parse_sql() {
    let p = parse_sql_statement("xxx :a yyyy :b :c :a zzzzz").unwrap();
    assert_eq!(
        substitute_named_parameters(&p, None),
        "xxx ? yyyy ? ? ? zzzzz"
    );
    assert_eq!(p.parameter_names(), ["a", "b", "c", "a"]);
    assert_eq!(p.total_parameter_count(), 4);
    assert_eq!(p.named_parameter_count(), 3);

    let p2 = parse_sql_statement("xxx &a yyyy ? zzzzz").unwrap();
    assert_eq!(substitute_named_parameters(&p2, None), "xxx ? yyyy ? zzzzz");
    assert_eq!(p2.parameter_names(), ["a"]);
    assert_eq!(p2.total_parameter_count(), 2);
    assert_eq!(p2.named_parameter_count(), 1);

    let p3 = parse_sql_statement("xxx &ä+:ö\t:ü%10 yyyy ? zzzzz").unwrap();
    assert_eq!(p3.parameter_names(), ["ä", "ö", "ü"]);
}

#[test]
fn named_parameter_utils_tests__substitute_named_parameters() {
    let src = abc();
    assert_eq!(
        substitute_named_parameters_sql("xxx :a :b :c", &src).unwrap(),
        "xxx ? ? ?"
    );
    assert_eq!(
        substitute_named_parameters_sql("xxx :a :b :c xx :a :a", &src).unwrap(),
        "xxx ? ? ? xx ? ?"
    );
}

#[test]
fn named_parameter_utils_tests__convert_param_map_to_array() {
    let src = abc();
    assert_eq!(
        build_value_array_sql("xxx :a :b :c", &src).unwrap().len(),
        3
    );
    assert_eq!(
        build_value_array_sql("xxx :a :b :c xx :a :b", &src)
            .unwrap()
            .len(),
        5
    );
    assert_eq!(
        build_value_array_sql("xxx :a :a :a xx :a :a", &src)
            .unwrap()
            .len(),
        5
    );
    assert_eq!(
        build_value_array_sql("xxx :a :b :c xx :a :b", &src).unwrap()[4],
        SqlValue::from("b")
    );
    let e = build_value_array_sql("xxx :a :b ?", &src).unwrap_err();
    assert!(
        e.is_a("InvalidDataAccessApiUsageException"),
        "mixed named and ? placeholders"
    );
}

#[test]
fn named_parameter_utils_tests__convert_type_map_to_array() {
    let src = MapSqlParameterSource::new()
        .add_typed_value("a", "a", 1)
        .add_typed_value("b", "b", 2)
        .add_typed_value("c", "c", 3);
    let arr = |s: &str| build_sql_type_array(&parse_sql_statement(s).unwrap(), &src);
    assert_eq!(arr("xxx :a :b :c").len(), 3);
    assert_eq!(arr("xxx :a :b :c xx :a :b").len(), 5);
    assert_eq!(arr("xxx :a :a :a xx :a :a").len(), 5);
    assert_eq!(arr("xxx :a :b :c xx :a :b")[4], 2);
}

#[test]
fn named_parameter_utils_tests__convert_type_map_to_sql_parameter_list() {
    let src = MapSqlParameterSource::new()
        .add_typed_value("a", "a", 1)
        .add_typed_value("b", "b", 2)
        .add_typed_value_named("c", "c", 3, "SQL_TYPE");
    let list = |s: &str| build_sql_parameter_list(&parse_sql_statement(s).unwrap(), &src);
    assert_eq!(list("xxx :a :b :c").len(), 3);
    assert_eq!(list("xxx :a :b :c xx :a :b").len(), 5);
    assert_eq!(list("xxx :a :a :a xx :a :a").len(), 5);
    assert_eq!(list("xxx :a :b :c xx :a :b")[4].sql_type, 2);
    assert_eq!(
        list("xxx :a :b :c")[2].type_name.as_deref(),
        Some("SQL_TYPE")
    );
}

#[test]
fn named_parameter_utils_tests__build_value_array_with_missing_parameter_value() {
    let e = build_value_array_sql(
        "select count(0) from foo where id = :id",
        &MapSqlParameterSource::new(),
    )
    .unwrap_err();
    assert!(e.is_a("InvalidDataAccessApiUsageException"));
}

#[test]
fn named_parameter_utils_tests__substitute_named_parameters_with_string_containing_quotes() {
    let expected = "select 'first name' from artists where id = ? and quote = 'exsqueeze me?'";
    let sql = "select 'first name' from artists where id = :id and quote = 'exsqueeze me?'";
    assert_eq!(
        substitute_named_parameters_sql(sql, &MapSqlParameterSource::new()).unwrap(),
        expected
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_string_containing_quotes() {
    let expected = "select 'first name' from artists where id = ? and quote = 'exsqueeze me?'";
    let sql = "select 'first name' from artists where id = :id and quote = 'exsqueeze me?'";
    assert_eq!(subst(sql), expected);
}

#[test]
fn named_parameter_utils_tests__parse_sql_containing_comments() {
    let sql1 = "/*+ HINT */ xxx /* comment ? */ :a yyyy :b :c :a zzzzz -- :xx XX\n";
    let p1 = parse_sql_statement(sql1).unwrap();
    assert_eq!(
        substitute_named_parameters(&p1, None),
        "/*+ HINT */ xxx /* comment ? */ ? yyyy ? ? ? zzzzz -- :xx XX\n"
    );
    let params = build_value_array(&p1, &abc()).unwrap();
    assert_eq!(
        params,
        vec![SqlValue::from("a"), "b".into(), "c".into(), "a".into()]
    );

    let sql2 = "/*+ HINT */ xxx /* comment ? */ :a yyyy :b :c :a zzzzz -- :xx XX";
    assert_eq!(
        subst(sql2),
        "/*+ HINT */ xxx /* comment ? */ ? yyyy ? ? ? zzzzz -- :xx XX"
    );
    let sql3 = "/*+ HINT */ xxx /* comment ? */ :a yyyy :b :c :a zzzzz /* :xx XX*";
    assert_eq!(
        subst(sql3),
        "/*+ HINT */ xxx /* comment ? */ ? yyyy ? ? ? zzzzz /* :xx XX*"
    );
    let sql4 = "/*+ HINT */ xxx /* comment :a ? */ :a yyyy :b :c :a zzzzz /* :xx XX*";
    let src = MapSqlParameterSource::new().add_value("a", "0");
    assert_eq!(
        substitute_named_parameters(&parse_sql_statement(sql4).unwrap(), Some(&src)),
        "/*+ HINT */ xxx /* comment :a ? */ ? yyyy ? ? ? zzzzz /* :xx XX*"
    );
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_casting() {
    let expected = "select 'first name' from artists where id = ? and birth_date=?::timestamp";
    let sql =
        "select 'first name' from artists where id = :id and birth_date=:birthDate::timestamp";
    assert_eq!(subst(sql), expected);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_contained_operator() {
    let expected = "select 'first name' from artists where info->'stat'->'albums' = ?? ? and '[\"1\",\"2\",\"3\"]'::jsonb ?? '4'";
    let sql = "select 'first name' from artists where info->'stat'->'albums' = ?? :album and '[\"1\",\"2\",\"3\"]'::jsonb ?? '4'";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 1);
    assert_eq!(substitute_named_parameters(&p, None), expected);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_any_array_strings_exists_operator()
 {
    let sql = "select '[\"3\", \"11\"]'::jsonb ?| '{1,3,11,12,17}'::text[]";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 0);
    assert_eq!(substitute_named_parameters(&p, None), sql);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_postgres_all_array_strings_exists_operator()
 {
    let expected =
        "select '[\"3\", \"11\"]'::jsonb ?& '{1,3,11,12,17}'::text[] AND ? = 'Back in Black'";
    let sql =
        "select '[\"3\", \"11\"]'::jsonb ?& '{1,3,11,12,17}'::text[] AND :album = 'Back in Black'";
    let p = parse_sql_statement(sql).unwrap();
    assert_eq!(p.total_parameter_count(), 1);
    assert_eq!(substitute_named_parameters(&p, None), expected);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_escaped_colon() {
    let expected = "select '0\\:0' as a, foo from bar where baz < DATE(? 23:59:59) and baz = ?";
    let sql = "select '0\\:0' as a, foo from bar where baz < DATE(:p1 23\\:59\\:59) and baz = :p2";
    assert_eq!(names(sql), ["p1", "p2"]);
    assert_eq!(subst(sql), expected);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_bracket_delimited_parameter_names() {
    let sql = "select foo from bar where baz = b:{p1}:{p2}z";
    assert_eq!(names(sql), ["p1", "p2"]);
    assert_eq!(subst(sql), "select foo from bar where baz = b??z");
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_empty_brackets_or_brackets_in_quotes() {
    let sql = "select foo from bar where baz = b:{}z";
    assert!(names(sql).is_empty());
    assert_eq!(subst(sql), sql);
    let sql2 = "select foo from bar where baz = 'b:{p1}z'";
    assert!(names(sql2).is_empty());
    assert_eq!(subst(sql2), sql2);
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_single_letter_in_brackets() {
    let sql = "select foo from bar where baz = b:{p}z";
    assert_eq!(names(sql), ["p"]);
    assert_eq!(subst(sql), "select foo from bar where baz = b?z");
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_logical_and() {
    assert_eq!(subst("xxx & yyyy"), "xxx & yyyy");
}

#[test]
fn named_parameter_utils_tests__substitute_named_parameters_with_logical_and() {
    assert_eq!(
        substitute_named_parameters_sql("xxx & yyyy", &MapSqlParameterSource::new()).unwrap(),
        "xxx & yyyy"
    );
}

#[test]
fn named_parameter_utils_tests__variable_assignment_operator() {
    assert_eq!(
        substitute_named_parameters_sql("x := 1", &MapSqlParameterSource::new()).unwrap(),
        "x := 1"
    );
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
        assert_eq!(p.parameter_names(), ["xxx"], "{sql}");
    }
}

#[test]
fn named_parameter_utils_tests__parse_sql_statement_with_square_bracket() {
    let p = parse_sql_statement("SELECT ARRAY[:ext]").unwrap();
    assert_eq!(p.named_parameter_count(), 1);
    assert_eq!(p.parameter_names(), ["ext"]);
    assert_eq!(substitute_named_parameters(&p, None), "SELECT ARRAY[?]");
}

#[test]
fn named_parameter_utils_tests__param_name_with_nested_square_brackets() {
    let sql = "insert into GeneratedAlways (id, first_name, last_name) values \
               (:records[0].id, :records[0].firstName, :records[0].lastName), \
               (:records[1].id, :records[1].firstName, :records[1].lastName)";
    let mut got = names(sql);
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
fn named_parameter_utils_tests__parse_sql_statement_with_backticks() {
    let sql = "select * from `tb&user` where id = :id";
    assert_eq!(names(sql), ["id"]);
    assert_eq!(subst(sql), "select * from `tb&user` where id = ?");
}

#[test]
fn postgres_placeholders_are_numbered_outside_quotes_and_operators() {
    assert_eq!(
        to_postgres_placeholders("select '?' , ? , x ?? 'k', ? -- ?\n"),
        "select '?' , $1 , x ? 'k', $2 -- ?\n"
    );
}

#[test]
fn list_parameters_expand_for_in_clauses() {
    let src = MapSqlParameterSource::new().add_list("ids", [1, 2, 3]);
    let p = parse_sql_statement("select * from t where id in (:ids)").unwrap();
    assert_eq!(
        substitute_named_parameters(&p, Some(&src)),
        "select * from t where id in (?, ?, ?)"
    );
    assert_eq!(build_value_array(&p, &src).unwrap().len(), 3);
}

// ---------------------------------------------------------- SQLStateSQLExceptionTranslatorTests

fn translate(state: Option<&str>, code: i32) -> Option<DataAccessError> {
    SqlStateSqlExceptionTranslator.translate("", Some(""), &SqlError::new("", state, code))
}

fn assert_translation(state: Option<&str>, code: i32, expected: Option<&str>) {
    let got = translate(state, code);
    match (expected, got) {
        (None, None) => {}
        (Some(e), Some(g)) => assert_eq!(g.spring_name(), e, "SQLSTATE {state:?}/{code}"),
        (e, g) => panic!("SQLSTATE {state:?}/{code}: expected {e:?}, got {g:?}"),
    }
}

macro_rules! sqlstate_tests {
    ($($name:ident: $state:expr, $code:expr => $exp:expr;)*) => {$(
        #[test]
        fn $name() {
            assert_translation($state, $code, $exp);
        }
    )*};
}

sqlstate_tests! {
    s_q_l_state_s_q_l_exception_translator_tests__translate_bad_sql_grammar: Some("07"), 0 => Some("BadSqlGrammarException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_data_integrity_violation: Some("23"), 0 => Some("DataIntegrityViolationException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key: Some("23505"), 0 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_oracle: Some("23000"), 1 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_my_s_q_l: Some("23000"), 1062 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_m_s_s_q_l1: Some("23000"), 2601 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_m_s_s_q_l2: Some("23000"), 2627 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_sap_hana: Some("23000"), 301 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_informix1: Some("23000"), -239 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_duplicate_key_informix2: Some("23000"), -268 => Some("DuplicateKeyException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_data_access_resource_failure: Some("53"), 0 => Some("DataAccessResourceFailureException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_transient_data_access_resource_failure: Some("S1"), 0 => Some("TransientDataAccessResourceException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_pessimistic_locking_failure: Some("40"), 0 => Some("PessimisticLockingFailureException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_cannot_acquire_lock: Some("40001"), 0 => Some("CannotAcquireLockException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_query_timeout: Some("57014"), 0 => Some("QueryTimeoutException");
    s_q_l_state_s_q_l_exception_translator_tests__translate_uncategorized: Some("00000000"), 0 => None;
    s_q_l_state_s_q_l_exception_translator_tests__invalid_sql_state_code: Some("NO SUCH CODE"), 0 => None;
}

fn batch(state: Option<&str>, nested: SqlError) -> SqlError {
    SqlError {
        sql_state: state.map(str::to_string),
        batch: true,
        next: Some(Box::new(nested)),
        ..Default::default()
    }
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_within_qualified_batch() {
    let e = batch(Some("JZ"), SqlError::new("", Some("23505"), 0));
    let t = SqlStateSqlExceptionTranslator
        .translate("", Some(""), &e)
        .unwrap();
    assert_eq!(t.spring_name(), "DuplicateKeyException");
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__translate_within_unqualified_batch() {
    let e = batch(None, SqlError::new("", Some("23505"), 0));
    let t = SqlStateSqlExceptionTranslator
        .translate("", Some(""), &e)
        .unwrap();
    assert_eq!(t.spring_name(), "DuplicateKeyException");
}

#[test]
fn s_q_l_state_s_q_l_exception_translator_tests__malformed_sql_state_codes() {
    assert_translation(None, 0, None);
    assert_translation(Some(""), 0, None);
    assert_translation(Some("I"), 0, None);
}

// ------------------------------------------------------------------------- KeyHolderTests

#[test]
fn key_holder_tests__get_key_for_single_numeric_key() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut().push(ColumnMap::from_pairs([("key", 1)]));
    assert_eq!(kh.key().unwrap(), Some(1));
}

#[test]
fn key_holder_tests__get_key_for_single_non_numeric_key() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut()
        .push(ColumnMap::from_pairs([("key", "ABC")]));
    let e = kh.key().unwrap_err();
    assert!(e.is_a("DataRetrievalFailureException"));
    assert_eq!(
        e.message(),
        "The generated key type is not supported. Unable to cast [java.lang.String] to [java.lang.Number]."
    );
}

#[test]
fn key_holder_tests__get_key_with_no_keys_in_map() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut().push(ColumnMap::default());
    let e = kh.key().unwrap_err();
    assert!(e.is_a("DataRetrievalFailureException"));
    assert!(
        e.message()
            .starts_with("Unable to retrieve the generated key.")
    );
}

#[test]
fn key_holder_tests__get_key_with_multiple_keys_in_map() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut()
        .push(ColumnMap::from_pairs([("key", 1), ("seq", 2)]));
    assert_eq!(kh.keys().unwrap().unwrap().len(), 2);
    let e = kh.key().unwrap_err();
    assert!(e.is_a("InvalidDataAccessApiUsageException"));
    assert!(
        e.message()
            .starts_with("The getKey method should only be used when a single key is returned.")
    );
}

#[test]
fn key_holder_tests__get_key_as_string_for_single_key() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut()
        .push(ColumnMap::from_pairs([("key", "ABC")]));
    assert_eq!(kh.key_as::<String>().unwrap().as_deref(), Some("ABC"));
}

#[test]
fn key_holder_tests__get_key_as_wrong_type() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut()
        .push(ColumnMap::from_pairs([("key", "ABC")]));
    let e = kh.key_as::<i32>().unwrap_err();
    assert_eq!(
        e.message(),
        "The generated key type is not supported. Unable to cast [java.lang.String] to [java.lang.Integer]."
    );
}

#[test]
fn key_holder_tests__get_key_as_integer_with_null_value() {
    let mut kh = KeyHolder::new();
    kh.key_list_mut()
        .push(ColumnMap::from_pairs([("key", SqlValue::Null)]));
    let e = kh.key_as::<i32>().unwrap_err();
    assert_eq!(
        e.message(),
        "The generated key type is not supported. Unable to cast [null] to [java.lang.Integer]."
    );
}

#[test]
fn key_holder_tests__get_keys_with_multiple_key_rows() {
    let mut kh = KeyHolder::new();
    let m = ColumnMap::from_pairs([("key", 1), ("seq", 2)]);
    kh.key_list_mut().push(m.clone());
    kh.key_list_mut().push(m);
    assert_eq!(kh.key_list().len(), 2);
    let e = kh.keys().unwrap_err();
    assert!(e.message().starts_with(
        "The getKeys method should only be used when keys for a single row are returned."
    ));
}
