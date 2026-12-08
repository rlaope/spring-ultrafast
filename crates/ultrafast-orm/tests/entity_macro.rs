use ultrafast_orm::{Entity, MappedEntity, RepositorySql, entity};

#[entity(table = "people")]
struct Person {
    #[id]
    #[generated_value]
    id: Option<i32>,
    #[column("last_name")]
    surname: String,
}

#[test]
fn mapping_uses_column_names_and_generated_key() {
    let mut person = Person {
        id: None,
        surname: "Davis".into(),
    };
    assert_eq!(Person::MAPPING.columns, &["id", "last_name"]);
    assert_eq!(
        RepositorySql::for_entity::<Person>().unwrap().insert(),
        "INSERT INTO people (last_name) VALUES (?) RETURNING id"
    );
    person.set_id(7);
    assert_eq!(person.key(), Some(7));
}
