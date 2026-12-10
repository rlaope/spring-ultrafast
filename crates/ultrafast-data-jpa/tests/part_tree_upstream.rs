//! Ports from Spring Data Commons 4.2.0 PartTreeUnitTests.
use ultrafast_data_jpa::part_tree::{Direction, IgnoreCase, Kind, Operator, Order, Part, PartTree};

const USER: &[&str] = &[
    "firstname",
    "lastname",
    "birthday",
    "active",
    "friends",
    "empty",
    "location",
];

fn part(property: &str, operator: Operator, ignore_case: IgnoreCase) -> Part {
    Part {
        property: property.into(),
        operator,
        ignore_case,
    }
}

fn simple(property: &str) -> Part {
    part(property, Operator::Equals, IgnoreCase::Never)
}

fn order(property: &str, direction: Direction) -> Order {
    Order {
        property: property.into(),
        direction,
    }
}

fn user(method: &str) -> PartTree {
    PartTree::parse(method, USER).unwrap()
}

#[test]
fn parses_simple_property_correctly() {
    assert_eq!(user("firstname").groups, [vec![simple("firstname")]]);
}

#[test]
fn parses_and_properties_correctly() {
    let tree = user("firstnameAndLastname");
    assert_eq!(tree.groups, [vec![simple("firstname"), simple("lastname")]]);
    assert!(tree.sort.is_empty());
}

#[test]
fn parses_or_properties_correctly() {
    let tree = user("firstnameOrLastname");
    assert_eq!(
        tree.groups,
        [vec![simple("firstname")], vec![simple("lastname")]]
    );
    assert!(tree.sort.is_empty());
}

#[test]
fn has_sort_if_order_by_is_given() {
    assert_eq!(
        user("firstnameOrderByLastnameDesc").sort,
        [order("lastname", Direction::Desc)]
    );
}

#[test]
fn has_sort_if_order_by_is_given_with_all_ignore_case() {
    for method in [
        "firstnameOrderByLastnameDescAllIgnoreCase",
        "firstnameOrderByLastnameDescAllIgnoringCase",
        "firstnameAllIgnoreCaseOrderByLastnameDesc",
    ] {
        assert_eq!(user(method).sort, [order("lastname", Direction::Desc)]);
    }
}

#[test]
fn detects_distinct_correctly() {
    for prefix in [
        "find", "read", "get", "query", "search", "stream", "count", "delete", "remove", "exists",
    ] {
        for (suffix, distinct) in [
            ("DistinctByLastname", true),
            ("UsersDistinctByLastname", true),
            ("DistinctUsersByLastname", true),
            ("UsersByLastname", false),
            ("ByLastname", false),
        ] {
            assert_eq!(user(&format!("{prefix}{suffix}")).distinct, distinct);
        }
        let tree = user(&format!("{prefix}ByLastnameOrderByFirstnameDesc"));
        assert!(!tree.distinct);
        assert_eq!(tree.sort, [order("firstname", Direction::Desc)]);
    }
}

fn assert_type(
    sources: &[&str],
    operator: Operator,
    property: &str,
    arity: usize,
    parameter_required: bool,
) {
    for method in sources {
        let tree = user(method);
        assert_eq!(
            tree.groups,
            [vec![part(property, operator, IgnoreCase::Never)]],
            "{method}"
        );
        let actual_arity = tree.groups[0][0].operator.argument_count();
        assert_eq!(actual_arity, arity, "{method}");
        // Part.isParameterRequired() is the predicate on getNumberOfArguments().
        assert_eq!(actual_arity > 0, parameter_required, "{method}");
    }
}

// Each invocation carries the complete input set and assertions of one upstream test.
macro_rules! keyword_test {
    ($name:ident, $op:ident, $property:literal, $arity:literal, $required:literal, [$($method:literal),+]) => {
        #[test]
        fn $name() {
            assert_type(&[$($method),+], Operator::$op, $property, $arity, $required);
        }
    };
}

keyword_test!(
    parses_near_correctly,
    Near,
    "location",
    1,
    true,
    ["locationNear"]
);
keyword_test!(
    parses_less_than_equal_correctly,
    LessThanEqual,
    "lastname",
    1,
    true,
    ["lastnameLessThanEqual", "lastnameIsLessThanEqual"]
);
keyword_test!(
    parses_greater_than_equal_correctly,
    GreaterThanEqual,
    "lastname",
    1,
    true,
    ["lastnameGreaterThanEqual", "lastnameIsGreaterThanEqual"]
);
keyword_test!(
    parses_exists_keyword_correctly,
    Exists,
    "lastname",
    0,
    false,
    ["lastnameExists"]
);
keyword_test!(
    parses_regex_keyword_correctly,
    Regex,
    "lastname",
    1,
    true,
    ["lastnameRegex", "lastnameMatchesRegex", "lastnameMatches"]
);
keyword_test!(
    parses_true_keyword_correctly,
    True,
    "active",
    0,
    false,
    ["activeTrue", "activeIsTrue"]
);
keyword_test!(
    parses_false_keyword_correctly,
    False,
    "active",
    0,
    false,
    ["activeFalse", "activeIsFalse"]
);
keyword_test!(
    parses_starting_with_keyword_correctly,
    StartingWith,
    "firstname",
    1,
    true,
    [
        "firstnameStartsWith",
        "firstnameStartingWith",
        "firstnameIsStartingWith"
    ]
);
keyword_test!(
    parses_ending_with_keyword_correctly,
    EndingWith,
    "firstname",
    1,
    true,
    [
        "firstnameEndsWith",
        "firstnameEndingWith",
        "firstnameIsEndingWith"
    ]
);
keyword_test!(
    parses_containing_keyword_correctly,
    Containing,
    "firstname",
    1,
    true,
    [
        "firstnameIsContaining",
        "firstnameContains",
        "firstnameContaining"
    ]
);
keyword_test!(
    parses_after_keyword_correctly,
    After,
    "birthday",
    1,
    true,
    ["birthdayAfter", "birthdayIsAfter"]
);
keyword_test!(
    parses_before_keyword_correctly,
    Before,
    "birthday",
    1,
    true,
    ["birthdayBefore", "birthdayIsBefore"]
);
keyword_test!(
    parses_like_keyword_correctly,
    Like,
    "active",
    1,
    true,
    ["activeLike", "activeIsLike"]
);
keyword_test!(
    parses_not_like_keyword_correctly,
    NotLike,
    "active",
    1,
    true,
    ["activeNotLike", "activeIsNotLike"]
);
keyword_test!(
    parses_is_not_containing_correctly,
    NotContaining,
    "firstname",
    1,
    true,
    [
        "firstnameIsNotContaining",
        "firstnameNotContaining",
        "firstnameNotContains"
    ]
);
keyword_test!(
    parses_empty_keyword_correctly,
    IsEmpty,
    "friends",
    0,
    false,
    ["friendsIsEmpty", "friendsEmpty"]
);
keyword_test!(
    parses_not_empty_keyword_correctly,
    IsNotEmpty,
    "friends",
    0,
    false,
    ["friendsIsNotEmpty", "friendsNotEmpty"]
);

#[test]
fn parses_empty_as_property_if_different_keyword_is_used() {
    assert_type(&["emptyIsTrue"], Operator::True, "empty", 0, false);
    assert_type(&["emptyIs"], Operator::Equals, "empty", 1, true);
}

#[test]
fn parses_containing_correctly() {
    let tree = PartTree::parse(
        "findAllByLegalNameContainingOrCommonNameContainingAllIgnoringCase",
        &["legalName", "commonName"],
    )
    .unwrap();
    assert_eq!(
        tree.groups,
        [
            vec![part(
                "legalName",
                Operator::Containing,
                IgnoreCase::WhenPossible
            )],
            vec![part(
                "commonName",
                Operator::Containing,
                IgnoreCase::WhenPossible
            )],
        ]
    );
}

#[test]
fn builds_part_tree_for_not_containing_correctly() {
    let tree = PartTree::parse(
        "findAllByLegalNameNotContaining",
        &["legalName", "commonName"],
    )
    .unwrap();
    assert_eq!(
        tree.groups,
        [vec![part(
            "legalName",
            Operator::NotContaining,
            IgnoreCase::Never
        )]]
    );
}

#[test]
fn parses_special_characters_correctly() {
    let tree = PartTree::parse("findByØreAndÅrOrderByÅrAsc", &["øre", "år"]).unwrap();
    assert_eq!(tree.groups, [vec![simple("øre"), simple("år")]]);
    assert_eq!(
        tree.sort
            .iter()
            .find(|item| item.property == "år")
            .unwrap()
            .direction,
        Direction::Asc
    );
}

#[test]
fn detects_specific_ignore_case() {
    assert_eq!(
        user("findByFirstnameIgnoreCaseAndLastname").groups,
        [vec![
            part("firstname", Operator::Equals, IgnoreCase::Always),
            simple("lastname"),
        ]]
    );
}

#[test]
fn detects_specific_ignoring_case() {
    assert_eq!(
        user("findByFirstnameIgnoringCaseAndLastname").groups,
        [vec![
            part("firstname", Operator::Equals, IgnoreCase::Always),
            simple("lastname"),
        ]]
    );
}

#[test]
fn identifies_simple_count_by_correctly() {
    assert_eq!(user("countByLastname").kind, Kind::Count);
}

#[test]
fn identifies_simple_exists_by_correctly() {
    assert_eq!(user("existsByLastname").kind, Kind::Exists);
}

#[test]
fn identifies_count_and_distinct_by_correctly() {
    let tree = user("countDistinctUserByLastname");
    assert_eq!(tree.kind, Kind::Count);
    assert!(tree.distinct);
}

#[test]
fn builds_part_tree_from_empty_predicate_correctly() {
    let tree = user("findAllByOrderByLastnameAsc");
    assert!(tree.groups.is_empty());
    assert_eq!(tree.sort, [order("lastname", Direction::Asc)]);
}

#[test]
fn empty_tree_does_not_contain_parts() {
    for method in ["", "findByOrderByFirstname"] {
        assert_eq!(user(method).groups.iter().flatten().count(), 0);
        assert!(user(method).groups.is_empty());
    }
}

#[test]
fn does_not_fail_on_properties_containing_a_keyword() {
    let tree = PartTree::parse("findBySomeInfoIn", &["someInfo"]).unwrap();
    assert_eq!(
        tree.groups,
        [vec![part("someInfo", Operator::In, IgnoreCase::Never)]]
    );
}

#[test]
fn should_not_support_limiting_count_queries() {
    for method in [
        "countFirst10DistinctUsersByLastname",
        "countTop10DistinctUsersByLastname",
    ] {
        let tree = user(method);
        assert!(!tree.is_limiting());
        // The canonical result-limit and maximum-results representation is Option<u32>.
        assert_eq!(tree.limit, None);
        assert!(tree.distinct);
    }
}

#[test]
fn should_not_support_limiting_exist_queries() {
    for method in [
        "existsFirst10DistinctUsersByLastname",
        "existsTop10DistinctUsersByLastname",
    ] {
        let tree = user(method);
        assert!(!tree.is_limiting());
        assert_eq!(tree.limit, None);
        assert!(tree.distinct);
    }
}
