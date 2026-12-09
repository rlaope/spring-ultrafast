mod common;
use ultrafast_orm::jdbc::{DataAccessError, FromSql, Row, SqlValue};
use ultrafast_orm::{Entity, EntityMapping, Repository};

#[derive(Debug, PartialEq, Eq)]
struct Record {
    id: Option<i32>,
    name: String,
}

impl Entity for Record {
    const MAPPING: EntityMapping = EntityMapping {
        table: "uf_orm_crud",
        columns: &["id", "name"],
        id: "id",
        generated: true,
    };

    fn from_row(row: &Row<'_>) -> Result<Self, DataAccessError> {
        Ok(Self {
            id: row.get_by_name("id")?,
            name: row.get_by_name("name")?,
        })
    }

    fn values(&self) -> Vec<SqlValue> {
        vec![self.id.into(), self.name.clone().into()]
    }
}

#[tokio::test]
async fn generated_key_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = common::open().await?;
    jdbc.execute(&format!(
        "CREATE TEMPORARY TABLE uf_orm_crud (id {}, name TEXT NOT NULL)",
        dialect.identity()
    ))
    .await?;
    let repo = Repository::<Record>::new(jdbc)?;
    let mut record = Record {
        id: None,
        name: "O'Neill".into(),
    };
    let key = repo.insert(&record).await?;
    assert!(
        matches!(key, SqlValue::I32(_) | SqlValue::I64(_)),
        "expected an integer identity, got {key:?}"
    );
    let id = i32::from_sql(key)?;
    record.id = Some(id);
    assert_eq!(repo.find_by_id(id).await?.as_ref(), Some(&record));
    record.name = "Smith".into();
    assert!(repo.update(&record).await?);
    assert_eq!(repo.find_all().await?, [record]);
    assert!(repo.delete(id).await?);
    assert!(!repo.delete(id).await?);
    assert!(repo.find_by_id(id).await?.is_none());
    Ok(())
}
