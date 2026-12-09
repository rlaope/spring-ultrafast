use ultrafast_data_jpa::part_tree::{Direction, IgnoreCase, Kind, Operator, PartTree};

const PROPERTIES: &[&str] = &[
    "firstname",
    "lastname",
    "birthDate",
    "active",
    "URL",
    "order.id",
    "orderId",
    "billingAddress.street",
    "øre",
    "år",
    "이름",
    "생일",
    "legalName",
    "commonName",
];

#[test]
fn parses_combined_and_and_or_properties_correctly() {
    let tree = PartTree::parse("firstnameAndLastnameOrLastname", PROPERTIES).unwrap();
    let properties: Vec<Vec<&str>> = tree
        .groups
        .iter()
        .map(|g| g.iter().map(|part| part.property.as_str()).collect())
        .collect();
    assert_eq!(
        properties,
        [vec!["firstname", "lastname"], vec!["lastname"]]
    );
}

#[test]
fn identifies_find_top_k_distinct_users_explicit() {
    for source in [
        "findTop10DistinctUsersByLastname",
        "findDistinctTop10UsersByLastname",
        "findTop10UsersDistinctByLastname",
    ] {
        let tree = PartTree::parse(source, PROPERTIES).unwrap();
        assert!(tree.distinct);
        assert!(tree.is_limiting());
        assert_eq!(tree.limit, Some(10));
    }
}

#[test]
fn detects_ignore_all_case() {
    for (method, expected) in [
        (
            "firstnameOrderByLastnameDescAllIgnoreCase",
            IgnoreCase::WhenPossible,
        ),
        (
            "firstnameOrderByLastnameDescAllIgnoringCase",
            IgnoreCase::WhenPossible,
        ),
        (
            "firstnameAllIgnoreCaseOrderByLastnameDesc",
            IgnoreCase::WhenPossible,
        ),
        ("getByFirstnameAllIgnoreCase", IgnoreCase::WhenPossible),
        ("getByFirstname", IgnoreCase::Never),
        ("firstnameOrderByLastnameDesc", IgnoreCase::Never),
    ] {
        let tree = PartTree::parse(method, PROPERTIES).unwrap();
        assert_eq!(tree.groups[0][0].ignore_case, expected);
    }
}

#[test]
fn resolves_case_and_nested_paths() {
    let tree = PartTree::parse(
        "findBy이름AndOrder_IdOrBillingAddressStreetOrderBy생일AscURLDesc",
        PROPERTIES,
    )
    .unwrap();
    assert_eq!(tree.groups[0][0].property, "이름");
    assert_eq!(tree.groups[0][1].property, "order.id");
    assert_eq!(tree.groups[1][0].property, "billingAddress.street");
    assert_eq!(tree.sort[0].property, "생일");
    assert_eq!(tree.sort[1].property, "URL");
    assert_eq!(tree.sort[1].direction, Direction::Desc);
    assert_eq!(
        PartTree::parse("findByOrderId", PROPERTIES).unwrap().groups[0][0].property,
        "orderId"
    );
}

#[test]
fn parses_operations_and_parameter_counts() {
    let tree = PartTree::parse(
        "countDistinctUsersByBirthDateBetweenAndActiveTrueOrLastnameNotContainingIgnoreCase",
        PROPERTIES,
    )
    .unwrap();
    assert_eq!(tree.kind, Kind::Count);
    assert!(tree.distinct);
    assert_eq!(tree.groups[0][0].operator, Operator::Between);
    assert_eq!(tree.groups[0][1].operator, Operator::True);
    assert_eq!(tree.groups[1][0].operator, Operator::NotContaining);
    assert_eq!(tree.groups[1][0].ignore_case, IgnoreCase::Always);
    assert_eq!(tree.argument_count(), 3);
    assert!(
        !PartTree::parse("existsFirst10DistinctUsersByLastname", PROPERTIES)
            .unwrap()
            .is_limiting()
    );
}

#[test]
fn rejects_multiple_order_by() {
    let error =
        PartTree::parse("firstnameOrderByLastnameOrderByFirstname", PROPERTIES).unwrap_err();
    assert!(error.to_string().contains("OrderBy"));
}
