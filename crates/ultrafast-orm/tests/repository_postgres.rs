use sqlx::postgres::PgPoolOptions;
use ultrafast_orm::jdbc::{DEFAULT_URL, DataAccessError, DataSource, JdbcTemplate, Row, SqlValue};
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
async fn generated_key_round_trip_on_postgres() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.into());
    let pool = PgPoolOptions::new()
        .min_connections(1)
        .max_connections(1)
        .connect(&url)
        .await?;
    sqlx::query("CREATE TEMP TABLE uf_orm_crud (id INT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, name TEXT NOT NULL)")
        .execute(&pool).await?;
    let repo = Repository::<Record>::new(JdbcTemplate::new(DataSource::from_pool(pool)))?;
    let mut record = Record {
        id: None,
        name: "O'Neill".into(),
    };
    let key = repo.insert(&record).await?;
    let SqlValue::I32(id) = key else {
        panic!("expected an integer identity, got {key:?}");
    };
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
