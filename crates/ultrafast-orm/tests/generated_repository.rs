mod common;
use ultrafast_orm::jdbc::DataAccessError;
use ultrafast_orm::{Page, Pageable, entity, repository_trait};

#[entity(table = "uf_orm_people")]
#[derive(Debug, PartialEq)]
struct Person {
    #[id]
    #[generated_value]
    id: Option<i32>,
    #[column("family_name")]
    last_name: String,
}

#[repository_trait(entity = Person)]
trait People {
    async fn find_by_last_name_starting_with_order_by_last_name_desc(
        &self,
        prefix: &str,
        page: Pageable,
    ) -> Result<Page<Person>, DataAccessError>;

    async fn count_by_last_name(&self, name: &str) -> Result<i64, DataAccessError>;

    async fn exists_by_last_name(&self, name: &str) -> Result<bool, DataAccessError>;

    #[query(
        "SELECT family_name, id FROM uf_orm_people WHERE family_name = :name OR family_name = :name"
    )]
    async fn exact(&self, name: &str) -> Result<Option<Person>, DataAccessError>;
}

#[tokio::test]
async fn generated_repository_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let (jdbc, dialect) = common::open().await?;
    jdbc.execute(&format!(
        "CREATE TEMPORARY TABLE uf_orm_people (id {}, family_name TEXT NOT NULL)",
        dialect.identity()
    ))
    .await?;
    let repo = PeopleImpl::new(jdbc)?;
    for last_name in ["%a", "%z", "Alpha"] {
        let mut row = Person {
            id: None,
            last_name: last_name.into(),
        };
        repo.save(&mut row).await?;
        let id = row.id.unwrap();
        assert_eq!(repo.find_by_id(id).await?, Some(row));
    }
    assert_eq!(repo.find_all().await?.len(), 3);
    assert_eq!(repo.count_by_last_name("%z").await?, 1);
    assert!(repo.exists_by_last_name("Alpha").await?);
    assert!(!repo.exists_by_last_name("missing").await?);
    let page = repo
        .find_by_last_name_starting_with_order_by_last_name_desc("%", Pageable::new(0, 1)?)
        .await?;
    assert_eq!(page.total_elements, 2);
    assert_eq!(page.content[0].last_name, "%z");
    let mut row = repo.exact("%z").await?.unwrap();
    assert_eq!(row, page.content[0]);
    row.last_name = "Updated".into();
    repo.save(&mut row).await?;
    assert!(repo.exact("%z").await?.is_none());
    assert!(repo.delete(row.id.unwrap()).await?);
    assert!(!repo.delete(row.id.unwrap()).await?);
    Ok(())
}
