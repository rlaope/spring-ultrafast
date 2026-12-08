use ultrafast_orm::jdbc::{DataAccessError, Row, SqlValue};
use ultrafast_orm::{Entity, EntityMapping, RepositorySql};

struct Owner;

impl Entity for Owner {
    const MAPPING: EntityMapping = EntityMapping {
        table: "owners",
        columns: &["id", "first_name", "last_name"],
        id: "id",
        generated: true,
    };

    fn from_row(_: &Row<'_>) -> Result<Self, DataAccessError> {
        Ok(Self)
    }

    fn values(&self) -> Vec<SqlValue> {
        vec![SqlValue::Null, "Anne".into(), "Smith".into()]
    }
}

#[test]
fn generated_key_is_returned_but_not_included_in_insert_values() {
    assert_eq!(
        RepositorySql::for_entity::<Owner>().unwrap().insert(),
        "INSERT INTO owners (first_name, last_name) VALUES (?, ?) RETURNING id"
    );
}

#[test]
fn update_and_delete_are_always_scoped_to_the_primary_key() {
    let sql = RepositorySql::for_entity::<Owner>().unwrap();
    assert_eq!(
        sql.update().unwrap(),
        "UPDATE owners SET first_name = ?, last_name = ? WHERE id = ?"
    );
    assert_eq!(sql.delete(), "DELETE FROM owners WHERE id = ?");
    assert_eq!(
        sql.find_by_id(),
        "SELECT id, first_name, last_name FROM owners WHERE id = ?"
    );
}

#[test]
fn explicit_insert_names_the_id_column() {
    let sql = RepositorySql::new(EntityMapping {
        generated: false,
        ..Owner::MAPPING
    })
    .unwrap();
    assert_eq!(
        sql.insert(),
        "INSERT INTO owners (id, first_name, last_name) VALUES (?, ?, ?)"
    );
}

#[test]
fn generated_only_entity_inserts_database_defaults() {
    let sql = RepositorySql::new(EntityMapping {
        columns: &["id"],
        ..Owner::MAPPING
    })
    .unwrap();
    assert_eq!(
        sql.insert(),
        "INSERT INTO owners DEFAULT VALUES RETURNING id"
    );
    assert_eq!(sql.update(), None);
}

#[test]
fn malformed_or_ambiguous_mappings_are_rejected_before_building_sql() {
    for invalid in [
        EntityMapping {
            table: "owners; SELECT 1",
            ..Owner::MAPPING
        },
        EntityMapping {
            id: "missing",
            ..Owner::MAPPING
        },
        EntityMapping {
            columns: &["id", "id"],
            ..Owner::MAPPING
        },
        EntityMapping {
            columns: &["id", "invalid column"],
            ..Owner::MAPPING
        },
    ] {
        assert!(RepositorySql::new(invalid).is_err(), "{invalid:?}");
    }
}
